use crate::phoenix::{PhoenixError, PhoenixHub};
use crate::phoenix_exec::{ExecError, ExecHub, OrderReq};
use crate::privacy_proxy::PrivacyCashProxy;
use crate::store::TelemetryStore;
use crate::stream::{ChatMsg, StreamHub};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use janus_auditor::{audit_unlinkability, compute_timing_shield, PoolAsset};
use janus_core::{
    evaluate_fair_value, size_fixed_risk_position, validate_bucket, validate_exit_policy,
    verify_envelope_attestation, ComplianceResult, CustodyRiskParams, EncryptedViewingEnvelope,
    FairValueError, FairValuePolicy, FairValueVerdict, FixedRiskOrderRequest, MicroUsd,
    SanctionsRegistry, Side, SolanaPubkey, VenueQuote,
};
use janus_solana::{
    find_program_address, HttpSolanaRpcPool, SolanaClusterRpc, SolanaRpcConfig, SOL_CUSTODY_PUBKEY,
};
use janus_venues::{
    fetch_perp_candles, BuildPredictionOrderReq, DecreasePositionRequest, ExecutePerpsTxRequest,
    ExecutePredictionOrderReq, IncreasePositionRequest, JupiterPerpsClient, LimitOrderRequest,
    LiveOracleAggregator, PerpAsset, PredictionError, PredictionRegistry, TpslCreateRequest,
    TpslPatchRequest,
};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::RwLock;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::compression::CompressionLayer;

pub const OFAC_SOL_JSON_MIRROR: &str =
    "https://raw.githubusercontent.com/0xB10C/ofac-sanctioned-digital-currency-addresses/lists/sanctioned_addresses_SOL.json";

#[derive(Clone)]
pub struct AppState {
    pub rpc: Arc<dyn SolanaClusterRpc>,
    pub sanctions: Arc<RwLock<SanctionsRegistry>>,
    pub perps: JupiterPerpsClient,
    pub predictions: Arc<PredictionRegistry>,
    pub oracle: LiveOracleAggregator,
    /// Optional test override to deterministically test oracle divergence / quorum handling.
    pub oracle_test_quotes: Arc<RwLock<Option<Vec<VenueQuote>>>>,
    /// Shared broadcast cache for `/api/ws/prices` (2s TTL across all connected clients).
    pub price_cache: Arc<RwLock<Option<(i64, Value)>>>,
    pub privacy_proxy: PrivacyCashProxy,
    pub store: TelemetryStore,
    pub http: Client,
    pub world_enabled: bool,
    /// Live prices (World + Polymarket for Jupiter) and market chat.
    pub hub: Arc<StreamHub>,
    /// Server secret mixing into chat handles, so a handle can't be matched to a vault by
    /// anyone outside this server.
    pub handle_secret: Arc<String>,
    /// Phoenix Perpetuals market data, fetched server-side and shared (users never call Phoenix).
    pub phoenix: Arc<PhoenixHub>,
    /// Warm blockhash + priority fee, and Phoenix instruction builders.
    pub exec: Arc<ExecHub>,
    /// Optional Jupiter API key for Ultra v1 gasless USDC-to-SOL gas swap proxy.
    pub jupiter_api_key: Option<String>,
}

impl AppState {
    pub fn from_env() -> Result<Self, String> {
        let http = Client::builder()
            .user_agent("janus-backend/0.1")
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;

        let primary_rpc = std::env::var("SOLANA_RPC_URL")
            .unwrap_or_else(|_| "https://api.mainnet-beta.solana.com".to_string());
        let fallback_rpc = std::env::var("SOLANA_RPC_FALLBACK_URL").ok();
        let rpc: Arc<dyn SolanaClusterRpc> = Arc::new(
            HttpSolanaRpcPool::new(SolanaRpcConfig::new(primary_rpc, fallback_rpc))
                .map_err(|e| e.to_string())?,
        );

        let jup_key = std::env::var("JUPITER_API_KEY").ok();
        let world_key = std::env::var("WORLD_API_KEY").ok();
        let include_jupiter = std::env::var("JUPITER_PREDICTION_ENABLED")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(world_key.as_deref().map_or(true, |k| k.trim().is_empty()));
        let predictions = Arc::new(PredictionRegistry::with_venues(
            http.clone(),
            jup_key.clone(),
            world_key,
            include_jupiter,
        ));
        let world_enabled = predictions.world_enabled();

        let db_path = std::env::var("JANUS_DB_PATH")
            .unwrap_or_else(|_| "data/janus_telemetry.db".to_string());
        let store = TelemetryStore::open_file(db_path).map_err(|e| e.to_string())?;
        let handle_secret = Arc::new(store.setting_or_init("chat_handle_secret", random_hex32).map_err(|e| e.to_string())?);
        let hub = StreamHub::new(http.clone());
        let http_for_phoenix = http.clone();

        Ok(Self {
            rpc,
            sanctions: Arc::new(RwLock::new(SanctionsRegistry::from_embedded_ofac())),
            perps: JupiterPerpsClient::new(http.clone(), jup_key.clone()),
            predictions,
            oracle: LiveOracleAggregator::new(http.clone(), jup_key.clone(), FairValuePolicy::default()),
            oracle_test_quotes: Arc::new(RwLock::new(None)),
            price_cache: Arc::new(RwLock::new(None)),
            privacy_proxy: PrivacyCashProxy::new(http.clone()),
            store,
            http,
            world_enabled,
            hub,
            handle_secret,
            exec: ExecHub::new(http_for_phoenix.clone()),
            phoenix: Arc::new(PhoenixHub::new(http_for_phoenix)),
            jupiter_api_key: jup_key,
        })
    }

    pub fn for_tests(rpc: Arc<dyn SolanaClusterRpc>) -> Self {
        let http = Client::builder()
            .user_agent("janus-test/0.1")
            .build()
            .expect("client");
        let predictions = Arc::new(PredictionRegistry::from_env(http.clone(), None, None));
        let store = TelemetryStore::open_in_memory().expect("in-memory sqlite");
        Self {
            rpc,
            sanctions: Arc::new(RwLock::new(SanctionsRegistry::from_embedded_ofac())),
            perps: JupiterPerpsClient::new(http.clone(), None),
            predictions,
            oracle: LiveOracleAggregator::new(http.clone(), None, FairValuePolicy::default()),
            oracle_test_quotes: Arc::new(RwLock::new(None)),
            price_cache: Arc::new(RwLock::new(None)),
            privacy_proxy: PrivacyCashProxy::new(http.clone()),
            store,
            http: http.clone(),
            world_enabled: false,
            hub: StreamHub::new(http.clone()),
            handle_secret: Arc::new("test-secret".into()),
            exec: ExecHub::new(http.clone()),
            phoenix: Arc::new(PhoenixHub::new(http)),
            jupiter_api_key: None,
        }
    }
}

pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }
    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
    }
}

/// Shorten anything that looks like a base58 Solana address/signature (32-88 chars) to
/// `abcd…wxyz`, so logs never hold full wallet addresses or signatures.
fn redact_addresses(s: &str) -> String {
    const B58: &str = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.len() >= 32 && run.len() <= 88 {
            out.push_str(&run[..4]);
            out.push('…');
            out.push_str(&run[run.len() - 4..]);
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for ch in s.chars() {
        if B58.contains(ch) {
            run.push(ch);
        } else {
            flush(&mut run, &mut out);
            out.push(ch);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Short id tying a client-visible error to its server log line.
fn error_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("{:08x}", (nanos ^ SEQ.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9)) & 0xffff_ffff)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let id = error_id();
        // Every API error is logged once, here: 5xx (our fault or upstream) as errors,
        // 4xx (caller input) at info. Messages are truncated and address-redacted.
        let msg: String = redact_addresses(&self.message).chars().take(400).collect();
        if self.status.is_server_error() {
            tracing::error!(error_id = %id, status = self.status.as_u16(), code = self.code, message = %msg, "api error");
        } else {
            tracing::info!(error_id = %id, status = self.status.as_u16(), code = self.code, message = %msg, "api rejected request");
        }
        (
            self.status,
            Json(json!({ "error": self.code, "message": self.message, "error_id": id })),
        )
            .into_response()
    }
}

fn build_cors_layer() -> CorsLayer {
    let mut allowed: Vec<HeaderValue> = vec![
        HeaderValue::from_static("http://localhost:3000"),
        HeaderValue::from_static("http://127.0.0.1:3000"),
        HeaderValue::from_static("http://localhost:3001"),
        HeaderValue::from_static("http://127.0.0.1:3001"),
    ];
    if let Ok(extra) = std::env::var("ALLOWED_ORIGINS") {
        for raw in extra.split(',') {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                if let Ok(hv) = HeaderValue::from_str(trimmed) {
                    allowed.push(hv);
                }
            }
        }
    }

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-api-key"),
        ])
}

