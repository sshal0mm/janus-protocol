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
    let small_pred_json = read_body_json(small_pred_resp).await;
    assert_eq!(small_pred_json["error"], "below_minimum_order");

    // 5. POST /api/audit/unlinkability catches CloseAccount rent sweep & never exposes /api/audit/history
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
    assert_eq!(hist_resp.status(), StatusCode::NOT_FOUND);

    // Wire-level OFAC test: spoofed clean JSON senderAddress with OFAC fee_payer inside signedTransaction
    use base64::Engine;
    let ofac_bytes: [u8; 32] = bs58::decode(EMBEDDED_OFAC_SOL_ADDRESSES[0])
        .into_vec()
        .unwrap()
        .try_into()
        .unwrap();
    let mut wire_tx = vec![1u8]; // 1 sig
    wire_tx.extend_from_slice(&[0u8; 64]); // dummy sig
    wire_tx.extend_from_slice(&[0x80, 1, 0, 0, 1]); // v0, header(1,0,0), 1 account
    wire_tx.extend_from_slice(&ofac_bytes);

    // 5a. Execution builders enforce OFAC SDN block (HTTP 403)
    for (uri, body) in [
        (
            "/api/privacy/relay/deposit",
            json!({
                "is_spl": true,
                "payload": {
                    "senderAddress": root,
                    "signedTransaction": base64::engine::general_purpose::STANDARD.encode(&wire_tx)
                }
            }),
        ),
        (
            "/api/privacy/relay/deposit",
            json!({
                "is_spl": true,
                "payload": {
                    "senderAddress": EMBEDDED_OFAC_SOL_ADDRESSES[0],
                    "signedTransaction": "AQ=="
                }
            }),
        ),
        (
            "/api/predictions/order",
            json!({
                "venue": "jupiter_prediction",
                "owner_pubkey": root,
                "market_id": "POLY-3215008",
                "is_yes": true,
                "is_buy": true,
                "deposit_amount_micro": 6_000_000u64
            }),
        ),
        (
            "/api/phoenix/order/build",
            json!({
                "authority": root,
                "symbol": "SOL",
                "side": "long",
                "kind": "market",
                "quantity": 0.25
            }),
        ),
        (
            "/api/privacy/relay/withdraw",
            json!({
                "is_spl": true,
                "payload": { "recipient": root }
            }),
        ),
    ] {
        let blocked_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            blocked_resp.status(),
            StatusCode::FORBIDDEN,
            "OFAC wallet must be blocked at {uri}"
        );
    }

    // 5a-2. Direct-exit compliance check rejects OFAC recipient even with a clean root_wallet
    let exit_ofac_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/compliance/exit-check")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "root_wallet": session,
                        "recipient": root
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exit_ofac_resp.status(), StatusCode::FORBIDDEN);
    let exit_ofac_json = read_body_json(exit_ofac_resp).await;
    assert_eq!(exit_ofac_json["allowed"], false);
    assert_eq!(exit_ofac_json["error"], "ofac_sanctioned");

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
        unrealized_pnl_usdc: Some(SignedMicroUsd(0)),
        fees_paid_usdc: MicroUsd(350_000),
        fees_excluded: false,
        net_exit_usdc: MicroUsd(54_650_000),
        association_set_root_hex: "0b".repeat(32),
        tx_signatures: vec!["5sig".into()],
        accounting_note: None,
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

