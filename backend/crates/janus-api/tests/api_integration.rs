use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use janus_api::router::{build_router, AppState};
use janus_core::{
    derive_viewing_key, encrypt_and_attest, AuditSessionPayload, MicroUsd, SignedMicroUsd,
    SolanaPubkey, VenueQuote, ViewingKeyScope, EMBEDDED_OFAC_SOL_ADDRESSES,
};
use janus_solana::{
    CloseAccountEvent, ParsedTransactionV1, RpcError, SigInfo, SimulateTxResult, SolanaClusterRpc,
};
use rand_core::OsRng;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tower::ServiceExt;

struct MockApiRpc {
    sigs: HashMap<String, Vec<SigInfo>>,
    txs: HashMap<String, ParsedTransactionV1>,
}

#[async_trait]
impl SolanaClusterRpc for MockApiRpc {
    async fn get_signatures_for_address(
        &self,
        address: &str,
        limit: usize,
    ) -> Result<Vec<SigInfo>, RpcError> {
        Ok(self
            .sigs
            .get(address)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(limit)
            .collect())
    }

    async fn get_transaction_v1(&self, signature: &str) -> Result<ParsedTransactionV1, RpcError> {
        self.txs
            .get(signature)
            .cloned()
            .ok_or_else(|| RpcError::ParseError(format!("missing {signature}")))
    }

    async fn get_account_info_base64(&self, _address: &str) -> Result<Option<Vec<u8>>, RpcError> {
        Ok(None)
    }

    async fn simulate_transaction_base64(&self, _tx_base64: &str) -> Result<SimulateTxResult, RpcError> {
        Ok(SimulateTxResult {
            err: None,
            units_consumed: Some(10_000),
            logs: vec![],
        })
    }

    async fn get_latest_blockhash(&self) -> Result<(String, u64), RpcError> {
        Ok(("11111111111111111111111111111111".into(), 1))
    }
}