pub fn build_router(state: AppState) -> Router {
    let cors = build_cors_layer();

    Router::new()
        .route("/api/health", get(health))
        .route("/api/ws/prices", get(ws_prices))
        .route("/api/stream", get(ws_stream))
        .route("/api/stream/health", get(stream_health))
        .route("/api/comments/:room", get(comments_list))
        .route("/api/comments", post(comments_post))
        .route("/api/wallet/balances", get(wallet_balances))
        .route("/api/wallet/signatures", get(wallet_signatures))
        // Privacy Cash proxy & timing shield
        .route("/api/privacy/telemetry", get(privacy_telemetry))
        .route("/api/privacy/alt", get(privacy_alt))
        .route("/api/privacy/timing-shield", post(privacy_timing_shield))
        .route("/api/privacy/utxos/range", get(privacy_utxos_range))
        .route("/api/privacy/utxos/indices", post(privacy_utxos_indices))
        .route("/api/privacy/utxos/check/:encrypted_output", get(privacy_utxo_check))
        .route("/api/privacy/merkle/proof", get(privacy_merkle_proof))
        .route("/api/privacy/nullifiers/check", post(privacy_nullifiers_check))
        .route("/api/privacy/relay/deposit", post(privacy_relay_deposit))
        .route("/api/privacy/relay/withdraw", post(privacy_relay_withdraw))
        // Shield gasless USDC -> SOL gas swap via Jupiter Ultra v1
        .route("/api/shield/gas-swap/order", post(shield_gas_swap_order))
        .route("/api/shield/gas-swap/execute", post(shield_gas_swap_execute))
        // OFAC compliance & exit guard
        .route("/api/compliance/screen", post(compliance_screen))
        .route("/api/compliance/sync-ofac", post(compliance_sync_ofac))
        .route("/api/compliance/exit-check", post(compliance_exit_check))
        // Forensic 6-vector auditor (stateless — wallet pairs are never persisted or listed)
        .route("/api/audit/unlinkability", post(audit_unlinkability_route))
        // Phoenix Eternal Perps telemetry, charts & execution
        .route("/api/phoenix/markets", get(phoenix_markets))
        .route("/api/phoenix/candles", get(phoenix_candles))
        .route("/api/phoenix/sparks", get(phoenix_sparks))
        .route("/api/phoenix/orderbook", get(phoenix_orderbook))
        .route("/api/phoenix/funding", get(phoenix_funding))
        .route("/api/phoenix/fills", get(phoenix_fills))
        .route("/api/ws/phoenix", get(ws_phoenix))
        .route("/api/exec/context", get(exec_context))
        .route("/api/exec/send", post(exec_send))
        .route("/api/phoenix/trader/:authority", get(phoenix_trader))
        .route("/api/phoenix/register/build", post(phoenix_register_build))
        .route("/api/phoenix/register/send", post(phoenix_register_send))
        .route("/api/phoenix/deposit/build", post(phoenix_deposit_build))
        .route("/api/phoenix/withdraw/build", post(phoenix_withdraw_build))
        .route("/api/phoenix/order/build", post(phoenix_order_build))
        .route("/api/perps/markets", get(perps_markets))
        .route("/api/perps/candles", get(perps_candles))
        .route("/api/perps/positions", get(perps_positions))
        .route("/api/perps/orders/limit", get(perps_limit_orders).post(perps_limit_order_create))
        .route("/api/perps/trades", get(perps_trades))
        .route("/api/perps/size", post(perps_size))
        .route("/api/perps/increase", post(perps_increase))
        .route("/api/perps/decrease", post(perps_decrease))
        .route("/api/perps/close-all", post(perps_close_all))
        .route("/api/perps/tpsl", post(perps_tpsl).patch(perps_tpsl_patch).delete(perps_tpsl_delete))
        .route("/api/perps/execute", post(perps_execute))
        // Pluggable Predictions (Jupiter Prediction + World)
        .route("/api/predictions/events", get(predictions_events))
        .route("/api/predictions/feed", get(predictions_feed))
        .route("/api/logo", get(logo_passthrough))
        .route("/api/predictions/search", get(predictions_search))
        .route("/api/predictions/events/:event_id", get(predictions_event_detail))
        .route("/api/predictions/orderbook/:venue/:market_id", get(predictions_orderbook))
        .route("/api/predictions/trades/:venue/:market_id", get(predictions_market_trades))
        .route("/api/predictions/history/:venue/:market_id", get(predictions_market_history))
        .route("/api/predictions/related/:venue/:event_id", get(predictions_related_events))
        .route("/api/predictions/positions", get(predictions_positions))
        .route("/api/predictions/quote", get(predictions_quote))
        .route("/api/tx/status/:signature", get(tx_status))
        .route("/api/predictions/order", post(predictions_order))
        .route("/api/predictions/execute", post(predictions_execute))
        .route("/api/predictions/close", post(predictions_close))
        .route("/api/predictions/claim", post(predictions_claim))
        // Viewing Key attestation verifier
        .route("/api/viewing-key/verify", post(viewing_key_verify))
        // gzip / brotli for JSON (the market list and feeds shrink ~5-8x). WebSocket upgrades pass through.
        .layer(CompressionLayer::new().gzip(true).br(true))
        .layer(cors)
        .with_state(state)
}

async fn health(State(st): State<AppState>) -> impl IntoResponse {
    let ofac_count = st.sanctions.read().await.len();
    let syncs = st.store.list_ofac_sync_state().unwrap_or_default();
    Json(json!({
        "status": "ok",
        "service": "janus-api",
        "version": env!("CARGO_PKG_VERSION"),
        "world_enabled": st.world_enabled,
        "prediction_venues": st.predictions.active_venue_ids(),
        "ofac_sol_count": ofac_count,
        "ofac_sync_history": syncs,
    }))
}

fn random_hex32() -> String {
    use rand_core::{OsRng, RngCore};
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

async fn ws_stream(ws: WebSocketUpgrade, State(st): State<AppState>) -> impl IntoResponse {
    let hub = st.hub.clone();
    ws.on_upgrade(move |socket| crate::stream::client_session(hub, socket))
}

async fn stream_health(State(st): State<AppState>) -> Json<Value> {
    Json(st.hub.health().await)
}

/// Chat rooms are `<venue>:<event id>`.
fn valid_room(room: &str) -> bool {
    let Some((venue, ev)) = room.split_once(':') else { return false };
    matches!(venue, "jupiter_prediction" | "world" | "phoenix")
        && !ev.is_empty()
        && ev.len() <= 120
        && ev.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

async fn comments_list(State(st): State<AppState>, Path(room): Path<String>) -> Result<Json<Value>, ApiError> {
    if !valid_room(&room) {
        return Err(ApiError::bad_request("invalid_room", "Unknown chat room"));
    }
    let rows = st.store.list_comments(&room, 100).map_err(|e| ApiError::internal(e.to_string()))?;
    let total = st.store.count_comments(&room).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({ "room": room, "total": total, "comments": rows })))
}

#[derive(Deserialize)]
struct CommentPost {
    room: String,
    body: String,
    /// Janus vault (Shield) public key, base58. Used only to verify the signature and derive
    /// the handle; it is not stored.
    author_pubkey: String,
    signed_at_ms: i64,
    /// Ed25519 signature (hex) over `janus-comment:v1\n{room}\n{signed_at_ms}\n{sha256(body) hex}`.
    signature: String,
}

const HANDLE_ADJ: [&str; 32] = [
    "amber", "arctic", "brisk", "cobalt", "coral", "crimson", "dusky", "ember", "fabled", "frosty", "gilded", "hazy",
    "indigo", "ivory", "jade", "lunar", "misty", "neon", "onyx", "opal", "polar", "quiet", "rapid", "rustic",
    "sable", "silent", "solar", "stormy", "swift", "velvet", "violet", "wild",
];
const HANDLE_NOUN: [&str; 32] = [
    "badger", "bison", "condor", "cougar", "crane", "falcon", "fox", "gecko", "heron", "ibex", "jackal", "koi",
    "lemur", "lynx", "marten", "mink", "moose", "narwhal", "ocelot", "orca", "otter", "owl", "panda", "puma",
    "raven", "seal", "stoat", "swan", "tapir", "tiger", "viper", "wolf",
];

/// Stable pseudonym for a vault: secret-keyed hash, so it can't be computed from public data.
fn chat_handle(secret: &str, pubkey: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"janus:chat-handle:v1:");
    h.update(secret.as_bytes());
    h.update(pubkey);
    let d = h.finalize();
    format!("{}-{}-{:02x}{:02x}", HANDLE_ADJ[(d[0] % 32) as usize], HANDLE_NOUN[(d[1] % 32) as usize], d[2], d[3])
}

/// Plain text only: drop control characters (keep newlines), trim, and cap blank lines.
fn clean_comment(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut newlines = 0;
    for c in body.trim().chars() {
        if c == '\n' {
            newlines += 1;
            if newlines <= 2 {
                out.push('\n');
            }
            continue;
        }
        if c.is_control() {
            continue;
        }
        newlines = 0;
        out.push(c);
    }
    out
}

async fn comments_post(State(st): State<AppState>, Json(req): Json<CommentPost>) -> Result<Json<Value>, ApiError> {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    use sha2::{Digest, Sha256};
    if !valid_room(&req.room) {
        return Err(ApiError::bad_request("invalid_room", "Unknown chat room"));
    }
    let body = clean_comment(&req.body);
    let len = body.chars().count();
    if len == 0 || len > 500 {
        return Err(ApiError::bad_request("comment_length", "Comments are 1 to 500 characters"));
    }
    let now = Utc::now().timestamp_millis();
    if (now - req.signed_at_ms).abs() > 120_000 {
        return Err(ApiError::bad_request("comment_stale", "Signature expired, please try again"));
    }
    let pk_bytes: [u8; 32] = bs58::decode(req.author_pubkey.trim())
        .into_vec()
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| ApiError::bad_request("comment_auth", "Invalid author key"))?;
    let vk = VerifyingKey::from_bytes(&pk_bytes).map_err(|_| ApiError::bad_request("comment_auth", "Invalid author key"))?;
    let sig_bytes: Vec<u8> = (0..req.signature.len())
        .step_by(2)
        .filter_map(|i| req.signature.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect();
    let sig_arr: [u8; 64] = sig_bytes.try_into().map_err(|_| ApiError::bad_request("comment_auth", "Invalid signature"))?;
    let body_hash: String = Sha256::digest(req.body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let msg = format!("janus-comment:v1\n{}\n{}\n{}", req.room, req.signed_at_ms, body_hash);
    vk.verify(msg.as_bytes(), &Signature::from_bytes(&sig_arr))
        .map_err(|_| ApiError::bad_request("comment_auth", "Signature does not match"))?;

    let handle = chat_handle(&st.handle_secret, &pk_bytes);
    {
        let mut rate = st.hub.chat_rate.lock().await;
        if let Some(last) = rate.get(&handle) {
            if now - last < 4_000 {
                return Err(ApiError {
                    status: StatusCode::TOO_MANY_REQUESTS,
                    code: "comment_rate",
                    message: "Slow down: one comment every few seconds".into(),
                });
            }
        }
        rate.insert(handle.clone(), now);
        if rate.len() > 10_000 {
            rate.retain(|_, t| now - *t < 60_000);
        }
    }
    let row = st.store.insert_comment(&req.room, &handle, &body, now).map_err(|e| ApiError::internal(e.to_string()))?;
    let _ = st.hub.chat.send(Arc::new(ChatMsg { room: row.room.clone(), id: row.id, handle: row.handle.clone(), body: row.body.clone(), ts: row.ts }));
    Ok(Json(json!({ "comment": row })))
}

async fn ws_prices(
    ws: WebSocketUpgrade,
    State(st): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_prices(socket, st))
}

async fn get_cached_prices_payload(st: &AppState) -> Value {
    let now = Utc::now().timestamp();
    {
        let cache = st.price_cache.read().await;
        if let Some((ts, ref cached)) = *cache {
            if now.saturating_sub(ts) < 2 {
                return cached.clone();
            }
        }
    }
    let (sol, btc, eth) = tokio::join!(
        eval_fair_value_for(st, PerpAsset::Sol),
        eval_fair_value_for(st, PerpAsset::Btc),
        eval_fair_value_for(st, PerpAsset::Eth),
    );
    let payload = json!({
        "timestamp_unix": now,
        "sol": sol.ok(),
        "btc": btc.ok(),
        "eth": eth.ok(),
    });
    let mut cache = st.price_cache.write().await;
    *cache = Some((Utc::now().timestamp(), payload.clone()));
    payload
}