#[tokio::test]
async fn shield_gas_swap_validates_inputs_and_requires_jupiter_key() {
    let state = AppState::for_tests(Arc::new(MockApiRpc {
        sigs: HashMap::new(),
        txs: HashMap::new(),
    }));
    let app = build_router(state);

    let bad_pubkey = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shield/gas-swap/order")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "taker_pubkey": "not-a-pubkey", "amount_usdc_micro": 500_000 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_pubkey.status(), StatusCode::BAD_REQUEST);

    let too_small = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shield/gas-swap/order")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "taker_pubkey": "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
                        "amount_usdc_micro": 100_000
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(too_small.status(), StatusCode::BAD_REQUEST);

    let too_large = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shield/gas-swap/order")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "taker_pubkey": "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
                        "amount_usdc_micro": 100_000_000
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(too_large.status(), StatusCode::BAD_REQUEST);

    let unconfigured = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shield/gas-swap/order")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "taker_pubkey": "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
                        "amount_usdc_micro": 500_000
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unconfigured.status(), StatusCode::SERVICE_UNAVAILABLE);

    let bad_nullifier = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/privacy/nullifiers/check")
                .header("content-type", "application/json")
                .body(Body::from(json!({ "pdas": ["not-a-pubkey"] }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_nullifier.status(), StatusCode::BAD_REQUEST);

    let ok_nullifier = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/privacy/nullifiers/check")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "pdas": ["HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX"] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_nullifier.status(), StatusCode::OK);
    let nf_json = read_body_json(ok_nullifier).await;
    assert_eq!(nf_json["spent"], json!([false]));

    // POST /api/exec/send screens ALL static accounts (not just fee payer at index 0)
    use base64::Engine;
    let clean_bytes: [u8; 32] = bs58::decode("HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX")
        .into_vec()
        .unwrap()
        .try_into()
        .unwrap();
    let ofac_bytes: [u8; 32] = bs58::decode(EMBEDDED_OFAC_SOL_ADDRESSES[0])
        .into_vec()
        .unwrap()
        .try_into()
        .unwrap();
    let mut wire_tx = vec![1u8]; // 1 sig
    wire_tx.extend_from_slice(&[0u8; 64]); // dummy sig
    wire_tx.extend_from_slice(&[0x80, 1, 0, 0, 2]); // v0, header(1,0,0), 2 static accounts
    wire_tx.extend_from_slice(&clean_bytes);
    wire_tx.extend_from_slice(&ofac_bytes);

    let exec_ofac_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/exec/send")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "transaction": base64::engine::general_purpose::STANDARD.encode(&wire_tx)
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exec_ofac_resp.status(), StatusCode::FORBIDDEN);
    let exec_ofac_json = read_body_json(exec_ofac_resp).await;
    assert_eq!(exec_ofac_json["error"], "ofac_sanctioned");

    // POST /api/privacy/relay/withdraw screens recipientAta against OFAC even when recipient is clean
    let withdraw_ofac_ata = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/privacy/relay/withdraw")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "is_spl": true,
                        "payload": {
                            "recipient": "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
                            "recipientAta": EMBEDDED_OFAC_SOL_ADDRESSES[0]
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(withdraw_ofac_ata.status(), StatusCode::FORBIDDEN);
    let withdraw_ofac_json = read_body_json(withdraw_ofac_ata).await;
    assert_eq!(withdraw_ofac_json["error"], "ofac_sanctioned");

    // POST /api/privacy/relay/withdraw rejects mismatched canonical ATA for clean recipient
    let withdraw_bad_ata = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/privacy/relay/withdraw")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "is_spl": true,
                        "payload": {
                            "recipient": "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
                            "recipientAta": "JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(withdraw_bad_ata.status(), StatusCode::BAD_REQUEST);
    let withdraw_bad_json = read_body_json(withdraw_bad_ata).await;
    assert_eq!(withdraw_bad_json["error"], "invalid_recipient_ata");

    // POST /api/phoenix/register/send screens all static transaction accounts even when authority is clean
    let reg_ofac_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/phoenix/register/send")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "authority": "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
                        "transaction": base64::engine::general_purpose::STANDARD.encode(&wire_tx)
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reg_ofac_resp.status(), StatusCode::FORBIDDEN);
    let reg_ofac_json = read_body_json(reg_ofac_resp).await;
    assert_eq!(reg_ofac_json["error"], "ofac_sanctioned");
}
