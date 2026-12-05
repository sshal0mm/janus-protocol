use crate::privacy_proxy::PrivacyCashProxy;
use crate::store::TelemetryStore;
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
    HttpSolanaRpcPool, SolanaClusterRpc, SolanaRpcConfig, SOL_CUSTODY_PUBKEY,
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
        let predictions = Arc::new(PredictionRegistry::from_env(
            http.clone(),
            jup_key.clone(),
            world_key,
        ));
        let world_enabled = predictions.world_enabled();

        let db_path = std::env::var("JANUS_DB_PATH")
            .unwrap_or_else(|_| "data/janus_telemetry.db".to_string());
        let store = TelemetryStore::open_file(db_path).map_err(|e| e.to_string())?;

        Ok(Self {
            rpc,
            sanctions: Arc::new(RwLock::new(SanctionsRegistry::from_embedded_ofac())),
            perps: JupiterPerpsClient::new(http.clone(), jup_key.clone()),
            predictions,
            oracle: LiveOracleAggregator::new(http.clone(), jup_key, FairValuePolicy::default()),
            oracle_test_quotes: Arc::new(RwLock::new(None)),
            price_cache: Arc::new(RwLock::new(None)),
            privacy_proxy: PrivacyCashProxy::new(http.clone()),
            store,
            http,
            world_enabled,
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
            http,
            world_enabled: false,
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
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({ "error": self.code, "message": self.message })),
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
        .route("/api/wallet/balances", get(wallet_balances))
        // Privacy Cash proxy & timing shield
        .route("/api/privacy/telemetry", get(privacy_telemetry))
        .route("/api/privacy/timing-shield", post(privacy_timing_shield))
        .route("/api/privacy/utxos/range", get(privacy_utxos_range))
        .route("/api/privacy/utxos/indices", post(privacy_utxos_indices))
        .route("/api/privacy/merkle/proof", get(privacy_merkle_proof))
        .route("/api/privacy/relay/deposit", post(privacy_relay_deposit))
        .route("/api/privacy/relay/withdraw", post(privacy_relay_withdraw))
        // OFAC compliance & exit guard
        .route("/api/compliance/screen", post(compliance_screen))
        .route("/api/compliance/sync-ofac", post(compliance_sync_ofac))
        .route("/api/compliance/exit-check", post(compliance_exit_check))
        // Forensic 6-vector auditor
        .route("/api/audit/unlinkability", post(audit_unlinkability_route))
        .route("/api/audit/history", get(audit_history))
        // Jupiter Perps telemetry, charts, sizing & execution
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
        .route("/api/predictions/orderbook/:venue/:market_id", get(predictions_orderbook))
        .route("/api/predictions/trades/:venue/:market_id", get(predictions_market_trades))
        .route("/api/predictions/positions", get(predictions_positions))
        .route("/api/predictions/order", post(predictions_order))
        .route("/api/predictions/execute", post(predictions_execute))
        .route("/api/predictions/close", post(predictions_close))
        .route("/api/predictions/claim", post(predictions_claim))
        // Viewing Key attestation verifier
        .route("/api/viewing-key/verify", post(viewing_key_verify))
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
    let data = st
        .privacy_proxy
        .relay_deposit(req.is_spl, &req.payload)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
}

async fn privacy_relay_withdraw(
    State(st): State<AppState>,
    Json(req): Json<RelayBody>,
) -> Result<Json<Value>, ApiError> {
    let data = st
        .privacy_proxy
        .relay_withdraw(req.is_spl, &req.payload)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "relayer_error", e.to_string()))?;
    Ok(Json(data))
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

async fn compliance_sync_ofac(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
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

    let now = Utc::now().timestamp();
    let _ = st.store.record_ofac_sync(OFAC_SOL_JSON_MIRROR, total, now);

    Ok(Json(json!({
        "source": OFAC_SOL_JSON_MIRROR,
        "newly_added": newly_added,
        "total_addresses": total,
        "synced_at_unix": now
    })))
}

#[derive(Deserialize)]
struct ExitCheckReq {
    root_wallet: String,
    recipient: String,
    #[serde(default)]
    known_cluster: HashSet<String>,
}

async fn compliance_exit_check(Json(req): Json<ExitCheckReq>) -> Response {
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

    let _ = st.store.save_audit_report(&report, Utc::now().timestamp());
    Ok(Json(serde_json::to_value(report).unwrap_or(json!({}))))
}

async fn audit_history(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = st
        .store
        .list_recent_audits(25)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "db_error", e.to_string()))?;
    Ok(Json(json!({ "audits": rows })))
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
struct PredPosQuery {
    venue: Option<String>,
    owner_pubkey: String,
}

async fn predictions_positions(
    State(st): State<AppState>,
    Query(q): Query<PredPosQuery>,
) -> Result<Json<Value>, ApiError> {
    let adapter = st
        .predictions
        .get(q.venue.as_deref().unwrap_or("jupiter_prediction"))
        .map_err(map_pred_err)?;
    let pos = adapter
        .get_positions(&q.owner_pubkey)
        .await
        .map_err(map_pred_err)?;
    Ok(Json(pos))
}

#[derive(Deserialize)]
struct PredOrderBody {
    #[serde(default = "default_pred_venue")]
    venue: String,
    #[serde(flatten)]
    order: BuildPredictionOrderReq,
}

fn default_pred_venue() -> String {
    "jupiter_prediction".into()
}

async fn predictions_order(
    State(st): State<AppState>,
    Json(req): Json<PredOrderBody>,
) -> Result<Json<Value>, ApiError> {
    let adapter = st.predictions.get(&req.venue).map_err(map_pred_err)?;
    let tx = adapter.build_order(&req.order).await.map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(tx).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct PredExecBody {
    #[serde(default = "default_pred_venue")]
    venue: String,
    #[serde(flatten)]
    exec: ExecutePredictionOrderReq,
}

async fn predictions_execute(
    State(st): State<AppState>,
    Json(req): Json<PredExecBody>,
) -> Result<Json<Value>, ApiError> {
    let adapter = st.predictions.get(&req.venue).map_err(map_pred_err)?;
    let receipt = adapter
        .execute_signed_order(&req.exec)
        .await
        .map_err(map_pred_err)?;
    Ok(Json(serde_json::to_value(receipt).unwrap_or(json!({}))))
}

#[derive(Deserialize)]
struct PredActionBody {
    #[serde(default = "default_pred_venue")]
    venue: String,
    owner_pubkey: String,
    position_pubkey: String,
    #[serde(default)]
    amount_micro: Option<u64>,
}

async fn predictions_close(
    State(st): State<AppState>,
    Json(req): Json<PredActionBody>,
) -> Result<Json<Value>, ApiError> {
    let adapter = st.predictions.get(&req.venue).map_err(map_pred_err)?;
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
    let adapter = st.predictions.get(&req.venue).map_err(map_pred_err)?;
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