async fn handle_ws_prices(mut socket: WebSocket, st: AppState) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let payload = get_cached_prices_payload(&st).await;
                if socket.send(Message::Text(payload.to_string())).await.is_err() {
                    break;
                }
            }
            msg = socket.recv() => {
                if msg.is_none() || matches!(msg, Some(Ok(Message::Close(_))) | Some(Err(_))) {
                    break;
                }
            }
        }
    }
}

async fn wallet_balances(
    State(st): State<AppState>,
    Query(q): Query<WalletQuery>,
) -> Result<Json<Value>, ApiError> {
    let parsed = SolanaPubkey::parse(&q.wallet)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "invalid_wallet", q.wallet.clone()))?;
    let (sol_lamports, usdc_micro) = st
        .rpc
        .get_sol_and_usdc_balances(parsed.as_str())
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "rpc_error", e.to_string()))?;
    Ok(Json(json!({
        "wallet": parsed.as_str(),
        "sol_lamports": sol_lamports,
        "sol": (sol_lamports as f64) / 1_000_000_000.0,
        "usdc_micro": usdc_micro,
        "usdc": (usdc_micro as f64) / 1_000_000.0,
    })))
}

#[derive(Deserialize)]
struct WalletSigsQuery {
    wallet: String,
    limit: Option<usize>,
}

async fn wallet_signatures(
    State(st): State<AppState>,
    Query(q): Query<WalletSigsQuery>,
) -> Result<Json<Value>, ApiError> {
    let parsed = SolanaPubkey::parse(&q.wallet)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "invalid_wallet", q.wallet.clone()))?;
    let limit = q.limit.unwrap_or(10).clamp(1, 20);
    let sigs = st
        .rpc
        .get_signatures_for_address(parsed.as_str(), limit)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "rpc_error", e.to_string()))?;
    let list: Vec<String> = sigs.into_iter().map(|s| s.signature).collect();
    Ok(Json(json!({
        "wallet": parsed.as_str(),
        "signatures": list,
    })))
}

async fn eval_fair_value_for(
    st: &AppState,
    asset: PerpAsset,
) -> Result<FairValueVerdict, FairValueError> {
    if let Some(mock_quotes) = &*st.oracle_test_quotes.read().await {
        return evaluate_fair_value(mock_quotes, Utc::now().timestamp(), &FairValuePolicy::default());
    }
    st.oracle.check_fair_value(asset).await
}

async fn privacy_telemetry(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (cfg_res, sol_res, usdc_res) = tokio::join!(
        st.privacy_proxy.get_config(),
        st.privacy_proxy.get_merkle_root(None),
        st.privacy_proxy.get_merkle_root(Some("usdc")),
    );

    let cfg = cfg_res.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    let sol = sol_res.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    let usdc = usdc_res.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;

    let now = Utc::now().timestamp();
    if let (Some(idx), Some(root)) = (sol["nextIndex"].as_u64(), sol["root"].as_str()) {
        let _ = st.store.record_merkle_snapshot("sol", idx, root, now);
    }
    if let (Some(idx), Some(root)) = (usdc["nextIndex"].as_u64(), usdc["root"].as_str()) {
        let _ = st.store.record_merkle_snapshot("usdc", idx, root, now);
    }

    Ok(Json(json!({
        "relayer_config": cfg,
        "trees": {
            "sol": {
                "next_index": sol["nextIndex"],
                "root": sol["root"],
                "notes_per_min": st.store.estimate_velocity_notes_per_min("sol").ok().flatten(),
            },
            "usdc": {
                "next_index": usdc["nextIndex"],
                "root": usdc["root"],
                "notes_per_min": st.store.estimate_velocity_notes_per_min("usdc").ok().flatten(),
            }
        }
    })))
}

const PRIVACY_CASH_ALT_ADDR: &str = "HEN49U2ySJ85Vc78qprSW9y6mFDhs1NczRxyppNHjofe";

async fn privacy_alt(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    use base64::Engine;
    let raw = st
        .rpc
        .get_account_info_base64(PRIVACY_CASH_ALT_ADDR)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "rpc_error", e.to_string()))?
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "alt_missing", "Privacy Cash lookup table unavailable"))?;
    let data_base64 = base64::engine::general_purpose::STANDARD.encode(raw);
    Ok(Json(json!({
        "address": PRIVACY_CASH_ALT_ADDR,
        "data_base64": data_base64,
    })))
}

#[derive(Deserialize)]
struct UtxoCheckQuery {
    token: Option<String>,
}

async fn privacy_utxo_check(
    State(st): State<AppState>,
    Path(encrypted_output): Path<String>,
    Query(q): Query<UtxoCheckQuery>,
) -> Result<Json<Value>, ApiError> {
    let trimmed = encrypted_output.trim();
    if trimmed.is_empty() || trimmed.len() > 512 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("invalid_utxo_hex", "Encrypted output must be a valid hex string."));
    }
    let data = st
        .privacy_proxy
        .check_utxo_indexed(trimmed, q.token.as_deref())
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

const PRIVACY_CASH_PROGRAM_ID: &str = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD";

#[derive(Deserialize)]
struct NullifierCheckReq {
    pdas: Vec<String>,
}

async fn privacy_nullifiers_check(
    State(st): State<AppState>,
    Json(req): Json<NullifierCheckReq>,
) -> Result<Json<Value>, ApiError> {
    if req.pdas.len() > 64 {
        return Err(ApiError::bad_request("too_many_pdas", "At most 64 nullifier PDAs may be checked per request."));
    }
    let mut parsed = Vec::with_capacity(req.pdas.len());
    for raw in &req.pdas {
        let pk = SolanaPubkey::parse(raw.trim())
            .map_err(|_| ApiError::bad_request("invalid_pubkey", format!("Invalid PDA pubkey '{raw}'")))?;
        parsed.push(pk.as_str().to_string());
    }
    let spent = st
        .rpc
        .get_multiple_accounts_owned_by(&parsed, PRIVACY_CASH_PROGRAM_ID)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "rpc_error", e.to_string()))?;
    Ok(Json(json!({ "spent": spent })))
}

#[derive(Deserialize)]
struct TimingShieldReq {
    asset: PoolAsset,
    deposit_next_index: u64,
    current_next_index: u64,
    seconds_waited: u64,
    bucket_usdc_micro: u64,
    #[serde(default)]
    allow_custom: bool,
}

async fn privacy_timing_shield(Json(req): Json<TimingShieldReq>) -> impl IntoResponse {
    let bucket = validate_bucket(req.bucket_usdc_micro, req.allow_custom);
    let is_standard = matches!(bucket, janus_core::BucketDecision::StandardBucket { .. });
    let shield = compute_timing_shield(
        req.asset,
        req.deposit_next_index,
        req.current_next_index,
        req.seconds_waited,
        is_standard,
    );
    Json(json!({ "bucket": bucket, "shield": shield }))
}

#[derive(Deserialize)]
struct UtxoRangeQuery {
    start: u64,
    end: u64,
    token: Option<String>,
}

