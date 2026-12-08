use super::{
    BuildPredictionOrderReq, ExecutePredictionOrderReq, ExecutionReceipt, NormalizedEvent,
    NormalizedMarket, NormalizedOrderbook, OrderbookLevel, PredictionError, PredictionVenue,
    UnsignedOrderTx,
};
use async_trait::async_trait;
use super::SendRetrying;
use janus_core::SolanaPubkey;
use reqwest::Client;
use serde_json::{json, Value};

pub const JUP_PRED_BASE_URL: &str = "https://api.jup.ag/prediction/v1";
pub const JUP_PRED_MIN_BUY_MICRO_USD: u64 = 5_000_000; // $5.00
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

/// Percent-encode a path segment (RFC 3986 unreserved characters pass through).
fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Process-wide TTL cache for read-only chart/discovery feeds. Jupiter's keyless API rate-limits
/// short bursts, and one event page fans out to several markets, so identical reads within the TTL
/// are served locally (shared by every client of this backend).
pub(crate) mod read_cache {
    use serde_json::Value;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    const MAX_ENTRIES: usize = 2_000;

    fn map() -> &'static Mutex<HashMap<String, (Instant, Value)>> {
        CACHE.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub fn get(key: &str, ttl: Duration) -> Option<Value> {
        let guard = map().lock().ok()?;
        guard
            .get(key)
            .filter(|(at, _)| at.elapsed() < ttl)
            .map(|(_, v)| v.clone())
    }

    /// Value and its age, however old (for serve-stale-while-refreshing).
    pub fn get_aged(key: &str) -> Option<(Duration, Value)> {
        let guard = map().lock().ok()?;
        guard.get(key).map(|(at, v)| (at.elapsed(), v.clone()))
    }

    static REFRESHING: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    /// True if the caller should start a background refresh (only one per key at a time).
    pub fn begin_refresh(key: &str) -> bool {
        REFRESHING
            .get_or_init(|| Mutex::new(Default::default()))
            .lock()
            .map(|mut s| s.insert(key.to_string()))
            .unwrap_or(false)
    }
    pub fn end_refresh(key: &str) {
        if let Some(m) = REFRESHING.get() {
            if let Ok(mut s) = m.lock() {
                s.remove(key);
            }
        }
    }

    /// Stale-while-revalidate: fresh hits return at once; up to `stale` old, the cached value
    /// returns at once while one background task refreshes it; otherwise fetch and wait.
    pub async fn swr<F, Fut>(
        key: String,
        fresh: Duration,
        stale: Duration,
        fetch: F,
    ) -> Result<Value, super::PredictionError>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<Value, super::PredictionError>> + Send + 'static,
    {
        if let Some((age, v)) = get_aged(&key) {
            if age < fresh {
                return Ok(v);
            }
            if age < stale {
                if begin_refresh(&key) {
                    tokio::spawn(async move {
                        match fetch().await {
                            Ok(j) => put(key.clone(), j),
                            Err(e) => tracing::warn!(error = %e, key, "background refresh failed; serving cached"),
                        }
                        end_refresh(&key);
                    });
                }
                return Ok(v);
            }
        }
        let v = fetch().await?;
        put(key, v.clone());
        Ok(v)
    }

    pub fn put(key: String, value: Value) {
        if let Ok(mut guard) = map().lock() {
            if guard.len() >= MAX_ENTRIES {
                guard.clear();
            }
            guard.insert(key, (Instant::now(), value));
        }
    }
}

#[derive(Debug, Clone)]
pub struct JupiterPredictionAdapter {
    client: Client,
    base_url: String,
    api_key: Option<String>,
}

