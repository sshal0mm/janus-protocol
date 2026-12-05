use janus_core::{CustodyRiskParams, Side, SolanaPubkey};
use janus_solana::{
    decode_custody, decode_pool, derive_ata, derive_position_pda, derive_position_request_pda,
    parse_transaction_v1, serialize_create_decrease_position_request2,
    serialize_create_increase_position_market_request, CreateDecreasePositionRequest2Params,
    CreateIncreasePositionMarketRequestParams, HttpSolanaRpcPool, PerpsSide, RequestChange,
    RequestType, SolanaClusterRpc, SolanaRpcConfig, JLP_POOL_PUBKEY, SOL_CUSTODY_PUBKEY,
    SPL_TOKEN_PROGRAM_ID, USDC_CUSTODY_PUBKEY,
};
use serde_json::json;

#[test]
fn rpc_get_transaction_payload_forces_version_1() {
    let payload = HttpSolanaRpcPool::build_get_tx_payload("5sigExample");
    assert_eq!(payload["method"], "getTransaction");
    assert_eq!(payload["params"][1]["encoding"], "jsonParsed");
    assert_eq!(payload["params"][1]["maxSupportedTransactionVersion"], 1);
}

#[test]
fn parsed_tx_v1_extracts_alts_ata_owners_creations_and_close_account_sweeps() {
    let sample = json!({
        "slot": 380_000_000u64,
        "blockTime": 1_796_500_123i64,
        "version": 0,
        "meta": {
            "err": null,
            "fee": 5000u64,
            "computeUnitsConsumed": 42_541u64,
            "preBalances": [1_000_000_000u64, 500_000_000u64, 0u64, 2_039_280u64],
            "postBalances": [997_955_720u64, 500_000_000u64, 2_039_280u64, 0u64],
            "loadedAddresses": {
                "writable": ["AltWritable111111111111111111111111111111111"],
                "readonly": ["AltReadonly111111111111111111111111111111111"]
            },
            "preTokenBalances": [{
                "accountIndex": 3,
                "mint": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "owner": "GhostWallet11111111111111111111111111111111",
                "uiTokenAmount": { "amount": "50000000" }
            }],
            "postTokenBalances": [{
                "accountIndex": 2,
                "mint": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "owner": "GhostWallet11111111111111111111111111111111",
                "uiTokenAmount": { "amount": "50000000" }
            }],
            "innerInstructions": [{
                "index": 0,
                "instructions": [{
                    "programId": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
                    "parsed": {
                        "type": "closeAccount",
                        "info": {
                            "account": "OldTempAta11111111111111111111111111111111",
                            "destination": "RootSweep111111111111111111111111111111111",
                            "owner": "GhostWallet11111111111111111111111111111111"
                        }
                    }
                }]
            }]
        },
        "transaction": {
            "message": {
                "accountKeys": [
                    { "pubkey": "FunderPayer11111111111111111111111111111111" },
                    { "pubkey": "Program111111111111111111111111111111111111" }
                ],
                "instructions": [{
                    "programId": "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL",
                    "parsed": {
                        "type": "createIdempotent",
                        "info": {
                            "source": "FunderPayer11111111111111111111111111111111",
                            "account": "NewGhostAta11111111111111111111111111111111",
                            "wallet": "GhostWallet11111111111111111111111111111111",
                            "mint": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
                        }
                    }
                }]
            }
        }
    });

    let parsed = parse_transaction_v1("SigV1Sample", &sample).unwrap();
    assert_eq!(parsed.fee_payer.as_deref(), Some("FunderPayer11111111111111111111111111111111"));
    assert_eq!(parsed.loaded_writable, vec!["AltWritable111111111111111111111111111111111"]);
    assert_eq!(parsed.loaded_readonly, vec!["AltReadonly111111111111111111111111111111111"]);
    assert_eq!(parsed.ata_creations.len(), 1);
    assert_eq!(parsed.ata_creations[0].funding_payer, "FunderPayer11111111111111111111111111111111");
    assert_eq!(parsed.closed_accounts.len(), 1);
    assert_eq!(parsed.closed_accounts[0].destination, "RootSweep111111111111111111111111111111111");
    assert_eq!(parsed.token_activities.len(), 2);
}

