use janus_venues::{
    BuildPredictionOrderReq, JupiterPerpsClient, JupiterPredictionAdapter, PredictionError,
    PredictionRegistry, PredictionVenue, WorldAdapter, WORLD_CASH_MINT,
};
use reqwest::Client;
use serde_json::json;

#[test]
fn prediction_registry_activates_world_only_when_key_present() {
    let client = Client::new();
    let reg_no_world = PredictionRegistry::from_env(client.clone(), None, None);
    assert!(!reg_no_world.world_enabled());
    assert_eq!(reg_no_world.active_venue_ids(), vec!["jupiter_prediction"]);
    assert!(matches!(
        reg_no_world.get("world"),
        Err(PredictionError::VenueDisabled(_))
    ));

    let reg_with_world = PredictionRegistry::from_env(client.clone(), None, Some("world-test-key".into()));
    assert!(reg_with_world.world_enabled());
    assert_eq!(
        reg_with_world.active_venue_ids(),
        vec!["jupiter_prediction", "world"]
    );
    assert!(reg_with_world.get("world").is_ok());

    let reg_world_only = PredictionRegistry::with_venues(client, None, Some("world-test-key".into()), false);
    assert_eq!(reg_world_only.active_venue_ids(), vec!["world"]);
    assert!(matches!(
        reg_world_only.get("jupiter_prediction"),
        Err(PredictionError::VenueDisabled(_))
    ));
}

#[test]
fn jupiter_prediction_parses_micro_usd_volumes_bid_ask_and_float_orderbook_accurately() {
    let fixture = json!({
        "data": [{
            "eventId": "POLY-770450",
            "isLive": false,
            "category": "economics",
            "metadata": { "title": "Fed Decision in December?" },
            "volumeUsd": "105130110000000",
            "volume24hr": "10073284000000",
            "markets": [{
                "marketId": "POLY-3215008",
                "status": "open",
                "title": "No change",
                "pricing": { "sellYesPriceUsd": 610000, "buyYesPriceUsd": 620000, "volume": 22339810 }
            }]
        }]
    });
    let events = JupiterPredictionAdapter::parse_events_json(&fixture);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].volume_micro_usd, 105_130_110_000_000); // $105.13M
    assert_eq!(events[0].volume_24h_micro_usd, 10_073_284_000_000);
    assert_eq!(events[0].markets[0].market_id, "POLY-3215008");
    assert_eq!(events[0].markets[0].yes_bid_bps, Some(6100));
    assert_eq!(events[0].markets[0].yes_ask_bps, Some(6200));
    assert_eq!(events[0].markets[0].volume_micro_usd, 22_339_810_000_000);

    let ob_yes = json!([[61, 1166.66], [60, 500]]);
    let levels = JupiterPredictionAdapter::parse_ob_side(Some(&ob_yes));
    assert_eq!(levels.len(), 2);
    assert_eq!(levels[0].size, 1167);
}

#[tokio::test]
async fn jupiter_prediction_blocks_buy_orders_below_five_dollars_before_network() {
    let adapter = JupiterPredictionAdapter::new(Client::new(), None);
    let err = adapter
        .build_order(&BuildPredictionOrderReq {
            owner_pubkey: "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD".into(),
            market_id: "POLY-3215008".into(),
            position_pubkey: None,
            output_mint: None,
            input_mint: None,
            is_yes: true,
            is_buy: true,
            deposit_amount_micro: 4_999_999,
            contracts_micro: None,
            slippage_bps: None,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, PredictionError::BelowMinimumOrder { .. }));
}

#[tokio::test]
async fn world_adapter_rejects_lander_jsonrpc_errors_and_missing_close_amount() {
    let err = WorldAdapter::parse_lander_response(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "error": { "code": -32002, "message": "Transaction simulation failed" }
    }))
    .unwrap_err();
    assert!(matches!(err, PredictionError::ApiError { status: 502, .. }));

    let world = WorldAdapter::new(Client::new(), "test-key");
    let close_err = world
        .build_close_position(
            "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD",
            "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(close_err, PredictionError::MissingParam("amount_micro")));
}

#[test]
fn world_lander_payload_sets_skip_preflight_true() {
    let payload = WorldAdapter::build_lander_rpc_payload("AQABAg==");
    assert_eq!(payload["method"], "sendTransaction");
    assert_eq!(payload["params"][0], "AQABAg==");
    assert_eq!(payload["params"][1]["encoding"], "base64");
    assert_eq!(payload["params"][1]["skipPreflight"], true);
    assert_eq!(WORLD_CASH_MINT, "CASHx9KJUStyftLFWGvEVf59SGeG9sh5FfcnZMVPCASH");
}

#[test]
fn jupiter_perps_client_constructs_cleanly() {
    let _ = JupiterPerpsClient::new(Client::new(), Some("jup_key".into()));
}
