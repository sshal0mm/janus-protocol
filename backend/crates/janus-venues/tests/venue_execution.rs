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

    let reg_with_world = PredictionRegistry::from_env(client, None, Some("world-test-key".into()));
    assert!(reg_with_world.world_enabled());
    assert_eq!(
        reg_with_world.active_venue_ids(),
        vec!["jupiter_prediction", "world"]
    );
    assert!(reg_with_world.get("world").is_ok());
}

#[test]
fn jupiter_prediction_parses_micro_usd_volumes_accurately() {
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
                "title": "25 bps increase",
                "pricing": { "buyYesPriceUsd": 620000, "volume": "5000000000" }
            }]
        }]
    });
    let events = JupiterPredictionAdapter::parse_events_json(&fixture);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].volume_micro_usd, 105_130_110_000_000); // $105.13M, NOT $105T!
    assert_eq!(events[0].volume_24h_micro_usd, 10_073_284_000_000);
    assert_eq!(events[0].markets[0].market_id, "POLY-3215008");
    assert_eq!(events[0].markets[0].yes_ask_bps, Some(6200));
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