impl JupiterPredictionAdapter {
    async fn fetch_events_json(&self, limit: usize) -> Result<serde_json::Value, PredictionError> {
        let url = format!("{}/events?limit={}&includeMarkets=true", self.base_url, limit);
        let resp = self
            .apply_auth(self.client.get(url))
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    /// One page of Jupiter's own home-feed filter (`new` | `live` | `trending` | `upcoming`),
    /// cached 20s per page. Returns the events and whether Jupiter has more.
    pub async fn list_section(
        &self,
        section: &str,
        category: Option<&str>,
        start: usize,
        limit: usize,
    ) -> Result<(Vec<NormalizedEvent>, bool), PredictionError> {
        let filter = match section {
            "live" | "upcoming" | "new" => section,
            _ => "trending",
        };
        const CATS: &[&str] = &[
            "crypto", "sports", "politics", "esports", "culture", "economics", "tech", "finance",
            "climate & science", "weather", "mentions",
        ];
        let cat = match category {
            None => "",
            Some(c) if CATS.contains(&c) => c,
            // A category Jupiter doesn't list: nothing to show from this venue.
            Some(_) => return Ok((Vec::new(), false)),
        };
        let limit = limit.clamp(1, 100);
        let cat_q = if cat.is_empty() { String::new() } else { format!("&category={}", cat.replace(' ', "%20").replace('&', "%26")) };
        let url = format!(
            "{}/events?filter={filter}{cat_q}&start={start}&limit={limit}&includeMarkets=true",
            self.base_url
        );
        let key = format!("jup:section:{filter}:{cat}:{start}:{limit}");
        let me = self.clone();
        let json = read_cache::swr(key, std::time::Duration::from_secs(20), std::time::Duration::from_secs(900), move || {
            let me = me.clone();
            let url = url.clone();
            async move {
                let resp = me
                    .apply_auth(me.client.get(url))
                    .send_retrying()
                    .await
                    .map_err(|e| PredictionError::Http(e.to_string()))?;
                Self::read_json(resp).await
            }
        })
        .await?;
        let more = json
            .pointer("/pagination/hasNext")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok((Self::parse_events_json(&json), more))
    }

    pub fn new(client: Client, api_key: Option<String>) -> Self {
        Self {
            client,
            base_url: JUP_PRED_BASE_URL.into(),
            api_key: api_key.filter(|k| !k.trim().is_empty()),
        }
    }

    pub fn with_base_url(
        client: Client,
        base_url: impl Into<String>,
        api_key: Option<String>,
    ) -> Self {
        Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.filter(|k| !k.trim().is_empty()),
        }
    }

    fn apply_auth(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(k) = &self.api_key {
            rb.header("x-api-key", k)
        } else {
            rb
        }
    }

