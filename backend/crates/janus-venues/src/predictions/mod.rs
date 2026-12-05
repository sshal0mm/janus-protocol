pub mod jupiter;
pub mod world;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedMarket {
    pub venue: String,
    pub market_id: String,
    pub title: String,
    pub status: String,
    pub yes_mint: Option<String>,
    pub no_mint: Option<String>,
    pub yes_bid_bps: Option<u16>,
    pub yes_ask_bps: Option<u16>,
    pub volume_micro_usd: u64,
    pub close_time_unix: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedEvent {
    pub venue: String,
    pub event_id: String,
    pub title: String,
    pub category: String,
    pub is_live: bool,
    pub volume_micro_usd: u64,
    pub volume_24h_micro_usd: u64,
    pub image_url: Option<String>,
    pub markets: Vec<NormalizedMarket>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderbookLevel {
    pub price_cents: u16,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedOrderbook {
    pub venue: String,
    pub market_id: String,
    pub yes_levels: Vec<OrderbookLevel>,
    pub no_levels: Vec<OrderbookLevel>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildPredictionOrderReq {
    pub owner_pubkey: String,
    pub market_id: String,
    #[serde(default)]
    pub position_pubkey: Option<String>,
    /// Optional explicit output mint (used by World `quote-api.world.xyz/order`).
    #[serde(default)]
    pub output_mint: Option<String>,
    /// Optional explicit input mint (defaults to USDC).
    #[serde(default)]
    pub input_mint: Option<String>,
    pub is_yes: bool,
    pub is_buy: bool,
    /// Micro-USD collateral for buys (`>= 5_000_000` on Jupiter Prediction) or micro-contracts for sells.
    pub deposit_amount_micro: u64,
    #[serde(default)]
    pub contracts_micro: Option<u64>,
    #[serde(default)]
    pub slippage_bps: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsignedOrderTx {
    pub venue: String,
    pub transaction_base64: String,
    /// `true` for World (requires `partiallySignTransaction` + Lander); `false` for Jupiter Prediction.
    pub requires_partial_sign: bool,
    pub blockhash: Option<String>,
    pub last_valid_block_height: Option<u64>,
    pub execution_context: Option<Value>,
    pub order_meta: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutePredictionOrderReq {
    pub signed_transaction_base64: String,
    #[serde(default)]
    pub context: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionReceipt {
    pub venue: String,
    pub signature: Option<String>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PredictionError {
    #[error("Invalid wallet pubkey '{0}'")]
    InvalidWallet(String),
    #[error("Minimum buy order on {venue} is ${min_dollars:.2} ({min_micro} micro-USD), got {got_micro}")]
    BelowMinimumOrder {
        venue: &'static str,
        min_dollars: f64,
        min_micro: u64,
        got_micro: u64,
    },
    #[error("Venue '{0}' is disabled or missing required configuration")]
    VenueDisabled(String),
    #[error("Missing required parameter: {0}")]
    MissingParam(&'static str),
    #[error("HTTP error calling prediction venue: {0}")]
    Http(String),
    #[error("Venue returned API error ({status}): {body}")]
    ApiError { status: u16, body: String },
}

#[async_trait]
pub trait PredictionVenue: Send + Sync {
    fn id(&self) -> &'static str;

    async fn list_events(&self, limit: usize) -> Result<Vec<NormalizedEvent>, PredictionError>;

    async fn get_orderbook(&self, market_id: &str)
        -> Result<NormalizedOrderbook, PredictionError>;

    async fn build_order(&self, req: &BuildPredictionOrderReq)
        -> Result<UnsignedOrderTx, PredictionError>;

    async fn execute_signed_order(
        &self,
        req: &ExecutePredictionOrderReq,
    ) -> Result<ExecutionReceipt, PredictionError>;

    async fn get_positions(&self, owner_pubkey: &str) -> Result<Value, PredictionError>;

    async fn build_close_position(
        &self,
        owner_pubkey: &str,
        position_pubkey: &str,
        amount_micro: Option<u64>,
    ) -> Result<UnsignedOrderTx, PredictionError>;

    async fn build_claim_payout(
        &self,
        owner_pubkey: &str,
        position_pubkey: &str,
    ) -> Result<UnsignedOrderTx, PredictionError>;
}

pub struct PredictionRegistry {
    jupiter: Arc<jupiter::JupiterPredictionAdapter>,
    world: Option<Arc<world::WorldAdapter>>,
}

impl PredictionRegistry {
    pub fn from_env(
        client: reqwest::Client,
        jup_api_key: Option<String>,
        world_api_key: Option<String>,
    ) -> Self {
        let jupiter = Arc::new(jupiter::JupiterPredictionAdapter::new(
            client.clone(),
            jup_api_key,
        ));
        let world = world_api_key
            .filter(|k| !k.trim().is_empty())
            .map(|k| Arc::new(world::WorldAdapter::new(client, k)));
        Self { jupiter, world }
    }

    pub fn active_venue_ids(&self) -> Vec<&'static str> {
        let mut ids = vec![self.jupiter.id()];
        if let Some(w) = &self.world {
            ids.push(w.id());
        }
        ids
    }

    pub fn world_enabled(&self) -> bool {
        self.world.is_some()
    }

    pub fn jupiter_adapter(&self) -> &jupiter::JupiterPredictionAdapter {
        &self.jupiter
    }

    pub fn get(&self, venue_id: &str) -> Result<Arc<dyn PredictionVenue>, PredictionError> {
        match venue_id.trim().to_ascii_lowercase().as_str() {
            "jupiter_prediction" | "jupiter" => Ok(self.jupiter.clone()),
            "world" => self
                .world
                .clone()
                .map(|w| w as Arc<dyn PredictionVenue>)
                .ok_or_else(|| PredictionError::VenueDisabled("world".into())),
            other => Err(PredictionError::VenueDisabled(other.to_string())),
        }
    }

    pub async fn list_all_events(
        &self,
        limit_per_venue: usize,
    ) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let mut events = self.jupiter.list_events(limit_per_venue).await?;
        if let Some(w) = &self.world {
            if let Ok(mut world_events) = w.list_events(limit_per_venue).await {
                events.append(&mut world_events);
            }
        }
        Ok(events)
    }
}