async fn privacy_utxos_range(
    State(st): State<AppState>,
    Query(q): Query<UtxoRangeQuery>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .privacy_proxy
        .get_utxos_range(q.start, q.end, q.token.as_deref())
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

#[derive(Deserialize)]
struct UtxoIndicesBody {
    encrypted_outputs: Vec<String>,
    token: Option<String>,
}

async fn privacy_utxos_indices(
    State(st): State<AppState>,
    Json(body): Json<UtxoIndicesBody>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .privacy_proxy
        .post_utxos_indices(body.encrypted_outputs, body.token.as_deref())
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

#[derive(Deserialize)]
struct MerkleProofQuery {
    commitments: String,
    token: Option<String>,
}

async fn privacy_merkle_proof(
    State(st): State<AppState>,
    Query(q): Query<MerkleProofQuery>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .privacy_proxy
        .get_merkle_proof(&q.commitments, q.token.as_deref())
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

#[derive(Deserialize)]
struct RelayBody {
    is_spl: bool,
    payload: Value,
}

async fn privacy_relay_deposit(
    State(st): State<AppState>,
    Json(req): Json<RelayBody>,
) -> Result<Json<Value>, ApiError> {
    let mut candidates = extract_payload_pubkeys(
        &req.payload,
        &["sender", "senderAddress", "signer", "owner", "publicKey", "wallet"],
    );
    for tx_key in ["signedTransaction", "transaction"] {
        if let Some(tx_b64) = req.payload.get(tx_key).and_then(|v| v.as_str()) {
            candidates.extend(extract_tx_static_accounts_from_base64(tx_b64));
        }
    }
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    let data = st
        .privacy_proxy
        .relay_deposit(req.is_spl, &req.payload)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

const SPL_TOKEN_PROGRAM_ADDR: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
const ASSOCIATED_TOKEN_PROGRAM_ADDR: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";

async fn privacy_relay_withdraw(
    State(st): State<AppState>,
    Json(req): Json<RelayBody>,
) -> Result<Json<Value>, ApiError> {
    let candidates = extract_payload_pubkeys(
        &req.payload,
        &[
            "recipient",
            "recipientAta",
            "recipient_ata",
            "destination",
            "owner",
            "publicKey",
            "wallet",
            "feeRecipientAccount",
            "feeRecipientTokenAccount",
        ],
    );
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    if req.is_spl {
        let recipient_str = req
            .payload
            .get("recipient")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let recipient_ata_str = req
            .payload
            .get("recipientAta")
            .or_else(|| req.payload.get("recipient_ata"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let (Some(recipient_s), Some(ata_s)) = (recipient_str, recipient_ata_str) {
            let mint_s = req
                .payload
                .get("mintAddress")
                .or_else(|| req.payload.get("mint_address"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(USDC_MINT_ADDR);
            let recipient_pk = SolanaPubkey::parse(recipient_s)
                .map_err(|_| ApiError::bad_request("invalid_pubkey", "Invalid recipient Solana pubkey"))?;
            let provided_ata = SolanaPubkey::parse(ata_s)
                .map_err(|_| ApiError::bad_request("invalid_recipient_ata", "Invalid recipientAta Solana pubkey"))?;
            let mint_pk = SolanaPubkey::parse(mint_s)
                .map_err(|_| ApiError::bad_request("invalid_pubkey", "Invalid mintAddress Solana pubkey"))?;
            let token_prog = SolanaPubkey::parse(SPL_TOKEN_PROGRAM_ADDR)
                .map_err(|_| ApiError::internal("Invalid SPL token program ID"))?;
            let ata_prog = SolanaPubkey::parse(ASSOCIATED_TOKEN_PROGRAM_ADDR)
                .map_err(|_| ApiError::internal("Invalid ATA program ID"))?;
            let (expected_ata, _) = find_program_address(
                &[recipient_pk.as_bytes(), token_prog.as_bytes(), mint_pk.as_bytes()],
                ata_prog.as_bytes(),
            )
            .map_err(|e| ApiError::internal(format!("ATA PDA derivation failed: {e}")))?;
            if provided_ata != expected_ata {
                return Err(ApiError::bad_request(
                    "invalid_recipient_ata",
                    "recipientAta does not match the canonical ATA for recipient and mintAddress",
                ));
            }
        }
    }
    let data = st
        .privacy_proxy
        .relay_withdraw(req.is_spl, &req.payload)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

fn extract_payload_pubkeys(payload: &Value, keys: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for k in keys {
        if let Some(v) = payload.get(*k).and_then(|v| v.as_str()) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    out
}

fn read_compact_u16(bytes: &[u8], offset: &mut usize) -> Option<usize> {
    let mut val = 0usize;
    let mut shift = 0u32;
    for _ in 0..3 {
        let b = *bytes.get(*offset)?;
        *offset += 1;
        val |= ((b & 0x7f) as usize) << shift;
        if b & 0x80 == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

fn extract_tx_static_accounts_from_base64(tx_b64: &str) -> Vec<String> {
    use base64::Engine;
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(tx_b64.trim()) else {
        return Vec::new();
    };
    let mut offset = 0usize;
    let Some(num_sigs) = read_compact_u16(&bytes, &mut offset) else {
        return Vec::new();
    };
    let Some(msg_off) = num_sigs.checked_mul(64).and_then(|n| offset.checked_add(n)) else {
        return Vec::new();
    };
    offset = msg_off;
    let Some(&first_msg_byte) = bytes.get(offset) else {
        return Vec::new();
    };
    if (first_msg_byte & 0x80) != 0 {
        let Some(next) = offset.checked_add(1) else {
            return Vec::new();
        };
        offset = next;
    }
    let Some(after_hdr) = offset.checked_add(3) else {
        return Vec::new();
    };
    offset = after_hdr;
    let Some(num_accounts) = read_compact_u16(&bytes, &mut offset) else {
        return Vec::new();
    };
    let count = num_accounts.min(64);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let Some(end) = offset.checked_add(32) else {
            break;
        };
        if end > bytes.len() {
            break;
        }
        out.push(bs58::encode(&bytes[offset..end]).into_string());
        offset = end;
    }
    out
}

#[allow(dead_code)]
fn extract_tx_fee_payer_from_base64(tx_b64: &str) -> Option<String> {
    extract_tx_static_accounts_from_base64(tx_b64).into_iter().next()
}

async fn assert_not_sanctioned(st: &AppState, wallets: &[&str]) -> Result<(), ApiError> {
    if wallets.is_empty() {
        return Ok(());
    }
    let reg = st.sanctions.read().await;
    for w in wallets {
        let trimmed = w.trim();
        if trimmed.is_empty() {
            continue;
        }
        match reg.screen_account_and_owner(trimmed, None) {
            ComplianceResult::Blocked { reason, .. }
            | ComplianceResult::FlaggedUpstreamTaint { reason, .. } => {
                return Err(ApiError::new(StatusCode::FORBIDDEN, "ofac_sanctioned", reason));
            }
            ComplianceResult::Allowed { .. } | ComplianceResult::InvalidAddress { .. } => {}
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct ComplianceScreenReq {
    wallet: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    upstream_counterparties: Vec<String>,
}

async fn compliance_screen(
    State(st): State<AppState>,
    Json(req): Json<ComplianceScreenReq>,
) -> Response {
    let reg = st.sanctions.read().await;
    let res = if req.upstream_counterparties.is_empty() {
        reg.screen_account_and_owner(&req.wallet, req.owner.as_deref())
    } else {
        let base = reg.screen_account_and_owner(&req.wallet, req.owner.as_deref());
        if matches!(base, ComplianceResult::Allowed { .. }) {
            reg.screen_with_upstream(&req.wallet, &req.upstream_counterparties)
        } else {
            base
        }
    };

    match &res {
        ComplianceResult::Allowed { .. } => (StatusCode::OK, Json(res)).into_response(),
        ComplianceResult::InvalidAddress { .. } => (StatusCode::BAD_REQUEST, Json(res)).into_response(),
        ComplianceResult::Blocked { .. } | ComplianceResult::FlaggedUpstreamTaint { .. } => {
            (StatusCode::FORBIDDEN, Json(res)).into_response()
        }
    }
}

const OFAC_SYNC_COOLDOWN_SECS: i64 = 300;

pub async fn sync_ofac_from_mirror(st: &AppState) -> Result<Value, ApiError> {
    let now = Utc::now().timestamp();
    if let Ok(states) = st.store.list_ofac_sync_state() {
        if let Some(prev) = states.iter().find(|s| s.source == OFAC_SOL_JSON_MIRROR) {
            if now.saturating_sub(prev.synced_at_unix) < OFAC_SYNC_COOLDOWN_SECS {
                return Ok(json!({
                    "source": OFAC_SOL_JSON_MIRROR,
                    "newly_added": 0,
                    "total_addresses": prev.address_count,
                    "synced_at_unix": prev.synced_at_unix,
                    "cached": true
                }));
            }
        }
    }

    let resp = st
        .http
        .get(OFAC_SOL_JSON_MIRROR)
        .send()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "ofac_fetch_failed", e.to_string()))?;
    let body = resp
        .text()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "ofac_read_failed", e.to_string()))?;

    let mut reg = st.sanctions.write().await;
    let newly_added = reg
        .merge_ofac_json(&body)
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "ofac_parse_failed", e.to_string()))?;
    let total = reg.len();
    drop(reg);

    let synced_at = Utc::now().timestamp();
    let _ = st.store.record_ofac_sync(OFAC_SOL_JSON_MIRROR, total, synced_at);

    Ok(json!({
        "source": OFAC_SOL_JSON_MIRROR,
        "newly_added": newly_added,
        "total_addresses": total,
        "synced_at_unix": synced_at
    }))
}

async fn compliance_sync_ofac(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(sync_ofac_from_mirror(&st).await?))
}

#[derive(Deserialize)]
struct ExitCheckReq {
    root_wallet: String,
    recipient: String,
    #[serde(default)]
    known_cluster: HashSet<String>,
}

async fn compliance_exit_check(
    State(st): State<AppState>,
    Json(req): Json<ExitCheckReq>,
) -> Response {
    if let Err(err) = assert_not_sanctioned(&st, &[&req.root_wallet, &req.recipient]).await {
        return (
            err.status,
            Json(json!({ "allowed": false, "error": err.code, "message": err.message })),
        )
            .into_response();
    }
    match validate_exit_policy(&req.root_wallet, &req.recipient, &req.known_cluster) {
        Ok(()) => (StatusCode::OK, Json(json!({ "allowed": true }))).into_response(),
        Err(e) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "allowed": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct AuditReq {
    root_wallet: String,
    session_wallet: String,
    #[serde(default = "default_hops")]
    max_hops: u8,
    #[serde(default = "default_sigs")]
    max_sigs_per_node: usize,
}

fn default_hops() -> u8 {
    3
}
fn default_sigs() -> usize {
    25
}

async fn audit_unlinkability_route(
    State(st): State<AppState>,
    Json(req): Json<AuditReq>,
) -> Result<Json<Value>, ApiError> {
    let report = audit_unlinkability(
        &*st.rpc,
        &req.root_wallet,
        &req.session_wallet,
        req.max_hops,
        req.max_sigs_per_node,
    )
    .await
    .map_err(|e| match e {
        janus_auditor::AuditorError::InvalidWallet(w) => {
            ApiError::new(StatusCode::BAD_REQUEST, "invalid_wallet", w)
        }
        janus_auditor::AuditorError::Rpc(r) => {
            ApiError::new(StatusCode::BAD_GATEWAY, "rpc_error", r.to_string())
        }
    })?;

    Ok(Json(serde_json::to_value(report).unwrap_or(json!({}))))
}

async fn perps_markets(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let markets = st
        .perps
        .get_all_markets()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(json!({ "markets": markets })))
}

#[derive(Deserialize)]
struct WalletQuery {
    wallet: String,
}

async fn perps_positions(
    State(st): State<AppState>,
    Query(q): Query<WalletQuery>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .perps
        .get_positions(&q.wallet)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(data))
}

#[derive(Deserialize)]
struct CandlesQuery {
    #[serde(default = "default_asset")]
    asset: String,
    #[serde(default = "default_interval")]
    interval: String,
    #[serde(default = "default_candles_limit")]
    limit: usize,
}

fn default_interval() -> String {
    "15m".into()
}
fn default_candles_limit() -> usize {
    120
}

async fn perps_candles(
    State(st): State<AppState>,
    Query(q): Query<CandlesQuery>,
) -> Result<Json<Value>, ApiError> {
    let asset = PerpAsset::parse(&q.asset)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "unknown_asset", q.asset.clone()))?;
    let candles = fetch_perp_candles(&st.http, asset, &q.interval, q.limit)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "candles_upstream_error", e))?;
    Ok(Json(serde_json::to_value(candles).unwrap_or(json!({}))))
}

async fn perps_limit_orders(
    State(st): State<AppState>,
    Query(q): Query<WalletQuery>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .perps
        .get_limit_orders(&q.wallet)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(data))
}

async fn perps_limit_order_create(
    State(st): State<AppState>,
    Json(req): Json<LimitOrderRequest>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.wallet_address]).await?;
    let data = st
        .perps
        .build_limit_order(&req)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(data))
}

async fn perps_trades(
    State(st): State<AppState>,
    Query(q): Query<WalletQuery>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .perps
        .get_trades(&q.wallet)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(data))
}

#[derive(Deserialize)]
struct PerpsSizeReq {
    #[serde(default = "default_asset")]
    asset: String,
    side: Side,
    max_loss_budget_micro: u64,
    stop_loss_price_micro: u64,
    #[serde(default = "default_max_lev")]
    max_allowed_leverage_x: u64,
}

fn default_asset() -> String {
    "SOL".into()
}
fn default_max_lev() -> u64 {
    20
}