#[test]
fn pure_rust_pda_derivation_and_anchor_ix_serialization_work() {
    let owner = SolanaPubkey::parse("9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD").unwrap();
    let usdc = SolanaPubkey::parse("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v").unwrap();
    let tok_prog = SolanaPubkey::parse(SPL_TOKEN_PROGRAM_ID).unwrap();
    let pool = SolanaPubkey::parse(JLP_POOL_PUBKEY).unwrap();
    let sol_custody = SolanaPubkey::parse(SOL_CUSTODY_PUBKEY).unwrap();
    let usdc_custody = SolanaPubkey::parse(USDC_CUSTODY_PUBKEY).unwrap();

    // Must match @solana/spl-token and @solana/web3.js findProgramAddressSync exactly!
    let (ata, _) = derive_ata(&owner, &usdc, &tok_prog).unwrap();
    assert_eq!(ata.as_str(), "GrZDM79zohfTcdNcNfKs7tdgHSpPXb1kFVSZax4meVZ8");

    let (pos, pos_bump) =
        derive_position_pda(&owner, &pool, &sol_custody, &usdc_custody, Side::Long).unwrap();
    assert_eq!(pos.as_str(), "BmbXY5oGyFMJ9vMVRLbNPwZhr7EQJcfgwUEVAfi6e21e");
    assert_eq!(pos_bump, 252);
    let (pos_req, _) = derive_position_request_pda(&pos, 42, RequestChange::Increase).unwrap();
    assert_ne!(pos, pos_req);

    let inc_bytes = serialize_create_increase_position_market_request(
        &CreateIncreasePositionMarketRequestParams {
            size_usd_delta: 500_000_000,
            collateral_token_delta: 50_000_000,
            side: PerpsSide::Long,
            price_slippage: 56_000_000,
            jupiter_minimum_out: None,
            counter: 42,
        },
    )
    .unwrap();
    assert_eq!(hex_prefix(&inc_bytes[..8]), "b855c71869ab9c38");

    let dec_bytes = serialize_create_decrease_position_request2(
        &CreateDecreasePositionRequest2Params {
            collateral_usd_delta: 0,
            size_usd_delta: 500_000_000,
            request_type: RequestType::Trigger,
            price_slippage: None,
            jupiter_minimum_out: None,
            trigger_price: Some(50_000_000),
            trigger_above_threshold: Some(false),
            entire_position: Some(true),
            counter: 43,
        },
    )
    .unwrap();
    assert_eq!(hex_prefix(&dec_bytes[..8]), "6940c952fa0e6d4d");
}

fn hex_prefix(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[tokio::test]
#[ignore = "Live mainnet Helius RPC smoke test decoding real Jupiter Perps Pool & SOL Custody bytes"]
async fn live_mainnet_decodes_jupiter_perps_pool_and_sol_custody() {
    let env_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.env");
    let raw_env = std::fs::read_to_string(env_path).expect("read .env");
    let rpc_url = raw_env
        .lines()
        .find_map(|l| l.strip_prefix("SOLANA_RPC_URL="))
        .expect("SOLANA_RPC_URL present in .env")
        .trim()
        .to_string();

    let pool_client = HttpSolanaRpcPool::new(SolanaRpcConfig::new(rpc_url, None)).unwrap();

    let pool_bytes = pool_client
        .get_account_info_base64(JLP_POOL_PUBKEY)
        .await
        .unwrap()
        .expect("JLP Pool exists");
    let pool = decode_pool(&pool_bytes).expect("Pool Borsh layout matches live mainnet");
    assert!(!pool.custodies.is_empty());
    assert!(pool.aum_usd > 0);
    println!("Live JLP Pool name={}, custodies={}, aum_usd={}", pool.name, pool.custodies.len(), pool.aum_usd);

    let sol_bytes = pool_client
        .get_account_info_base64(SOL_CUSTODY_PUBKEY)
        .await
        .unwrap()
        .expect("SOL Custody exists");
    let sol_custody = decode_custody(&sol_bytes).expect("Custody Borsh layout matches live mainnet");
    let risk: CustodyRiskParams = sol_custody.to_risk_params();
    assert!(risk.max_leverage_scaled_bps > 0);
    println!(
        "Live SOL Custody decimals={}, increase_bps={}, decrease_bps={}, max_leverage={}",
        sol_custody.decimals,
        risk.increase_position_bps,
        risk.decrease_position_bps,
        risk.max_leverage_scaled_bps
    );
}