async fn read_body_json(resp: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn api_health_compliance_oracle_circuit_breaker_audit_and_viewing_key_work() {
    let root = "6wjqWWra8ombzaw6VHrG5xpQ972jCYF6bbHiFCbWmr4U";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";

    let mut sigs = HashMap::new();
    sigs.insert(
        session.to_string(),
        vec![SigInfo {
            signature: "SigLeakClose".into(),
            slot: 380_000_000,
            block_time: Some(1_796_500_000),
            err: None,
        }],
    );
    let mut txs = HashMap::new();
    txs.insert(
        "SigLeakClose".to_string(),
        ParsedTransactionV1 {
            signature: "SigLeakClose".into(),
            slot: 380_000_000,
            block_time: Some(1_796_500_000),
            version: "0".into(),
            succeeded: true,
            fee_lamports: 5000,
            compute_units_consumed: Some(25_000),
            fee_payer: Some(session.into()),
            static_accounts: vec![session.into()],
            loaded_writable: vec![],
            loaded_readonly: vec![],
            program_ids: vec![],
            sol_balance_deltas: vec![],
            token_activities: vec![],
            ata_creations: vec![],
            closed_accounts: vec![CloseAccountEvent {
                closed_account: "AtaTemp1111111111111111111111111111111111111".into(),
                destination: root.into(),
                authority: Some(session.into()),
            }],
        },
    );

    let state = AppState::for_tests(Arc::new(MockApiRpc { sigs, txs }));
    let app = build_router(state.clone());

    // 1. GET /api/health
    let health_resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);
    let health_json = read_body_json(health_resp).await;
    assert_eq!(health_json["world_enabled"], false);
    assert_eq!(health_json["ofac_sol_count"], 4);

    // 2. POST /api/compliance/screen returns 403 on real OFAC address
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/compliance/screen")
                .header("content-type", "application/json")
                .body(Body::from(json!({ "wallet": EMBEDDED_OFAC_SOL_ADDRESSES[0] }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::FORBIDDEN);

    // 3. POST /api/perps/size returns 409 Conflict when oracle quotes diverge >300 bps
    let now = Utc::now().timestamp();
    *state.oracle_test_quotes.write().await = Some(vec![
        VenueQuote {
            venue: "jupiter_v3".into(),
            price: MicroUsd(55_000_000),
            bid: None,
            ask: None,
            observed_at_unix: now,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "binance".into(),
            price: MicroUsd(65_000_000),
            bid: None,
            ask: None,
            observed_at_unix: now,
            confidence_bps: None,
        },
    ]);
    let wick_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/perps/size")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "asset": "SOL",
                        "side": "long",
                        "max_loss_budget_micro": 50_000_000u64,
                        "stop_loss_price_micro": 50_000_000u64
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wick_resp.status(), StatusCode::CONFLICT);

    // 4. POST /api/predictions/order rejects < $5.00 order with 400 Bad Request
    let small_pred_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/predictions/order")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "venue": "jupiter_prediction",
                        "owner_pubkey": "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD",
                        "market_id": "POLY-3215008",
                        "is_yes": true,
                        "is_buy": true,
                        "deposit_amount_micro": 2_000_000u64
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(small_pred_resp.status(), StatusCode::BAD_REQUEST);

    // 5. POST /api/audit/unlinkability catches CloseAccount rent sweep & persists to SQLite history
    let audit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/audit/unlinkability")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "root_wallet": root, "session_wallet": session }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(audit_resp.status(), StatusCode::OK);
    let audit_json = read_body_json(audit_resp).await;
    assert_eq!(audit_json["linked"], true);
    assert_eq!(audit_json["grade"], "F");

    let hist_resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/audit/history").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(hist_resp.status(), StatusCode::OK);
    let hist_json = read_body_json(hist_resp).await;
    let audits = hist_json["audits"].as_array().unwrap();
    assert_eq!(audits.len(), 1);
    let commitment = audits[0]["root_commitment"].as_str().unwrap();
    assert!(commitment.starts_with("sha256:"));
    assert!(!hist_json.to_string().contains(root), "plaintext root wallet must never leak in audit history");

    // 5b. GET /api/wallet/balances rejects invalid wallet and returns balance payload for valid wallet
    let bad_bal = app
        .clone()
        .oneshot(Request::builder().uri("/api/wallet/balances?wallet=not-a-pubkey").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(bad_bal.status(), StatusCode::BAD_REQUEST);

    let ok_bal = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/wallet/balances?wallet={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_bal.status(), StatusCode::OK);

    // 6. POST /api/viewing-key/verify cryptographically verifies Ed25519 envelope without decryption key
    let scope = ViewingKeyScope {
        cluster: "mainnet-beta".into(),
        session_index: 0,
        scope_id: "audit".into(),
    };
    let vk = derive_viewing_key(&[9u8; 32], &scope).unwrap();
    let signer = SigningKey::generate(&mut OsRng);
    let attestor = SolanaPubkey::from_bytes(signer.verifying_key().to_bytes());
    let payload = AuditSessionPayload {
        root_wallet: SolanaPubkey::parse(root).unwrap(),
        session_wallet: SolanaPubkey::parse(session).unwrap(),
        exit_recipient: SolanaPubkey::parse("SMRTzfY6DfH5ik3TKiyLFfXexV8uSG3d2UksSCYdunG").unwrap(),
        venue: "jupiter_perps".into(),
        deposited_usdc: MicroUsd(50_000_000),
        realized_pnl_usdc: SignedMicroUsd(5_000_000),
        fees_paid_usdc: MicroUsd(350_000),
        net_exit_usdc: MicroUsd(54_650_000),
        association_set_root_hex: "0b".repeat(32),
        tx_signatures: vec!["5sig".into()],
        issued_at_unix: now,
    };
    let env = encrypt_and_attest(&payload, scope, &vk, &signer).unwrap();
    let vk_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/viewing-key/verify")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "envelope": env, "expected_attestor": attestor }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(vk_resp.status(), StatusCode::OK);
    let vk_json = read_body_json(vk_resp).await;
    assert_eq!(vk_json["valid"], true);
}