    async fn read_json(resp: reqwest::Response) -> Result<Value, PredictionError> {
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        if !status.is_success() {
            return Err(PredictionError::ApiError {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text)
            .map_err(|e| PredictionError::Http(format!("Invalid JSON: {e}")))
    }

    fn parse_micro_usd(val: Option<&Value>) -> u64 {
        match val {
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
            Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
            _ => 0,
        }
    }

    /// Parses a single Jupiter Prediction event object (`events` array item or `/events/{id}`).
    pub fn parse_single_event(ev: &Value) -> NormalizedEvent {
        let meta = ev.get("metadata").unwrap_or(&Value::Null);
        let event_id = ev
            .get("eventId")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let title = meta
            .get("title")
            .or_else(|| ev.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or(&event_id)
            .to_string();
        let subtitle = meta
            .get("subtitle")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from);
        let category = ev
            .get("category")
            .and_then(|v| v.as_str())
            .unwrap_or("general")
            .to_string();
        let is_live = ev.get("isLive").and_then(|v| v.as_bool()).unwrap_or(false);
        let volume_micro_usd = Self::parse_micro_usd(ev.get("volumeUsd"));
        let volume_24h_micro_usd = Self::parse_micro_usd(ev.get("volume24hr"));
        let image_url = meta
            .get("imageUrl")
            .and_then(|v| v.as_str())
            .map(String::from);
        let close_condition = ev
            .get("closeCondition")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from);
        let rules_pdf = ev
            .get("rulesPdf")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from);

        let mut markets = Vec::new();
        if let Some(m_arr) = ev.get("markets").and_then(|m| m.as_array()) {
            for m in m_arr {
                let market_id = m
                    .get("marketId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let m_title = m
                    .get("title")
                    .or_else(|| m.get("metadata").and_then(|mm| mm.get("title")))
                    .and_then(|v| v.as_str())
                    .unwrap_or(&market_id)
                    .to_string();
                let pricing = m.get("pricing").unwrap_or(&Value::Null);
                let yes_bid = pricing
                    .get("sellYesPriceUsd")
                    .or_else(|| pricing.get("buyYesPriceUsd"))
                    .map(|v| (Self::parse_micro_usd(Some(v)) / 100) as u16);
                let yes_ask = pricing
                    .get("buyYesPriceUsd")
                    .map(|v| (Self::parse_micro_usd(Some(v)) / 100) as u16);
                let no_bid = pricing
                    .get("sellNoPriceUsd")
                    .or_else(|| pricing.get("buyNoPriceUsd"))
                    .map(|v| (Self::parse_micro_usd(Some(v)) / 100) as u16);
                let no_ask = pricing
                    .get("buyNoPriceUsd")
                    .map(|v| (Self::parse_micro_usd(Some(v)) / 100) as u16);
                // Jupiter market `pricing.volume` is WHOLE USD, whereas event `volumeUsd` is 1e6 micro-USD.
                let market_vol_micro =
                    Self::parse_micro_usd(pricing.get("volume")).saturating_mul(1_000_000);

                markets.push(NormalizedMarket {
                    venue: "jupiter_prediction".into(),
                    market_id,
                    title: m_title,
                    status: m
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("open")
                        .to_string(),
                    yes_mint: m
                        .get("yesMint")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    no_mint: m
                        .get("noMint")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    yes_bid_bps: yes_bid,
                    yes_ask_bps: yes_ask,
                    no_bid_bps: no_bid,
                    no_ask_bps: no_ask,
                    volume_micro_usd: market_vol_micro,
                    close_time_unix: m.get("closeTime").and_then(|v| v.as_i64()),
                    rules_primary: m
                        .get("rulesPrimary")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(String::from),
                    rules_secondary: m
                        .get("rulesSecondary")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(String::from),
                    resolve_at_unix: m.get("resolveAt").and_then(|v| v.as_i64()),
                    image_url: m
                        .get("imageUrl")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(String::from),
                });
            }
        }

        let close_time_unix = meta
            .get("closeTime")
            .and_then(|v| v.as_i64())
            .or_else(|| markets.iter().filter_map(|m| m.close_time_unix).min());

        // `beginAt` is null for most Jupiter events; accept unix seconds or an ISO string.
        let open_time_unix = ev.get("beginAt").and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str()?.parse::<i64>().ok())
                .or_else(|| {
                    chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|d| d.timestamp())
                })
        });

        NormalizedEvent {
            venue: "jupiter_prediction".into(),
            starts_at_unix: open_time_unix,
            open_time_unix,
            event_id,
            title,
            subtitle,
            category,
            is_live,
            volume_micro_usd,
            volume_24h_micro_usd,
            close_time_unix,
            close_condition,
            rules_pdf,
            image_url,
            markets,
        }
    }

    /// Parses raw `GET https://api.jup.ag/prediction/v1/events` JSON payload, preserving exact
    /// 1e6 micro-USD precision on `volumeUsd` / `volume24hr`.
    pub fn parse_events_json(body: &Value) -> Vec<NormalizedEvent> {
        let Some(items) = body.get("data").and_then(|d| d.as_array()) else {
            return Vec::new();
        };
        items.iter().map(Self::parse_single_event).collect()
    }

    pub async fn get_event_by_id(&self, event_id: &str) -> Result<NormalizedEvent, PredictionError> {
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/events/{}", self.base_url, enc(event_id.trim())))
                    .query(&[("includeMarkets", "true")]),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let ev = Self::parse_single_event(&json);
        if ev.event_id.is_empty() {
            return Err(PredictionError::ApiError {
                status: 404,
                body: format!("Event '{}' not found", event_id.trim()),
            });
        }
        Ok(ev)
    }

    pub fn parse_ob_side(arr: Option<&Value>) -> Vec<OrderbookLevel> {
        let Some(items) = arr.and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|row| {
                let pair = row.as_array()?;
                let price_cents = pair
                    .first()?
                    .as_u64()
                    .or_else(|| pair.first()?.as_f64().map(|f| f.round().max(0.0) as u64))?
                    .min(u16::MAX as u64)
                    as u16;
                let size = pair
                    .get(1)?
                    .as_u64()
                    .or_else(|| pair.get(1)?.as_f64().map(|f| f.round().max(0.0) as u64))?;
                Some(OrderbookLevel { price_cents, size })
            })
            .collect()
    }

    pub async fn get_market_trades(
        &self,
        market_id: &str,
        limit: usize,
    ) -> Result<Value, PredictionError> {
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/trades", self.base_url))
                    .query(&[
                        ("marketId", market_id.trim()),
                        ("limit", "100"),
                    ]),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let mut json = Self::read_json(resp).await?;
        // The upstream feed ignores `marketId` and returns venue-wide fills, so keep only this
        // market's trades (an honest empty list beats showing other markets' fills).
        let wanted = market_id.trim();
        if let Some(arr) = json.get_mut("data").and_then(Value::as_array_mut) {
            arr.retain(|t| t.get("marketId").and_then(Value::as_str) == Some(wanted));
            arr.truncate(limit.clamp(1, 100));
        }
        Ok(json)
    }

    /// Probability history for one market from `GET /forecast?marketId=`.
    /// Jupiter returns ~7 days of 5-minute points; we compact them to
    /// `[[unix_ts, pct], ...]` and thin to at most `max_points` evenly spaced
    /// samples (always keeping the latest point) so the chart payload stays small.
    pub async fn get_market_forecast(
        &self,
        market_id: &str,
        max_points: usize,
    ) -> Result<Value, PredictionError> {
        let cache_key = format!("forecast:{}:{}", market_id.trim(), max_points);
        if let Some(hit) = read_cache::get(&cache_key, std::time::Duration::from_secs(60)) {
            return Ok(hit);
        }
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/forecast", self.base_url))
                    .query(&[("marketId", market_id.trim())]),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let raw: Vec<(i64, f64)> = json
            .get("forecast_history")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let ts = p.get("end_period_ts")?.as_i64()?;
                        let v = p
                            .get("numerical_forecast")
                            .or_else(|| p.get("raw_numerical_forecast"))?
                            .as_f64()?;
                        v.is_finite().then_some((ts, v.clamp(0.0, 100.0)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut sorted = raw;
        sorted.sort_by_key(|(ts, _)| *ts);
        let cap = max_points.clamp(16, 2_000);
        let points: Vec<(i64, f64)> = if sorted.len() <= cap {
            sorted
        } else {
            let step = sorted.len() as f64 / cap as f64;
            let mut out: Vec<(i64, f64)> =
                (0..cap).map(|i| sorted[(i as f64 * step) as usize]).collect();
            if let (Some(last), Some(tail)) = (sorted.last(), out.last_mut()) {
                *tail = *last;
            }
            out
        };
        let out = serde_json::json!({
            "market_id": market_id.trim(),
            "points": points.iter().map(|(t, v)| serde_json::json!([t, v])).collect::<Vec<_>>(),
        });
        read_cache::put(cache_key, out.clone());
        Ok(out)
    }

    /// Full-text event search (`GET /events/search?query=&includeMarkets=true`), normalized like
    /// `list_events` so search results render with the same cards and live prices.
    pub async fn search_events(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let cache_key = format!("search:{}:{}", q.to_ascii_lowercase(), limit);
        if let Some(hit) = read_cache::get(&cache_key, std::time::Duration::from_secs(30)) {
            if let Ok(evs) = serde_json::from_value::<Vec<NormalizedEvent>>(hit) {
                return Ok(evs);
            }
        }
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/events/search", self.base_url))
                    .query(&[
                        ("query", q),
                        ("includeMarkets", "true"),
                        ("limit", &limit.clamp(1, 30).to_string()),
                    ]),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let mut events = Self::parse_events_json(&json);
        events.truncate(limit.clamp(1, 30));
        if let Ok(v) = serde_json::to_value(&events) {
            read_cache::put(cache_key, v);
        }
        Ok(events)
    }

    /// Related events in the same category (`GET /events/suggested`).
    pub async fn get_suggested_events(
        &self,
        category: &str,
        exclude_event_id: &str,
        limit: usize,
    ) -> Result<Value, PredictionError> {
        let cache_key = format!("suggested:{}:{}:{}", category.trim(), exclude_event_id.trim(), limit);
        if let Some(hit) = read_cache::get(&cache_key, std::time::Duration::from_secs(300)) {
            return Ok(hit);
        }
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/events/suggested", self.base_url))
                    .query(&[
                        ("category", category.trim()),
                        ("excludedEventId", exclude_event_id.trim()),
                        ("limit", &limit.clamp(1, 12).to_string()),
                    ]),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let items: Vec<Value> = json
            .get("data")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| {
                        let id = e.get("eventId")?.as_str()?;
                        let meta = e.get("metadata");
                        let title = meta
                            .and_then(|m| m.get("title"))
                            .and_then(Value::as_str)
                            .unwrap_or(id);
                        let image = meta
                            .and_then(|m| m.get("imageUrl"))
                            .and_then(Value::as_str);
                        let volume = e
                            .get("volumeUsd")
                            .and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or(v.as_f64()));
                        Some(serde_json::json!({
                            "event_id": id,
                            "title": title,
                            "image_url": image,
                            "category": e.get("category").and_then(Value::as_str),
                            "volume_micro_usd": volume.map(|v| v.round() as i64),
                            "venue": "jupiter_prediction",
                        }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let out = serde_json::json!({ "events": items });
        read_cache::put(cache_key, out.clone());
        Ok(out)
    }
}

#[async_trait]
impl PredictionVenue for JupiterPredictionAdapter {
    fn id(&self) -> &'static str {
        "jupiter_prediction"
    }

    /// Jupiter's list can take ~10s. Fresh for 15s; up to 10 minutes old it is served
    /// immediately while one background task refreshes it, so nobody waits on Jupiter twice.
    /// Live prices on top come from the stream, so a slightly older list is still current.
    async fn list_events(&self, limit: usize) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let limit = limit.clamp(1, 50);
        let key = format!("jup:events:{limit}");
        if let Some((age, cached)) = read_cache::get_aged(&key) {
            if age < std::time::Duration::from_secs(15) {
                return Ok(Self::parse_events_json(&cached));
            }
            if age < std::time::Duration::from_secs(600) {
                if read_cache::begin_refresh(&key) {
                    let me = self.clone();
                    let k = key.clone();
                    tokio::spawn(async move {
                        match me.fetch_events_json(limit).await {
                            Ok(j) => read_cache::put(k.clone(), j),
                            Err(e) => tracing::warn!(error = %e, "jupiter list refresh failed; serving cached"),
                        }
                        read_cache::end_refresh(&k);
                    });
                }
                return Ok(Self::parse_events_json(&cached));
            }
        }
        let json = self.fetch_events_json(limit).await?;
        read_cache::put(key, json.clone());
        Ok(Self::parse_events_json(&json))
    }

    async fn get_orderbook(
        &self,
        market_id: &str,
    ) -> Result<NormalizedOrderbook, PredictionError> {
        let url = format!("{}/orderbook/{}", self.base_url, enc(market_id.trim()));
        let resp = self
            .apply_auth(self.client.get(url))
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        Ok(NormalizedOrderbook {
            venue: self.id().into(),
            market_id: market_id.to_string(),
            yes_levels: Self::parse_ob_side(json.get("yes")),
            no_levels: Self::parse_ob_side(json.get("no")),
            raw: json,
        })
    }

    async fn build_order(
        &self,
        req: &BuildPredictionOrderReq,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        SolanaPubkey::parse(&req.owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(req.owner_pubkey.clone()))?;

        if req.is_buy && req.deposit_amount_micro < JUP_PRED_MIN_BUY_MICRO_USD {
            return Err(PredictionError::BelowMinimumOrder {
                venue: "jupiter_prediction",
                min_dollars: 5.0,
                min_micro: JUP_PRED_MIN_BUY_MICRO_USD,
                got_micro: req.deposit_amount_micro,
            });
        }

        let mut payload = json!({
            "ownerPubkey": req.owner_pubkey,
            "isYes": req.is_yes,
            "isBuy": req.is_buy,
        });

        if req.is_buy {
            payload["marketId"] = json!(req.market_id);
            payload["depositAmount"] = json!(req.deposit_amount_micro.to_string());
            payload["depositMint"] = json!(req.input_mint.as_deref().unwrap_or(USDC_MINT));
        } else {
            let pos = req
                .position_pubkey
                .as_deref()
                .ok_or(PredictionError::MissingParam("position_pubkey"))?;
            payload["positionPubkey"] = json!(pos);
            if let Some(c_micro) = req.contracts_micro {
                payload["contractsMicro"] = json!(c_micro.to_string());
            }
        }

        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/orders", self.base_url))
                    .json(&payload),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;

        let tx_b64 = json
            .get("transaction")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| PredictionError::ApiError {
                status: 400,
                body: "Jupiter Prediction returned no unsigned transaction (wallet may lack USDC or SOL gas)"
                    .into(),
            })?
            .to_string();
        let tx_meta = json.get("txMeta").unwrap_or(&Value::Null);
        let last_valid_block_height = tx_meta.get("lastValidBlockHeight").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
        });

        Ok(UnsignedOrderTx {
            venue: self.id().into(),
            transaction_base64: tx_b64,
            requires_partial_sign: false,
            blockhash: tx_meta
                .get("blockhash")
                .and_then(|v| v.as_str())
                .map(String::from),
            last_valid_block_height,
            execution_context: json
                .get("execution")
                .and_then(|e| e.get("context"))
                .cloned(),
            order_meta: json,
        })
    }

    async fn execute_signed_order(
        &self,
        req: &ExecutePredictionOrderReq,
    ) -> Result<ExecutionReceipt, PredictionError> {
        let mut body = json!({
            "signedTransaction": req.signed_transaction_base64,
        });
        if let Some(ctx) = &req.context {
            body["context"] = ctx.clone();
        }
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/execute", self.base_url))
                    .json(&body),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        Ok(ExecutionReceipt {
            venue: self.id().into(),
            signature: json
                .get("signature")
                .or_else(|| json.get("txid"))
                .and_then(|v| v.as_str())
                .map(String::from),
            raw: json,
        })
    }

    async fn get_positions(&self, owner_pubkey: &str) -> Result<Value, PredictionError> {
        SolanaPubkey::parse(owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(owner_pubkey.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/positions?ownerPubkey={owner_pubkey}", self.base_url)),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    async fn build_close_position(
        &self,
        owner_pubkey: &str,
        position_pubkey: &str,
        _amount_micro: Option<u64>,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        SolanaPubkey::parse(owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(owner_pubkey.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .delete(format!("{}/positions/{}", self.base_url, enc(position_pubkey.trim())))
                    .json(&json!({ "ownerPubkey": owner_pubkey })),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let tx_b64 = json
            .get("transaction")
            .and_then(|v| v.as_str())
            .ok_or_else(|| PredictionError::Http("Missing transaction in DELETE position".into()))?
            .to_string();
        Ok(UnsignedOrderTx {
            venue: self.id().into(),
            transaction_base64: tx_b64,
            requires_partial_sign: false,
            blockhash: None,
            last_valid_block_height: None,
            execution_context: json.get("execution").and_then(|e| e.get("context")).cloned(),
            order_meta: json,
        })
    }

    async fn build_claim_payout(
        &self,
        owner_pubkey: &str,
        position_pubkey: &str,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        SolanaPubkey::parse(owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(owner_pubkey.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/positions/{}/claim", self.base_url, enc(position_pubkey.trim())))
                    .json(&json!({ "ownerPubkey": owner_pubkey })),
            )
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let tx_b64 = json
            .get("transaction")
            .and_then(|v| v.as_str())
            .ok_or_else(|| PredictionError::Http("Missing transaction in claim payout".into()))?
            .to_string();
        Ok(UnsignedOrderTx {
            venue: self.id().into(),
            transaction_base64: tx_b64,
            requires_partial_sign: false,
            blockhash: None,
            last_valid_block_height: None,
            execution_context: None,
            order_meta: json,
        })
    }
}