async fn perps_size(
    State(st): State<AppState>,
    Json(req): Json<PerpsSizeReq>,
) -> Result<Json<Value>, ApiError> {
    let asset = PerpAsset::parse(&req.asset)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "unknown_asset", req.asset.clone()))?;
    let verdict = eval_fair_value_for(&st, asset).await.map_err(|e| match e {
        FairValueError::CircuitBreakerTripped { .. } => {
            ApiError::new(StatusCode::CONFLICT, "oracle_divergence_blocked", e.to_string())
        }
        FairValueError::InsufficientQuorum { .. } => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "oracle_quorum_unavailable", e.to_string())
        }
    })?;

    // Fetch live on-chain custody params if RPC has it; fallback to verified SOL baseline params in unit/offline tests.
    let custody = st
        .perps
        .fetch_onchain_custody_risk(&*st.rpc, asset)
        .await
        .unwrap_or_else(|_| {
            let _ = SOL_CUSTODY_PUBKEY;
            CustodyRiskParams::from_leverage_x(6, 6, 100, 10_000_000_000_000, 1_000_000_000)
        });

    let ticket = size_fixed_risk_position(&FixedRiskOrderRequest {
        side: req.side,
        max_loss_budget: MicroUsd(req.max_loss_budget_micro),
        entry_price: verdict.median_price,
        stop_loss_price: MicroUsd(req.stop_loss_price_micro),
        custody,
        max_allowed_leverage_x: req.max_allowed_leverage_x,
        min_collateral: MicroUsd(10_000_000),
    })
    .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, "invalid_risk_sizing", e.to_string()))?;

    Ok(Json(json!({
        "oracle_verdict": verdict,
        "ticket": ticket,
    })))
}

async fn perps_increase(
    State(st): State<AppState>,
    Json(req): Json<IncreasePositionRequest>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.wallet_address]).await?;
    let asset = PerpAsset::parse(&req.asset)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "unknown_asset", req.asset.clone()))?;
    let verdict = eval_fair_value_for(&st, asset).await.map_err(|e| match e {
        FairValueError::CircuitBreakerTripped { .. } => {
            ApiError::new(StatusCode::CONFLICT, "oracle_divergence_blocked", e.to_string())
        }
        FairValueError::InsufficientQuorum { .. } => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "oracle_quorum_unavailable", e.to_string())
        }
    })?;
    let resp = st
        .perps
        .build_increase_position(&req, &verdict)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(serde_json::to_value(resp).unwrap_or(json!({}))))
}

async fn perps_decrease(
    State(st): State<AppState>,
    Json(req): Json<DecreasePositionRequest>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.position_pubkey]).await?;
    let resp = st
        .perps
        .build_decrease_position(&req)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(serde_json::to_value(resp).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct WalletBody {
    wallet_address: String,
}

async fn perps_close_all(
    State(st): State<AppState>,
    Json(req): Json<WalletBody>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.wallet_address]).await?;
    let resp = st
        .perps
        .build_close_all(&req.wallet_address)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(serde_json::to_value(resp).unwrap_or(json!({}))))
}

async fn perps_tpsl(
    State(st): State<AppState>,
    Json(req): Json<TpslCreateRequest>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.wallet_address, &req.position_pubkey]).await?;
    let resp = st
        .perps
        .build_tpsl(&req)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(resp))
}

async fn perps_tpsl_patch(
    State(st): State<AppState>,
    Json(req): Json<TpslPatchRequest>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.position_request_pubkey]).await?;
    let resp = st
        .perps
        .patch_tpsl(&req)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(resp))
}

#[derive(Deserialize)]
struct DeleteTpslBody {
    position_request_pubkey: String,
}

async fn perps_tpsl_delete(
    State(st): State<AppState>,
    Json(req): Json<DeleteTpslBody>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.position_request_pubkey]).await?;
    let resp = st
        .perps
        .delete_tpsl(&req.position_request_pubkey)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(resp))
}

async fn perps_execute(
    State(st): State<AppState>,
    Json(req): Json<ExecutePerpsTxRequest>,
) -> Result<Json<Value>, ApiError> {
    let accounts = extract_tx_static_accounts_from_base64(&req.serialized_tx_base64);
    let refs: Vec<&str> = accounts.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    let resp = st
        .perps
        .execute_signed_tx(&req)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "perps_api_error", e.to_string()))?;
    Ok(Json(serde_json::to_value(resp).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(default = "default_limit")]
    limit: usize,
    venue: Option<String>,
}

fn default_limit() -> usize {
    20
}

fn map_pred_err(err: PredictionError) -> ApiError {
    match err {
        PredictionError::InvalidWallet(_)
        | PredictionError::BelowMinimumOrder { .. }
        | PredictionError::MissingParam(_) => {
            ApiError::new(StatusCode::BAD_REQUEST, "prediction_invalid_request", err.to_string())
        }
        PredictionError::VenueDisabled(_) => {
            ApiError::new(StatusCode::NOT_FOUND, "prediction_venue_disabled", err.to_string())
        }
        PredictionError::ApiError { status, ref body }
            if body.contains("unsupported_region") || status == 451 =>
        {
            ApiError::new(
                StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS,
                "prediction_region_restricted",
                "Jupiter Prediction (Polymarket) is unavailable from this server's region. World prediction markets remain active.",
            )
        }
        PredictionError::Http(_) | PredictionError::ApiError { .. } => {
            ApiError::new(StatusCode::BAD_GATEWAY, "prediction_upstream_error", err.to_string())
        }
    }
}

async fn predictions_events(
    State(st): State<AppState>,
    Query(q): Query<EventsQuery>,
) -> Result<Json<Value>, ApiError> {
    let events = match q.venue.as_deref() {
        Some(v) => st
            .predictions
            .get(v)
            .map_err(map_pred_err)?
            .list_events(q.limit)
            .await
            .map_err(map_pred_err)?,
        None => st
            .predictions
            .list_all_events(q.limit)
            .await
            .map_err(map_pred_err)?,
    };
    Ok(Json(json!({
        "active_venues": st.predictions.active_venue_ids(),
        "events": events,
    })))
}

#[derive(Deserialize)]
struct FeedQuery {
    section: Option<String>,
    category: Option<String>,
    start: Option<usize>,
    limit: Option<usize>,
    /// Keep at most this many outcomes per event (the ones a card shows); 0 = all.
    markets: Option<usize>,
}

/// Home feed, one section page at a time, merged across venues:
/// trending/live by 24h volume, upcoming by soonest start, new alternating venues
/// (each venue's own newest-first order). `start` is a per-venue offset.
async fn predictions_feed(
    State(st): State<AppState>,
    Query(q): Query<FeedQuery>,
) -> Result<Json<Value>, ApiError> {
    let section = match q.section.as_deref().unwrap_or("trending") {
        s @ ("trending" | "live" | "upcoming" | "new") => s.to_string(),
        _ => return Err(ApiError::bad_request("bad_section", "section must be trending, live, upcoming or new")),
    };
    let start = q.start.unwrap_or(0).min(2000);
    let limit = q.limit.unwrap_or(40).clamp(1, 100);
    let keep = q.markets.unwrap_or(0);
    let category = q
        .category
        .as_deref()
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| !c.is_empty() && c != "all" && c.len() <= 40);
    let pages = st
        .predictions
        .list_section(&section, category.as_deref(), start, limit)
        .await
        .map_err(map_pred_err)?;
    let has_more = pages.iter().any(|(_, _, more)| *more);
    let now = chrono::Utc::now().timestamp();
    let mut lists: Vec<Vec<Value>> = pages
        .into_iter()
        .map(|(_, evs, _)| {
            evs.into_iter()
                .filter_map(|e| serde_json::to_value(e).ok())
                // Events with no markets can't be shown or traded.
                .filter(|e| e["markets"].as_array().is_some_and(|m| !m.is_empty()))
                // Closed events awaiting a result can't be traded: leave them out of the feed.
                .filter(|e| {
                    e["is_live"].as_bool() == Some(true)
                        || e["close_time_unix"].as_i64().map_or(true, |c| c > now)
                        || e["markets"].as_array().is_some_and(|m| {
                            m.iter().any(|m| m["close_time_unix"].as_i64().is_some_and(|c| c > now))
                        })
                })
                .map(|e| trim_outcomes(e, keep))
                .collect()
        })
        .collect();
    let vol = |e: &Value| {
        let d = e["volume_24h_micro_usd"].as_u64().unwrap_or(0);
        if d > 0 { d } else { e["volume_micro_usd"].as_u64().unwrap_or(0) / 30 }
    };
    let events: Vec<Value> = match section.as_str() {
        "new" => {
            // Alternate venues so neither buries the other.
            let mut out = Vec::new();
            let mut its: Vec<_> = lists.drain(..).map(|l| l.into_iter()).collect();
            loop {
                let before = out.len();
                for it in its.iter_mut() {
                    if let Some(e) = it.next() {
                        out.push(e);
                    }
                }
                if out.len() == before {
                    break;
                }
            }
            out
        }
        "upcoming" => {
            let mut all: Vec<Value> = lists.concat();
            let key = |e: &Value| {
                e["starts_at_unix"]
                    .as_i64()
                    .filter(|t| *t > now)
                    .or(e["close_time_unix"].as_i64())
                    .unwrap_or(i64::MAX)
            };
            all.sort_by_key(key);
            all
        }
        _ => {
            let mut all: Vec<Value> = lists.concat();
            all.sort_by_key(|e| std::cmp::Reverse(vol(e)));
            all
        }
    };
    let mut events = events;
    st.hub.enrich_teams(&mut events).await;
    Ok(Json(json!({
        "section": section,
        "start": start,
        "next_start": start + limit,
        "has_more": has_more,
        "events": events,
    })))
}

