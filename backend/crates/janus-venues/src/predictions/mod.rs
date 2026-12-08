pub mod jupiter;
pub mod world;

/// Bounded retry for venue rate limits. Retries only 429 and 503: the venue says it did not
/// process the request, so a retry is safe even for order submission (no double execution).
/// At most two retries, backoff 300ms then 900ms (+ jitter), honoring `Retry-After` up to 2s.
#[async_trait::async_trait]
pub trait SendRetrying {
    async fn send_retrying(self) -> Result<reqwest::Response, reqwest::Error>;
}

#[async_trait::async_trait]
impl SendRetrying for reqwest::RequestBuilder {
    async fn send_retrying(self) -> Result<reqwest::Response, reqwest::Error> {
        const MAX_RETRIES: u32 = 2;
        let mut attempt = 0u32;
        let mut current = self;
        loop {
            let spare = current.try_clone();
            let resp = current.send().await?;
            let status = resp.status().as_u16();
            let retryable = status == 429 || status == 503;
            let Some(next) = spare.filter(|_| retryable && attempt < MAX_RETRIES) else {
                return Ok(resp);
            };
            let retry_after_ms = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(|s| (s * 1000).min(2000));
            let jitter = (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
                % 150) as u64;
            let backoff = retry_after_ms.unwrap_or(300 * 3u64.pow(attempt)) + jitter;
            tracing::warn!(status, attempt = attempt + 1, backoff_ms = backoff, url = %resp.url().path(), "venue rate-limited; retrying");
            tokio::time::sleep(std::time::Duration::from_millis(backoff)).await;
            attempt += 1;
            current = next;
        }
    }
}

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
    pub no_bid_bps: Option<u16>,
    pub no_ask_bps: Option<u16>,
    pub volume_micro_usd: u64,
    pub close_time_unix: Option<i64>,
    pub rules_primary: Option<String>,
    pub rules_secondary: Option<String>,
    pub resolve_at_unix: Option<i64>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedEvent {
    pub venue: String,
    pub event_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub category: String,
    pub is_live: bool,
    pub volume_micro_usd: u64,
    pub volume_24h_micro_usd: u64,
    pub close_time_unix: Option<i64>,
    /// When the event opened for trading (drives the "New" feed). None when the venue omits it.
    #[serde(default)]
    pub open_time_unix: Option<i64>,
    /// When the game/event itself starts (kickoff), if the venue says. Drives "Upcoming".
    #[serde(default)]
    pub starts_at_unix: Option<i64>,
    pub close_condition: Option<String>,
    pub rules_pdf: Option<String>,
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

    pub fn world_adapter(&self) -> Result<&world::WorldAdapter, PredictionError> {
        self.world
            .as_deref()
            .ok_or_else(|| PredictionError::VenueDisabled("world".into()))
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

    /// Search every enabled venue with its native search endpoint. A venue that fails is
    /// skipped so one outage never blanks the palette.
    pub async fn search_all_events(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let jup = self.jupiter.search_events(query, limit);
        let (jup, world) = match &self.world {
            Some(w) => {
                let (j, w) = tokio::join!(jup, w.search_events(query, limit));
                (j, w.ok())
            }
            None => (jup.await, None),
        };
        let mut events = match (jup, &world) {
            (Ok(e), _) => e,
            (Err(e), None) => return Err(e),
            (Err(_), Some(_)) => Vec::new(),
        };
        events.extend(world.unwrap_or_default());
        Ok(events)
    }

    /// One page of a home-feed section ("trending" | "live" | "upcoming" | "new") from every
    /// enabled venue, concurrently. A venue that fails is skipped (logged) unless all fail.
    /// Returns each venue's page separately so the caller can merge and say whether more exist.
    pub async fn list_section(
        &self,
        section: &str,
        category: Option<&str>,
        start: usize,
        limit: usize,
    ) -> Result<Vec<(String, Vec<NormalizedEvent>, bool)>, PredictionError> {
        let jup = self.jupiter.list_section(section, category, start, limit);
        let (jup, world) = match &self.world {
            Some(w) => {
                let (j, w) = tokio::join!(jup, w.list_section(section, category, start, limit));
                (j, Some(w))
            }
            None => (jup.await, None),
        };
        let mut out = Vec::new();
        let mut last_err = None;
        for (venue, res) in [("jupiter_prediction", Some(jup)), ("world", world)] {
            match res {
                Some(Ok((ev, more))) => out.push((venue.to_string(), ev, more)),
                Some(Err(e)) => {
                    tracing::warn!(venue, section, error = %e, "venue section failed; serving others");
                    last_err = Some(e);
                }
                None => {}
            }
        }
        match (out.is_empty(), last_err) {
            (true, Some(e)) => Err(e),
            _ => Ok(out),
        }
    }

    pub async fn list_all_events(
        &self,
        limit_per_venue: usize,
    ) -> Result<Vec<NormalizedEvent>, PredictionError> {
        // Degrade gracefully: query venues concurrently and keep whatever succeeds. Only when
        // every enabled venue fails is it an error.
        let jup = self.jupiter.list_events(limit_per_venue);
        let (jup, world) = match &self.world {
            Some(w) => {
                let (j, w) = tokio::join!(jup, w.list_events(limit_per_venue));
                (j, Some(w))
            }
            None => (jup.await, None),
        };
        let mut events = Vec::new();
        let mut last_err = None;
        match jup {
            Ok(mut e) => events.append(&mut e),
            Err(e) => {
                tracing::warn!(venue = "jupiter_prediction", error = %e, "venue list failed; serving others");
                last_err = Some(e);
            }
        }
        match world {
            Some(Ok(mut e)) => events.append(&mut e),
            Some(Err(e)) => {
                tracing::warn!(venue = "world", error = %e, "venue list failed; serving others");
                last_err = Some(e);
            }
            None => {}
        }
        match (events.is_empty(), last_err) {
            (true, Some(e)) => Err(e),
            _ => Ok(events),
        }
    }
}