/// Keep the outcomes a card shows: quoted, open ones first; sports by volume (the match
/// result before props), everything else by probability. Adds `market_count`.
fn trim_outcomes(mut ev: Value, keep: usize) -> Value {
    // Head-to-head games ("A vs B") rank by the match result; futures rank by probability.
    let sports = ev["category"].as_str().is_some_and(|c| c.to_ascii_lowercase().contains("sport"))
        && ev["title"].as_str().is_some_and(|t| t.to_ascii_lowercase().contains(" vs"));
    let total = ev["markets"].as_array().map_or(0, |m| m.len());
    ev["market_count"] = json!(total);
    let ev_title = ev["title"].as_str().unwrap_or("").to_ascii_lowercase();
    if keep == 0 || total <= keep {
        return ev;
    }
    let mid = |m: &Value| -> i64 {
        let b = m["yes_bid_bps"].as_i64().unwrap_or(0);
        let a = m["yes_ask_bps"].as_i64().unwrap_or(0);
        if b > 0 && a > 0 { (a + b) / 2 } else { a.max(b) }
    };
    let tradable = |m: &Value| {
        let s = m["status"].as_str().unwrap_or("open").to_ascii_lowercase();
        (s == "open" || s == "active") && mid(m) > 0
    };
    // "Up or Down" markets read Up, then Down, whatever the odds.
    let up_down = ev_title.contains("up or down");
    if let Some(arr) = ev["markets"].as_array_mut() {
        let mut idx: Vec<(usize, Value)> = arr.drain(..).enumerate().collect();
        idx.sort_by(|(ia, a), (ib, b)| {
            tradable(b).cmp(&tradable(a)).then_with(|| {
                if up_down {
                    let up = |m: &Value| m["title"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("up"));
                    return up(b).cmp(&up(a)).then(ia.cmp(ib));
                }
                // Sports: the most-traded lines first (the match result, not the props).
                if sports {
                    // Team names (and Draw) are the match result: they lead, then by volume.
                    // Teams named in the title first, then Draw/Tie, then props.
                    let side = |m: &Value| -> u8 {
                        let t = m["title"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                        if !t.is_empty() && ev_title.contains(&t) { 2 } else if t == "draw" || t == "tie" { 1 } else { 0 }
                    };
                    let v = |m: &Value| m["volume_micro_usd"].as_u64().unwrap_or(0);
                    side(b).cmp(&side(a)).then(v(b).cmp(&v(a))).then(ia.cmp(ib))
                } else {
                    mid(b).cmp(&mid(a))
                }
            })
        });
        // One row per outcome name (a venue can list the moneyline and a spread under one name).
        let mut seen = std::collections::HashSet::new();
        *arr = idx
            .into_iter()
            .map(|(_, m)| m)
            .filter(|m| seen.insert(m["title"].as_str().unwrap_or("").trim().to_ascii_lowercase()))
            .take(keep)
            .collect();
    }
    ev
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    limit: Option<usize>,
}

async fn predictions_search(
    State(st): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Value>, ApiError> {
    let query: String = q.q.chars().take(80).collect();
    let events = st
        .predictions
        .search_all_events(&query, q.limit.unwrap_or(12))
        .await
        .map_err(map_pred_err)?;
    Ok(Json(json!({ "query": query, "events": events })))
}

#[derive(Deserialize)]
struct EventDetailQuery {
    venue: Option<String>,
}

#[derive(Deserialize)]
struct LogoQuery {
    u: String,
}

/// A venue logo, passed through so the page may inspect its pixels. See `StreamHub::fetch_logo`.
async fn logo_passthrough(State(st): State<AppState>, Query(q): Query<LogoQuery>) -> axum::response::Response {
    match st.hub.fetch_logo(&q.u).await {
        Some((bytes, ctype)) => (
            [
                (header::CONTENT_TYPE, ctype),
                (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; sandbox".to_string()),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn predictions_event_detail(
    State(st): State<AppState>,
    Path(event_id): Path<String>,
    Query(q): Query<EventDetailQuery>,
) -> Result<Json<Value>, ApiError> {
    let default_venue = if st.world_enabled { "world" } else { "jupiter_prediction" };
    let venue = q.venue.as_deref().unwrap_or(default_venue);
    match venue.trim().to_ascii_lowercase().as_str() {
        "jupiter_prediction" | "jupiter" => {
            let ev = st
                .predictions
                .jupiter_adapter()
                .map_err(map_pred_err)?
                .get_event_by_id(&event_id)
                .await
                .map_err(map_pred_err)?;
            let mut evs = vec![serde_json::to_value(ev).unwrap_or(Value::Null)];
            st.hub.enrich_teams(&mut evs).await;
            Ok(Json(json!({ "event": evs.pop().unwrap_or(Value::Null) })))
        }
        "world" => {
            let ev = st
                .predictions
                .world_adapter()
                .map_err(map_pred_err)?
                .get_event(&event_id)
                .await
                .map_err(map_pred_err)?;
            Ok(Json(json!({ "event": ev })))
        }
        other => {
            let adapter = st.predictions.get(other).map_err(map_pred_err)?;
            let list = adapter.list_events(50).await.map_err(map_pred_err)?;
            let found = list
                .into_iter()
                .find(|e| e.event_id == event_id)
                .ok_or_else(|| {
                    ApiError::new(
                        StatusCode::NOT_FOUND,
                        "prediction_event_not_found",
                        format!("Event '{event_id}' not found on {other}"),
                    )
                })?;
            Ok(Json(json!({ "event": found })))
        }
    }
}

async fn predictions_orderbook(
    State(st): State<AppState>,
    Path((venue, market_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let adapter = st.predictions.get(&venue).map_err(map_pred_err)?;
    let ob = adapter.get_orderbook(&market_id).await.map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(ob).unwrap_or(json!({}))))
}

async fn predictions_market_trades(
    State(st): State<AppState>,
    Path((venue, market_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    match venue.trim().to_ascii_lowercase().as_str() {
        "jupiter_prediction" | "jupiter" => {
            let trades = st
                .predictions
                .jupiter_adapter()
                .map_err(map_pred_err)?
                .get_market_trades(&market_id, 25)
                .await
                .map_err(map_pred_err)?;
            Ok(Json(trades))
        }
        "world" => {
            let trades = st
                .predictions
                .world_adapter()
                .map_err(map_pred_err)?
                .get_market_trades(&market_id, 25)
                .await
                .map_err(map_pred_err)?;
            Ok(Json(trades))
        }
        other => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "trades_not_supported",
            format!("Market trades feed unavailable for venue '{other}'"),
        )),
    }
}

#[derive(Deserialize)]
struct PredQuoteQuery {
    venue: String,
    input_mint: String,
    output_mint: String,
    amount: u64,
}

/// Pre-trade quote from the venue (World only; Jupiter has no wallet-free quote, so the UI
/// falls back to its own estimate and labels it as one).
async fn predictions_quote(
    State(st): State<AppState>,
    Query(q): Query<PredQuoteQuery>,
) -> Result<Json<Value>, ApiError> {
    if q.amount == 0 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "quote_invalid_amount", "amount must be > 0"));
    }
    match q.venue.trim().to_ascii_lowercase().as_str() {
        "world" => {
            let quote = st
                .predictions
                .world_adapter()
                .map_err(map_pred_err)?
                .quote(q.input_mint.trim(), q.output_mint.trim(), q.amount)
                .await
                .map_err(map_pred_err)?;
            Ok(Json(quote))
        }
        other => Err(ApiError::new(
            StatusCode::NOT_IMPLEMENTED,
            "quote_not_supported",
            format!("No wallet-free quote for venue '{other}'"),
        )),
    }
}

/// On-chain status of a submitted transaction, so the UI only says "confirmed" when the
/// chain does. `pending` = not found yet at confirmed commitment.
async fn tx_status(
    State(st): State<AppState>,
    Path(signature): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let sig = signature.trim();
    if sig.len() < 64 || sig.len() > 90 || !sig.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "tx_invalid_signature", "invalid signature"));
    }
    match st.rpc.get_transaction_v1(sig).await {
        Ok(tx) => Ok(Json(json!({
            "signature": sig,
            "status": if tx.succeeded { "confirmed" } else { "failed" },
            "slot": tx.slot,
            "block_time": tx.block_time,
        }))),
        Err(janus_solana::rpc::RpcError::ParseError(m)) if m.contains("not found") => {
            Ok(Json(json!({ "signature": sig, "status": "pending" })))
        }
        Err(e) => Err(ApiError::new(StatusCode::BAD_GATEWAY, "rpc_error", e.to_string())),
    }
}

#[derive(Deserialize)]
struct PredHistoryQuery {
    points: Option<usize>,
}

async fn predictions_market_history(
    State(st): State<AppState>,
    Path((venue, market_id)): Path<(String, String)>,
    Query(q): Query<PredHistoryQuery>,
) -> Result<Json<Value>, ApiError> {
    match venue.trim().to_ascii_lowercase().as_str() {
        "jupiter_prediction" | "jupiter" => {
            if let Some(h) = st.hub.polymarket_history(&market_id, q.points.unwrap_or(400)).await {
                return Ok(Json(h));
            }
            let hist = st
                .predictions
                .jupiter_adapter()
                .map_err(map_pred_err)?
                .get_market_forecast(&market_id, q.points.unwrap_or(400))
                .await
                .map_err(map_pred_err)?;
            Ok(Json(hist))
        }
        "world" => {
            let hist = st
                .predictions
                .world_adapter()
                .map_err(map_pred_err)?
                .get_market_history(&market_id, q.points.unwrap_or(400))
                .await
                .map_err(map_pred_err)?;
            Ok(Json(hist))
        }
        // Unknown venue: empty series, not an error, so the chart renders its empty state.
        _ => Ok(Json(serde_json::json!({ "market_id": market_id, "points": [] }))),
    }
}

#[derive(Deserialize)]
struct PredRelatedQuery {
    category: Option<String>,
}

async fn predictions_related_events(
    State(st): State<AppState>,
    Path((venue, event_id)): Path<(String, String)>,
    Query(q): Query<PredRelatedQuery>,
) -> Result<Json<Value>, ApiError> {
    match venue.trim().to_ascii_lowercase().as_str() {
        "jupiter_prediction" | "jupiter" => {
            let rel = st
                .predictions
                .jupiter_adapter()
                .map_err(map_pred_err)?
                .get_suggested_events(q.category.as_deref().unwrap_or(""), &event_id, 5)
                .await
                .map_err(map_pred_err)?;
            Ok(Json(rel))
        }
        "world" => {
            let rel = st
                .predictions
                .world_adapter()
                .map_err(map_pred_err)?
                .get_related_events(q.category.as_deref().unwrap_or(""), &event_id, 5)
                .await
                .map_err(map_pred_err)?;
            Ok(Json(rel))
        }
        _ => Ok(Json(serde_json::json!({ "events": [] }))),
    }
}

#[derive(Deserialize)]
struct PredPosQuery {
    venue: Option<String>,
    owner_pubkey: String,
}

async fn predictions_positions(
    State(st): State<AppState>,
    Query(q): Query<PredPosQuery>,
) -> Result<Json<Value>, ApiError> {
    let default_venue = if st.world_enabled { "world" } else { "jupiter_prediction" };
    let adapter = st
        .predictions
        .get(q.venue.as_deref().unwrap_or(default_venue))
        .map_err(map_pred_err)?;
    let pos = adapter
        .get_positions(&q.owner_pubkey)
        .await
        .map_err(map_pred_err)?;
    Ok(Json(pos))
}

#[derive(Deserialize)]
struct PredOrderBody {
    #[serde(default)]
    venue: Option<String>,
    #[serde(flatten)]
    order: BuildPredictionOrderReq,
}

async fn predictions_order(
    State(st): State<AppState>,
    Json(req): Json<PredOrderBody>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.order.owner_pubkey]).await?;
    let venue = req
        .venue
        .as_deref()
        .unwrap_or(if st.world_enabled { "world" } else { "jupiter_prediction" });
    let adapter = st.predictions.get(venue).map_err(map_pred_err)?;
    if req.order.is_buy
        && venue.eq_ignore_ascii_case("jupiter_prediction")
        && req.order.deposit_amount_micro < 5_000_000
    {
        return Err(ApiError::bad_request(
            "below_minimum_order",
            "Jupiter Prediction minimum buy order is $5.00 USDC.",
        ));
    }
    if req.order.is_buy {
        preflight_vault_funds(&st, venue, &req.order).await?;
    }
    let started = std::time::Instant::now();
    let res = adapter.build_order(&req.order).await;
    st.hub.record_order(venue, "build", res.is_ok(), started.elapsed()).await;
    let tx = res.map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(tx).unwrap_or(json!({}))))
}

/// SOL a vault needs for one buy (fees + new account rent), measured by simulation on
/// 2026-12-05 with ~25% headroom: Jupiter ~0.0059 SOL (creates a position account),
/// World ~0.0015 SOL.
fn min_vault_lamports(venue: &str) -> u64 {
    match venue.trim().to_ascii_lowercase().as_str() {
        "world" => 2_500_000,
        _ => 7_500_000,
    }
}

/// Reject buys the vault cannot fund *before* asking the venue. World's router does not fail
/// cleanly on an over-balance order: it spends the whole balance and then aborts with
/// "slippage exceeded", hiding the real cause. If the balance lookup itself fails we do not
/// block (the venue and the program still guard); we log and continue.
async fn preflight_vault_funds(
    st: &AppState,
    venue: &str,
    order: &janus_venues::predictions::BuildPredictionOrderReq,
) -> Result<(), ApiError> {
    const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    let pays_usdc = order.input_mint.as_deref().map_or(true, |m| m == USDC);
    match st.rpc.get_sol_and_usdc_balances(&order.owner_pubkey).await {
        Ok((lamports, usdc_micro)) => {
            if pays_usdc && order.deposit_amount_micro > usdc_micro {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "prediction_insufficient_usdc",
                    format!(
                        "Insufficient funds: order needs ${:.2} USDC, Shield holds ${:.2}",
                        order.deposit_amount_micro as f64 / 1e6,
                        usdc_micro as f64 / 1e6
                    ),
                ));
            }
            let need = min_vault_lamports(venue);
            if lamports < need {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "prediction_insufficient_sol",
                    format!(
                        "Shield needs at least {:.4} SOL for network fees, holds {:.4}",
                        need as f64 / 1e9,
                        lamports as f64 / 1e9
                    ),
                ));
            }
            Ok(())
        }
        Err(e) => {
            tracing::warn!(error = %e, "vault balance preflight unavailable; continuing to venue");
            Ok(())
        }
    }
}

#[derive(Deserialize)]
struct PredExecBody {
    #[serde(default)]
    venue: Option<String>,
    #[serde(flatten)]
    exec: ExecutePredictionOrderReq,
}

async fn predictions_execute(
    State(st): State<AppState>,
    Json(req): Json<PredExecBody>,
) -> Result<Json<Value>, ApiError> {
    let accounts = extract_tx_static_accounts_from_base64(&req.exec.signed_transaction_base64);
    let refs: Vec<&str> = accounts.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    let venue = req
        .venue
        .as_deref()
        .unwrap_or(if st.world_enabled { "world" } else { "jupiter_prediction" });
    let adapter = st.predictions.get(venue).map_err(map_pred_err)?;
    let started = std::time::Instant::now();
    let res = adapter.execute_signed_order(&req.exec).await;
    st.hub.record_order(venue, "execute", res.is_ok(), started.elapsed()).await;
    let receipt = res.map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(receipt).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct PredActionBody {
    #[serde(default)]
    venue: Option<String>,
    owner_pubkey: String,
    position_pubkey: String,
    #[serde(default)]
    amount_micro: Option<u64>,
}

async fn predictions_close(
    State(st): State<AppState>,
    Json(req): Json<PredActionBody>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.owner_pubkey]).await?;
    let venue = req
        .venue
        .as_deref()
        .unwrap_or(if st.world_enabled { "world" } else { "jupiter_prediction" });
    let adapter = st.predictions.get(venue).map_err(map_pred_err)?;
    let tx = adapter
        .build_close_position(&req.owner_pubkey, &req.position_pubkey, req.amount_micro)
        .await
        .map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(tx).unwrap_or(json!({}))))
}

async fn predictions_claim(
    State(st): State<AppState>,
    Json(req): Json<PredActionBody>,
) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&req.owner_pubkey]).await?;
    let venue = req
        .venue
        .as_deref()
        .unwrap_or(if st.world_enabled { "world" } else { "jupiter_prediction" });
    let adapter = st.predictions.get(venue).map_err(map_pred_err)?;
    let tx = adapter
        .build_claim_payout(&req.owner_pubkey, &req.position_pubkey)
        .await
        .map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(tx).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct VerifyViewingKeyReq {
    envelope: EncryptedViewingEnvelope,
    expected_attestor: Option<SolanaPubkey>,
}

async fn viewing_key_verify(
    Json(req): Json<VerifyViewingKeyReq>,
) -> Result<Json<Value>, ApiError> {
    let commitment = verify_envelope_attestation(&req.envelope, req.expected_attestor.as_ref())
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, "invalid_viewing_key", e.to_string()))?;
    let commitment_hex: String = commitment.iter().map(|b| format!("{b:02x}")).collect();
    Ok(Json(json!({
        "valid": true,
        "schema": req.envelope.schema,
        "commitment_hash_hex": commitment_hex,
        "attestor_pubkey": req.envelope.attestor_pubkey,
    })))
}


// ---- Phoenix Perpetuals (market data, proxied) ----

impl From<PhoenixError> for ApiError {
    fn from(e: PhoenixError) -> Self {
        match e {
            PhoenixError::UnknownSymbol(_) | PhoenixError::BadInterval(_) => {
                ApiError::bad_request("phoenix_bad_request", e.to_string())
            }
            _ => ApiError::new(StatusCode::BAD_GATEWAY, "phoenix_unavailable", e.to_string()),
        }
    }
}

#[derive(Deserialize)]
struct PhoenixSymbolQuery {
    symbol: String,
}

#[derive(Deserialize)]
struct PhoenixCandlesQuery {
    symbol: String,
    #[serde(default = "default_interval")]
    interval: String,
    #[serde(default)]
    limit: Option<u32>,
}

async fn phoenix_markets(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(st.phoenix.markets_with_stats().await?))
}

async fn phoenix_candles(State(st): State<AppState>, Query(q): Query<PhoenixCandlesQuery>) -> Result<Json<Value>, ApiError> {
    Ok(Json(st.phoenix.candles(&q.symbol, &q.interval, q.limit.unwrap_or(140)).await?))
}

#[derive(Deserialize)]
struct PhoenixSparksQuery {
    /// Comma-separated symbols.
    symbols: String,
}

/// Many 24h sparklines in one request (warm ones come straight from memory).
async fn phoenix_sparks(State(st): State<AppState>, Query(q): Query<PhoenixSparksQuery>) -> Json<Value> {
    let list: Vec<String> = q.symbols.split(',').map(str::to_string).collect();
    Json(st.phoenix.sparks_for(&list).await)
}

async fn phoenix_orderbook(State(st): State<AppState>, Query(q): Query<PhoenixSymbolQuery>) -> Result<Json<Value>, ApiError> {
    Ok(Json(st.phoenix.orderbook(&q.symbol).await?))
}

#[derive(Deserialize)]
struct PhoenixFillsQuery {
    symbol: String,
    #[serde(default)]
    limit: Option<u32>,
    /// Return only this many (largest first) of the `limit` scanned.
    #[serde(default)]
    top: Option<usize>,
}

async fn phoenix_fills(State(st): State<AppState>, Query(q): Query<PhoenixFillsQuery>) -> Result<Json<Value>, ApiError> {
    let mut v = st.phoenix.largest_fills(&q.symbol, q.limit.unwrap_or(100)).await?;
    if let (Some(top), Some(list)) = (q.top, v["fills"].as_array_mut()) {
        list.truncate(top.clamp(1, 200));
    }
    Ok(Json(v))
}

async fn phoenix_funding(State(st): State<AppState>, Query(q): Query<PhoenixSymbolQuery>) -> Result<Json<Value>, ApiError> {
    Ok(Json(st.phoenix.funding_history(&q.symbol).await?))
}

impl From<ExecError> for ApiError {
    fn from(e: ExecError) -> Self {
        match e {
            ExecError::Bad(m) => ApiError::bad_request("bad_order", m),
            ExecError::Phoenix(m) => ApiError::new(StatusCode::BAD_GATEWAY, "phoenix_rejected", m),
            ExecError::Rpc(m) => ApiError::new(StatusCode::BAD_GATEWAY, "rpc_unavailable", m),
        }
    }
}

#[derive(Deserialize)]
struct AuthorityBody {
    authority: String,
}

#[derive(Deserialize)]
struct SignedTxBody {
    #[serde(default)]
    authority: Option<String>,
    transaction: String,
}

/// Recent blockhash + priority fee, served warm from memory.
async fn exec_context(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(st.exec.context().await?))
}

async fn exec_send(State(st): State<AppState>, Json(b): Json<SignedTxBody>) -> Result<Json<Value>, ApiError> {
    let mut check = Vec::new();
    if let Some(auth) = b.authority.as_deref() {
        check.push(auth.to_string());
    }
    check.extend(extract_tx_static_accounts_from_base64(&b.transaction));
    let refs: Vec<&str> = check.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    Ok(Json(st.exec.send(&b.transaction).await?))
}

#[derive(Deserialize)]
struct AmountBody {
    authority: String,
    amount_usd: f64,
}

async fn phoenix_trader(State(st): State<AppState>, Path(authority): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(Json(st.exec.trader_state(&authority, &st.phoenix).await?))
}

async fn phoenix_register_build(State(st): State<AppState>, Json(b): Json<AuthorityBody>) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&b.authority]).await?;
    Ok(Json(st.exec.build_register(&b.authority).await?))
}

async fn phoenix_register_send(State(st): State<AppState>, Json(b): Json<SignedTxBody>) -> Result<Json<Value>, ApiError> {
    let authority = b.authority.ok_or_else(|| ApiError::bad_request("bad_order", "authority required"))?;
    let mut check = vec![authority.clone()];
    check.extend(extract_tx_static_accounts_from_base64(&b.transaction));
    let refs: Vec<&str> = check.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    Ok(Json(st.exec.send_register(&authority, &b.transaction).await?))
}

async fn phoenix_deposit_build(State(st): State<AppState>, Json(b): Json<AmountBody>) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&b.authority]).await?;
    Ok(Json(st.exec.build_deposit(&b.authority, b.amount_usd).await?))
}

async fn phoenix_withdraw_build(State(st): State<AppState>, Json(b): Json<AmountBody>) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&b.authority]).await?;
    Ok(Json(st.exec.build_withdraw(&b.authority, b.amount_usd).await?))
}

async fn phoenix_order_build(State(st): State<AppState>, Json(o): Json<OrderReq>) -> Result<Json<Value>, ApiError> {
    assert_not_sanctioned(&st, &[&o.authority]).await?;
    Ok(Json(st.exec.build_order(&o).await?))
}

#[derive(Deserialize)]
struct PhoenixWsQuery {
    #[serde(default)]
    symbol: Option<String>,
}

/// Live stream for the perps page: all-market stats every 2s, plus the selected market's order
/// book every second. Served from the shared caches, so Phoenix load does not grow with viewers.
/// The client can switch market by sending `{"symbol":"BTC"}`.
async fn ws_phoenix(ws: WebSocketUpgrade, State(st): State<AppState>, Query(q): Query<PhoenixWsQuery>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_phoenix(socket, st, q.symbol))
}

async fn handle_ws_phoenix(mut socket: WebSocket, st: AppState, symbol: Option<String>) {
    use crate::phoenix::{LiveMsg, LIVE_KEYS};
    use tokio::sync::broadcast::error::RecvError;
    let hub = st.phoenix.clone();
    let mut rx = hub.live_tx.subscribe();
    let stats_frame = |d: serde_json::Map<String, Value>, full: bool| json!({ "type": "stats", "full": full, "k": LIVE_KEYS, "d": d }).to_string();
    // Static metadata comes from GET /api/phoenix/markets; the socket only carries live numbers.
    if socket.send(Message::Text(stats_frame(hub.live_snapshot().await, true))).await.is_err() {
        return;
    }
    let mut symbol = match symbol {
        Some(s) => hub.ensure_symbol(&s).await.ok(),
        None => None,
    };
    if let Some(sym) = symbol.as_deref() {
        hub.watch_book(sym, true).await;
        if let Ok(b) = hub.orderbook(sym).await {
            let _ = socket.send(Message::Text(json!({ "type": "orderbook", "data": b }).to_string())).await;
        }
    }
    // Only used while the upstream socket has no fresh book for this market.
    let mut poll = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Ok(msg) => {
                    let frame = match &*msg {
                        LiveMsg::Stats(d) => Some(stats_frame(d.clone(), false)),
                        LiveMsg::Book(s, b) if symbol.as_deref() == Some(s.as_str()) => Some(json!({ "type": "orderbook", "data": b }).to_string()),
                        LiveMsg::Book(..) => None,
                    };
                    if let Some(f) = frame {
                        if socket.send(Message::Text(f)).await.is_err() { break; }
                    }
                }
                // Fell behind: resend everything rather than leave stale numbers on screen.
                Err(RecvError::Lagged(_)) => {
                    if socket.send(Message::Text(stats_frame(hub.live_snapshot().await, true))).await.is_err() { break; }
                }
                Err(RecvError::Closed) => break,
            },
            _ = poll.tick() => {
                if let Some(sym) = symbol.as_deref() {
                    if !hub.ws_book_fresh(sym).await {
                        if let Ok(b) = hub.orderbook(sym).await {
                            if socket.send(Message::Text(json!({ "type": "orderbook", "data": b }).to_string())).await.is_err() { break; }
                        }
                    }
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&t) {
                            if let Some(s) = v["symbol"].as_str() {
                                let next = hub.ensure_symbol(s).await.ok();
                                if next != symbol {
                                    if let Some(old) = symbol.as_deref() { hub.watch_book(old, false).await; }
                                    if let Some(new) = next.as_deref() { hub.watch_book(new, true).await; }
                                    symbol = next;
                                }
                            }
                        }
                    }
                    None | Some(Ok(Message::Close(_))) | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
    if let Some(sym) = symbol.as_deref() {
        hub.watch_book(sym, false).await;
    }
}

const USDC_MINT_ADDR: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
const WSOL_MINT_ADDR: &str = "So11111111111111111111111111111111111111112";
const JUP_ULTRA_ORDER_URL: &str = "https://api.jup.ag/ultra/v1/order";
const JUP_ULTRA_EXECUTE_URL: &str = "https://api.jup.ag/ultra/v1/execute";

#[derive(Deserialize)]
struct GasSwapOrderReq {
    taker_pubkey: String,
    amount_usdc_micro: u64,
}

#[derive(Deserialize)]
struct GasSwapExecuteReq {
    signed_transaction_base64: String,
    request_id: String,
}

fn parse_u64_field(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
        .unwrap_or(0)
}

async fn shield_gas_swap_order(
    State(st): State<AppState>,
    Json(req): Json<GasSwapOrderReq>,
) -> Result<Json<Value>, ApiError> {
    let taker = SolanaPubkey::parse(req.taker_pubkey.trim())
        .map_err(|_| ApiError::bad_request("invalid_pubkey", "Invalid Solana Shield address."))?;
    assert_not_sanctioned(&st, &[taker.as_str()]).await?;
    if req.amount_usdc_micro < 250_000 || req.amount_usdc_micro > 50_000_000 {
        return Err(ApiError::bad_request(
            "invalid_amount",
            "Amount must be between $0.25 and $50.00 USDC.",
        ));
    }
    let api_key = st.jupiter_api_key.as_deref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "jupiter_unconfigured",
            "Gas swap service is not configured.",
        )
    })?;

    let amount_str = req.amount_usdc_micro.to_string();
    let resp = st
        .http
        .get(JUP_ULTRA_ORDER_URL)
        .header("x-api-key", api_key)
        .query(&[
            ("inputMint", USDC_MINT_ADDR),
            ("outputMint", WSOL_MINT_ADDR),
            ("amount", amount_str.as_str()),
            ("taker", taker.as_str()),
        ])
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "gas_swap_upstream",
                format!("Could not reach Jupiter gas swap service: {e}"),
            )
        })?;

    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "gas_swap_upstream",
            format!("Invalid response from Jupiter gas swap service: {e}"),
        )
    })?;

    if status.is_server_error() {
        let msg = body["errorMessage"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .unwrap_or("Jupiter gas swap service is temporarily unavailable.");
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "gas_swap_upstream", msg));
    }

    let tx_b64 = body["transaction"].as_str().unwrap_or("").trim();
    let request_id = body["requestId"].as_str().unwrap_or("").trim();
    if !status.is_success() || tx_b64.is_empty() || request_id.is_empty() {
        let msg = body["errorMessage"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Gas swap quote unavailable for this Shield balance.");
        return Err(ApiError::bad_request("gas_swap_unavailable", msg));
    }

    let in_amount_micro = {
        let parsed = parse_u64_field(&body["inAmount"]);
        if parsed > 0 { parsed } else { req.amount_usdc_micro }
    };
    let out_lamports = parse_u64_field(&body["outAmount"]);

    Ok(Json(json!({
        "request_id": request_id,
        "transaction_base64": tx_b64,
        "in_amount_micro": in_amount_micro,
        "out_lamports": out_lamports,
        "out_sol": (out_lamports as f64) / 1_000_000_000.0,
        "gasless": body["gasless"].as_bool().unwrap_or(false),
        "router": body["router"].as_str().unwrap_or("jupiter"),
        "fee_bps": body["feeBps"].as_u64().unwrap_or(0),
        "in_usd": body["inUsdValue"].as_f64().unwrap_or((in_amount_micro as f64) / 1_000_000.0),
        "out_usd": body["outUsdValue"].as_f64().unwrap_or(0.0),
    })))
}

async fn shield_gas_swap_execute(
    State(st): State<AppState>,
    Json(req): Json<GasSwapExecuteReq>,
) -> Result<Json<Value>, ApiError> {
    let signed_tx = req.signed_transaction_base64.trim();
    let request_id = req.request_id.trim();
    if signed_tx.is_empty() || request_id.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_request",
            "Signed transaction and request_id are required.",
        ));
    }
    let accounts = extract_tx_static_accounts_from_base64(signed_tx);
    let refs: Vec<&str> = accounts.iter().map(String::as_str).collect();
    assert_not_sanctioned(&st, &refs).await?;
    let api_key = st.jupiter_api_key.as_deref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "jupiter_unconfigured",
            "Gas swap service is not configured.",
        )
    })?;

    let resp = st
        .http
        .post(JUP_ULTRA_EXECUTE_URL)
        .header("x-api-key", api_key)
        .json(&json!({
            "signedTransaction": signed_tx,
            "requestId": request_id,
        }))
        .timeout(std::time::Duration::from_secs(35))
        .send()
        .await
        .map_err(|e| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "gas_swap_upstream",
                format!("Could not submit gas swap to Jupiter: {e}"),
            )
        })?;

    let status = resp.status();
    let body: Value = resp.json().await.map_err(|e| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "gas_swap_upstream",
            format!("Invalid execution response from Jupiter: {e}"),
        )
    })?;

    if status.is_server_error() {
        let msg = body["error"]
            .as_str()
            .or_else(|| body["message"].as_str())
            .unwrap_or("Jupiter gas swap execution failed upstream.");
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "gas_swap_upstream", msg));
    }

    let exec_status = body["status"].as_str().unwrap_or("");
    if !status.is_success() || exec_status.eq_ignore_ascii_case("Failed") {
        let msg = body["error"]
            .as_str()
            .or_else(|| body["message"].as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Gas swap failed on-chain.");
        return Err(ApiError::bad_request("gas_swap_failed", msg));
    }

    Ok(Json(json!({
        "signature": body["signature"],
        "status": body["status"],
        "slot": body["slot"],
        "output_amount_result": body["outputAmountResult"],
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_jupiter_unsupported_region_to_451() {
        let err = PredictionError::ApiError {
            status: 400,
            body: r#"{"type":"invalid_request_error","message":"Trading is not available in your region","code":"unsupported_region"}"#.to_string(),
        };
        let mapped = map_pred_err(err);
        assert_eq!(mapped.status, StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS);
        assert_eq!(mapped.code, "prediction_region_restricted");
    }
}
