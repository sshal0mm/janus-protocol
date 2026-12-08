use super::jupiter::read_cache;
use super::{
    BuildPredictionOrderReq, ExecutePredictionOrderReq, ExecutionReceipt, NormalizedEvent,
    NormalizedMarket, NormalizedOrderbook, OrderbookLevel, PredictionError, PredictionVenue,
    UnsignedOrderTx,
};
use std::time::Duration;
use async_trait::async_trait;
use super::SendRetrying;
use janus_core::SolanaPubkey;
use reqwest::Client;
use serde_json::{json, Value};

pub const WORLD_META_BASE: &str = "https://api.world.xyz";
pub const WORLD_ORDER_BASE: &str = "https://quote-api.world.xyz";
pub const WORLD_LANDER_URL: &str = "https://lander.world.xyz";
pub const WORLD_CASH_MINT: &str = "CASHx9KJUStyftLFWGvEVf59SGeG9sh5FfcnZMVPCASH";
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

/// Percent-encode a path segment or query value (RFC 3986 unreserved characters pass through).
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

#[derive(Debug, Clone)]
pub struct WorldAdapter {
    client: Client,
    api_key: String,
    meta_base: String,
    order_base: String,
    lander_url: String,
}

impl WorldAdapter {
    pub fn new(client: Client, api_key: impl Into<String>) -> Self {
        Self {
            client,
            api_key: api_key.into(),
            meta_base: WORLD_META_BASE.into(),
            order_base: WORLD_ORDER_BASE.into(),
            lander_url: WORLD_LANDER_URL.into(),
        }
    }

    pub fn with_endpoints(
        client: Client,
        api_key: impl Into<String>,
        meta_base: impl Into<String>,
        order_base: impl Into<String>,
        lander_url: impl Into<String>,
    ) -> Self {
        Self {
            client,
            api_key: api_key.into(),
            meta_base: meta_base.into().trim_end_matches('/').to_string(),
            order_base: order_base.into().trim_end_matches('/').to_string(),
            lander_url: lander_url.into(),
        }
    }

    /// Builds exact Lander JSON-RPC payload (`skipPreflight: true` mandatory because World co-signs!).
    pub fn build_lander_rpc_payload(signed_transaction_base64: &str) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "sendTransaction",
            "params": [
                signed_transaction_base64,
                {
                    "encoding": "base64",
                    "skipPreflight": true
                }
            ]
        })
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

    /// Authenticated GET against the Metadata API, cached per URL for `ttl`.
    async fn get_meta(&self, path_and_query: &str, ttl: Duration) -> Result<Value, PredictionError> {
        let url = format!("{}{}", self.meta_base, path_and_query);
        let key = format!("world:{url}");
        // Fresh for `ttl`; for read-only listings an older copy (up to 15 min) is served at once
        // while one background refresh runs, so nobody waits on a slow upstream twice.
        let client = self.client.clone();
        let api_key = self.api_key.clone();
        let stale = if ttl >= Duration::from_secs(15) { Duration::from_secs(900) } else { ttl };
        read_cache::swr(key, ttl, stale, move || {
            let (client, api_key, url) = (client.clone(), api_key.clone(), url.clone());
            async move {
                let resp = client
                    .get(&url)
                    .header("x-api-key", &api_key)
                    .send_retrying()
                    .await
                    .map_err(|e| PredictionError::Http(e.to_string()))?;
                Self::read_json(resp).await
            }
        })
        .await
    }

    /// World quotes are probabilities in [0, 1] (docs: Units and Precision), sent as numbers
    /// or strings. Convert to basis points, which is what NormalizedMarket carries.
    fn prob_to_bps(v: Option<&Value>) -> Option<u16> {
        let v = v?;
        let p = v.as_f64().or_else(|| v.as_str()?.trim().parse::<f64>().ok())?;
        if !p.is_finite() || p <= 0.0 {
            return None;
        }
        Some((p.min(1.0) * 10_000.0).round() as u16)
    }

    /// Interpolate a `RulesSummary` (`template` with `{token}` placeholders) into plain text.
    fn render_rules(v: Option<&Value>) -> Option<String> {
        let v = v?;
        if let Some(s) = v.as_str() {
            return Some(s.to_string()).filter(|s| !s.is_empty());
        }
        let mut out = v.get("template")?.as_str()?.to_string();
        if let Some(tokens) = v.get("tokens").and_then(|t| t.as_object()) {
            for (k, tok) in tokens {
                let val = match tok.get("type").and_then(|t| t.as_str()) {
                    Some("timestamp") => tok
                        .get("value")
                        .and_then(|x| x.as_i64())
                        .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
                        .map(|d| d.format("%b %-d, %Y %H:%M UTC").to_string())
                        .unwrap_or_default(),
                    _ => tok
                        .get("value")
                        .map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string()))
                        .unwrap_or_default(),
                };
                out = out.replace(&format!("{{{k}}}"), &val);
            }
        }
        Some(out).filter(|s| !s.is_empty())
    }

    fn str_field(v: &Value, key: &str) -> Option<String> {
        v.get(key).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from)
    }

    pub fn parse_market(m: &Value) -> NormalizedMarket {
        // Outcome mints live under `accounts[<settlement mint>]`; CASH is the settlement mint.
        let acct = m
            .get("accounts")
            .and_then(|a| a.get(WORLD_CASH_MINT).or_else(|| a.as_object()?.values().next()));
        let mint = |k: &str| {
            acct.and_then(|a| Self::str_field(a, k))
                .or_else(|| Self::str_field(m, k))
        };
        let mirror = |v: Option<&Value>| Self::prob_to_bps(v).map(|bps| 10_000u16.saturating_sub(bps)).filter(|&b| b > 0);
        NormalizedMarket {
            venue: "world".into(),
            market_id: Self::str_field(m, "ticker").unwrap_or_default(),
            title: Self::str_field(m, "title").unwrap_or_default(),
            status: Self::str_field(m, "status").unwrap_or_else(|| "active".into()),
            yes_mint: mint("yesMint"),
            no_mint: mint("noMint"),
            // NO mirrors YES (docs: "NO is always 1 - YES"): fill a missing side from the other
            // book, e.g. a lone NO ask at 0.012 is a YES bid at 0.988.
            yes_bid_bps: Self::prob_to_bps(m.get("yesBid")).or(mirror(m.get("noAsk"))),
            yes_ask_bps: Self::prob_to_bps(m.get("yesAsk")).or(mirror(m.get("noBid"))),
            no_bid_bps: Self::prob_to_bps(m.get("noBid")).or(mirror(m.get("yesAsk"))),
            no_ask_bps: Self::prob_to_bps(m.get("noAsk")).or(mirror(m.get("yesBid"))),
            // CASH has 6 decimals and is USD-pegged: base units == micro-USD.
            volume_micro_usd: m.get("volume").and_then(|v| v.as_u64()).unwrap_or(0),
            close_time_unix: m.get("closeTime").and_then(|v| v.as_i64()),
            rules_primary: Self::render_rules(m.get("rulesPrimary")),
            rules_secondary: Self::render_rules(m.get("rulesSecondary")),
            resolve_at_unix: m.get("expirationTime").and_then(|v| v.as_i64()).filter(|&t| t < 4_000_000_000),
            image_url: Self::str_field(m, "imageUrl"),
        }
    }

    pub fn parse_event(ev: &Value) -> NormalizedEvent {
        let event_id = Self::str_field(ev, "ticker").unwrap_or_default();
        let category = Self::str_field(ev, "category").unwrap_or_else(|| "world".into());
        let markets: Vec<NormalizedMarket> = ev
            .get("markets")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().map(Self::parse_market).collect())
            .unwrap_or_default();
        let strike = ev.get("strikeDate").and_then(|v| v.as_i64());
        let any_active = markets.iter().any(|m| m.status == "active");
        let latest_close = markets.iter().filter_map(|m| m.close_time_unix).max();
        let now = chrono::Utc::now().timestamp();
        // For sports, strikeDate is kickoff: past kickoff with markets still trading = in play.
        let is_live = category == "sports" && any_active && strike.is_some_and(|t| t <= now);
        let open_time_unix = ev
            .get("markets")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.iter().filter_map(|m| m.get("openTime")?.as_i64()).min());
        NormalizedEvent {
            venue: "world".into(),
            starts_at_unix: strike,
            open_time_unix,
            title: Self::str_field(ev, "title").unwrap_or_else(|| event_id.clone()),
            subtitle: Self::str_field(ev, "subtitle"),
            category,
            is_live,
            volume_micro_usd: ev.get("volume").and_then(|v| v.as_u64()).unwrap_or(0),
            volume_24h_micro_usd: ev.get("volume24h").and_then(|v| v.as_u64()).unwrap_or(0),
            close_time_unix: latest_close.or(strike),
            close_condition: None,
            rules_pdf: None,
            image_url: Self::str_field(ev, "imageUrl"),
            markets,
            event_id,
        }
    }

    pub fn parse_events_json(body: &Value) -> Vec<NormalizedEvent> {
        body.as_array()
            .or_else(|| body.get("events").and_then(|v| v.as_array()))
            .map(|items| items.iter().map(Self::parse_event).collect())
            .unwrap_or_default()
    }

    /// `GET /api/v1/event/{ticker}?withNestedMarkets=true`.
    pub async fn get_event(&self, ticker: &str) -> Result<NormalizedEvent, PredictionError> {
        let json = self
            .get_meta(
                &format!("/api/v1/event/{}?withNestedMarkets=true", enc(ticker.trim())),
                Duration::from_secs(10),
            )
            .await?;
        let ev = json.get("event").unwrap_or(&json);
        Ok(Self::parse_event(ev))
    }

    /// `GET /api/v1/search?q=` (native World search, active events with nested markets).
    /// One page of a home-feed section. World has no section filters, so:
    /// trending = 24h volume (offset paging); live = in-play sports from the top 200 by volume;
    /// upcoming = soonest kickoff/settlement still ahead; new = most recently opened.
    pub async fn list_section(
        &self,
        section: &str,
        category: Option<&str>,
        start: usize,
        limit: usize,
    ) -> Result<(Vec<NormalizedEvent>, bool), PredictionError> {
        let limit = limit.clamp(1, 100);
        let cat_q = category
            .filter(|c| c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == ' ' || ch == '&'))
            .map(|c| format!("&category={}", enc(c)))
            .unwrap_or_default();
        let page = |mut v: Vec<NormalizedEvent>| {
            let more = v.len() > start + limit;
            let v: Vec<_> = v.drain(..).skip(start).take(limit).collect();
            (v, more)
        };
        match section {
            "upcoming" => {
                let json = self
                    .get_meta(
                        &format!("/api/v1/events?limit=200&withNestedMarkets=true&status=active&sortBy=strikeDate&sortOrder=asc{cat_q}"),
                        Duration::from_secs(30),
                    )
                    .await?;
                let now = chrono::Utc::now().timestamp();
                let v = Self::parse_events_json(&json)
                    .into_iter()
                    .filter(|e| e.starts_at_unix.is_some_and(|t| t > now))
                    .collect();
                Ok(page(v))
            }
            "live" | "new" => {
                let json = self
                    .get_meta(
                        &format!("/api/v1/events?limit=200&withNestedMarkets=true&status=active&sortBy=volume24h&sortOrder=desc{cat_q}"),
                        Duration::from_secs(15),
                    )
                    .await?;
                let mut v = Self::parse_events_json(&json);
                if section == "live" {
                    v.retain(|e| e.is_live);
                } else {
                    v.retain(|e| !e.is_live);
                    v.sort_by_key(|e| std::cmp::Reverse(e.open_time_unix.unwrap_or(0)));
                }
                Ok(page(v))
            }
            _ => {
                let json = self
                    .get_meta(
                        &format!(
                            "/api/v1/events?limit={limit}&cursor={start}&withNestedMarkets=true&status=active&sortBy=volume24h&sortOrder=desc{cat_q}"
                        ),
                        Duration::from_secs(15),
                    )
                    .await?;
                let v = Self::parse_events_json(&json);
                let more = v.len() >= limit;
                Ok((v, more))
            }
        }
    }

    pub async fn search_events(&self, query: &str, limit: usize) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let json = self
            .get_meta(
                &format!(
                    "/api/v1/search?q={}&limit={}&withNestedMarkets=true&status=active",
                    enc(query.trim()),
                    limit.clamp(1, 50)
                ),
                Duration::from_secs(30),
            )
            .await?;
        Ok(Self::parse_events_json(&json))
    }

    /// Quote only (no wallet, no transaction): `/order` without `userPublicKey` returns
    /// `inAmount`/`outAmount`/`minOutAmount`/`priceImpactPct`. Lets the ticket show the venue's
    /// real fill before the user commits.
    pub async fn quote(&self, input_mint: &str, output_mint: &str, amount: u64) -> Result<Value, PredictionError> {
        let resp = self
            .client
            .get(format!("{}/order", self.order_base))
            .header("x-api-key", &self.api_key)
            .query(&[
                ("inputMint", input_mint),
                ("outputMint", output_mint),
                ("amount", &amount.to_string()),
            ])
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let j = Self::read_json(resp).await?;
        let num = |k: &str| j.get(k).and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()));
        Ok(json!({
            "venue": "world",
            "in_amount": num("inAmount"),
            "out_amount": num("outAmount"),
            "min_out_amount": num("minOutAmount"),
            "price_impact_pct": num("priceImpactPct"),
            "slippage_bps": num("slippageBps"),
            "quoted_at": chrono::Utc::now().timestamp(),
        }))
    }

    /// YES probability line for the last 7 days from both books
    /// (`/market/{ticker}/percentage-history`, 15-minute buckets). Same shape as Jupiter's forecast.
    pub async fn get_market_history(&self, ticker: &str, max_points: usize) -> Result<Value, PredictionError> {
        let end = chrono::Utc::now().timestamp();
        // Bucket the window to the minute so the cache key is stable between polls.
        let end = end - end % 60;
        let start = end - 7 * 86_400;
        let json = self
            .get_meta(
                &format!(
                    "/api/v1/market/{}/percentage-history?startTs={start}&endTs={end}&resolution=900",
                    enc(ticker.trim())
                ),
                Duration::from_secs(60),
            )
            .await?;
        let mut pts: Vec<[f64; 2]> = json
            .get("points")
            .and_then(|p| p.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let ts = p.get("ts")?.as_f64()?;
                        let pct = p.get("percentage")?.as_f64()?;
                        Some([ts, (pct * 1000.0).round() / 10.0])
                    })
                    .collect()
            })
            .unwrap_or_default();
        let cap = max_points.max(2);
        if pts.len() > cap {
            let step = pts.len() as f64 / cap as f64;
            let last = *pts.last().unwrap();
            pts = (0..cap - 1).map(|i| pts[(i as f64 * step) as usize]).collect();
            pts.push(last);
        }
        Ok(json!({ "market_id": ticker, "points": pts }))
    }

    /// Recent fills (`/trades/by-market/{ticker}`), mapped to the trade shape the UI renders:
    /// `{ action, side, priceUsd (micro-USD per contract), amountUsd (micro-USD) }`.
    pub async fn get_market_trades(&self, ticker: &str, limit: usize) -> Result<Value, PredictionError> {
        let json = self
            .get_meta(
                &format!(
                    "/api/v1/trades/by-market/{}?limit={}&sortOrder=desc",
                    enc(ticker.trim()),
                    limit.clamp(1, 100)
                ),
                Duration::from_secs(10),
            )
            .await?;
        let amt = |t: &Value, k: &str| -> f64 {
            t.get(k)
                .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_f64()))
                .unwrap_or(0.0)
        };
        let data: Vec<Value> = json
            .get("trades")
            .and_then(|t| t.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|t| t.get("kind").and_then(|k| k.as_str()) == Some("swap"))
                    .filter_map(|t| {
                        let side_raw = t.get("side")?.as_str()?;
                        let (action, side) = side_raw.split_once('_')?;
                        let buying = action == "buy";
                        // Buy: CASH in, contracts out. Sell: contracts in, CASH out. Both 6 decimals.
                        let (cash, contracts) = if buying {
                            (amt(t, "inputAmount"), amt(t, "outputAmount"))
                        } else {
                            (amt(t, "outputAmount"), amt(t, "inputAmount"))
                        };
                        if contracts <= 0.0 {
                            return None;
                        }
                        Some(json!({
                            "action": action,
                            "side": side,
                            "priceUsd": (cash / contracts * 1_000_000.0).round(),
                            "amountUsd": cash.round(),
                            "timestamp": t.get("blockTimestamp"),
                            "signature": t.get("signature"),
                        }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({ "data": data }))
    }

    /// Other active events in the same category, by 24h volume. Same shape as Jupiter's suggested.
    pub async fn get_related_events(&self, category: &str, exclude: &str, limit: usize) -> Result<Value, PredictionError> {
        let mut q = String::from("/api/v1/events?limit=12&status=active&sortBy=volume24h&sortOrder=desc");
        if !category.trim().is_empty() {
            q.push_str(&format!("&category={}", enc(category.trim())));
        }
        let json = self.get_meta(&q, Duration::from_secs(300)).await?;
        let events: Vec<Value> = Self::parse_events_json(&json)
            .into_iter()
            .filter(|e| e.event_id != exclude)
            .take(limit)
            .map(|e| {
                json!({
                    "event_id": e.event_id, "title": e.title, "image_url": e.image_url,
                    "category": e.category, "volume_micro_usd": e.volume_micro_usd, "venue": "world",
                })
            })
            .collect();
        Ok(json!({ "events": events }))
    }

    pub fn parse_lander_response(json: Value) -> Result<ExecutionReceipt, PredictionError> {
        if let Some(err_obj) = json.get("error").filter(|v| !v.is_null()) {
            return Err(PredictionError::ApiError {
                status: 502,
                body: err_obj.to_string(),
            });
        }
        Ok(ExecutionReceipt {
            venue: "world".into(),
            signature: json.get("result").and_then(|v| v.as_str()).map(String::from),
            raw: json,
        })
    }
}

#[async_trait]
impl PredictionVenue for WorldAdapter {
    fn id(&self) -> &'static str {
        "world"
    }

    async fn list_events(&self, limit: usize) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let json = self
            .get_meta(
                &format!(
                    "/api/v1/events?limit={}&withNestedMarkets=true&status=active&sortBy=volume24h&sortOrder=desc",
                    limit.clamp(1, 200)
                ),
                Duration::from_secs(15),
            )
            .await?;
        Ok(Self::parse_events_json(&json))
    }

    /// World serves top of book only: `{ yes: {bid, ask, bidQty, askQty}, no: {...} }`, prices in
    /// [0, 1], quantities in contracts. Each side's best bid becomes that side's single level;
    /// the UI mirrors the other side's bids into asks, as it does for Jupiter.
    async fn get_orderbook(&self, market_id: &str) -> Result<NormalizedOrderbook, PredictionError> {
        let json = self
            .get_meta(
                &format!("/api/v1/market/{}/orderbook", enc(market_id.trim())),
                Duration::from_secs(3),
            )
            .await?;
        // A side's best bid, or failing that the mirror of the other side's best ask.
        let level = |side: Option<&Value>, other: Option<&Value>| -> Vec<OrderbookLevel> {
            let f = |o: Option<&Value>, k: &str| o.filter(|v| !v.is_null()).and_then(|v| v.get(k)?.as_f64());
            let (bid, qty) = match f(side, "bid") {
                Some(b) => (b, f(side, "bidQty")),
                None => match f(other, "ask") {
                    Some(a) => (1.0 - a, f(other, "askQty")),
                    None => return Vec::new(),
                },
            };
            let cents = (bid * 100.0).round();
            if !(1.0..=99.0).contains(&cents) {
                return Vec::new();
            }
            vec![OrderbookLevel { price_cents: cents as u16, size: qty.unwrap_or(0.0).round().max(0.0) as u64 }]
        };
        Ok(NormalizedOrderbook {
            venue: self.id().into(),
            market_id: market_id.to_string(),
            yes_levels: level(json.get("yes"), json.get("no")),
            no_levels: level(json.get("no"), json.get("yes")),
            raw: json,
        })
    }

    async fn build_order(
        &self,
        req: &BuildPredictionOrderReq,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        SolanaPubkey::parse(&req.owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(req.owner_pubkey.clone()))?;
        // Docs (Buy or Sell Outcome Tokens): a buy swaps USDC/CASH -> outcome mint; a sell flips
        // the mints (outcome mint -> USDC) and `amount` is in outcome-token units (6 decimals).
        let (input_mint, output_mint, amount) = if req.is_buy {
            let out = req
                .output_mint
                .as_deref()
                .ok_or(PredictionError::MissingParam("output_mint"))?;
            (req.input_mint.as_deref().unwrap_or(USDC_MINT), out, req.deposit_amount_micro)
        } else {
            let outcome = req
                .input_mint
                .as_deref()
                .or(req.position_pubkey.as_deref())
                .ok_or(PredictionError::MissingParam("input_mint"))?;
            let contracts = req.contracts_micro.unwrap_or(req.deposit_amount_micro);
            if contracts == 0 {
                return Err(PredictionError::MissingParam("contracts_micro"));
            }
            (outcome, req.output_mint.as_deref().unwrap_or(USDC_MINT), contracts)
        };
        let slippage = req
            .slippage_bps
            .map(|s| s.to_string())
            .unwrap_or_else(|| "auto".to_string());

        let resp = self
            .client
            .get(format!("{}/order", self.order_base))
            .header("x-api-key", &self.api_key)
            .query(&[
                ("userPublicKey", req.owner_pubkey.as_str()),
                ("inputMint", input_mint),
                ("outputMint", output_mint),
                ("amount", &amount.to_string()),
                ("slippageBps", &slippage),
                ("dynamicComputeUnitLimit", "true"),
            ])
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let tx_b64 = json
            .get("transaction")
            .and_then(|v| v.as_str())
            .ok_or_else(|| PredictionError::Http("Missing transaction from World /order".into()))?
            .to_string();

        // CRITICAL: World transactions MUST be partiallySigned and submitted ONLY via Lander!
        Ok(UnsignedOrderTx {
            venue: self.id().into(),
            transaction_base64: tx_b64,
            requires_partial_sign: true,
            blockhash: None,
            last_valid_block_height: json.get("lastValidBlockHeight").and_then(|v| v.as_u64()),
            execution_context: None,
            order_meta: json,
        })
    }

    async fn execute_signed_order(
        &self,
        req: &ExecutePredictionOrderReq,
    ) -> Result<ExecutionReceipt, PredictionError> {
        let payload = Self::build_lander_rpc_payload(&req.signed_transaction_base64);
        let resp = self
            .client
            .post(&self.lander_url)
            .header("x-api-key", &self.api_key)
            .json(&payload)
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        Self::parse_lander_response(json)
    }

    /// `/api/v1/positions?wallet=`, normalized to the position rows the UI already renders for
    /// Jupiter: `marketId`, `isYes`, `contractsMicro`, `pubkey` (the outcome mint, which is what a
    /// World sell spends), `valueUsd` in micro-USD.
    async fn get_positions(&self, owner_pubkey: &str) -> Result<Value, PredictionError> {
        SolanaPubkey::parse(owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(owner_pubkey.into()))?;
        let resp = self
            .client
            .get(format!("{}/api/v1/positions", self.meta_base))
            .query(&[("wallet", owner_pubkey)])
            .header("x-api-key", &self.api_key)
            .send_retrying()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let num = |v: Option<&Value>| -> f64 {
            v.and_then(|x| x.as_str().and_then(|s| s.parse().ok()).or_else(|| x.as_f64())).unwrap_or(0.0)
        };
        let data: Vec<Value> = json
            .get("positions")
            .and_then(|p| p.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|p| num(p.get("size")) > 0.0)
                    .map(|p| {
                        let size = num(p.get("size"));
                        let mint = p.get("outcomeMint").cloned().unwrap_or(Value::Null);
                        json!({
                            "venue": "world",
                            "pubkey": mint,
                            "mint": mint,
                            "marketId": p.get("marketTicker"),
                            "eventId": p.get("eventTicker"),
                            "isYes": p.get("outcome").and_then(|o| o.as_str()) == Some("yes"),
                            "contractsMicro": format!("{}", size.round() as u64),
                            "contracts": (size / 10_000.0).round() / 100.0,
                            "valueUsd": num(p.get("marketValueUsd")).round(),
                            "avgPrice": p.get("avgEntryPrice"),
                            "unrealizedPnlUsd": p.get("unrealizedPnlUsd"),
                            "status": p.get("status"),
                            // Winning World tokens auto-redeem to CASH; nothing to claim manually.
                            "claimable": false,
                            "marketMetadata": { "title": p.get("marketTitle") },
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({ "data": data }))
    }

    async fn build_close_position(
        &self,
        owner_pubkey: &str,
        position_pubkey: &str,
        amount_micro: Option<u64>,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        let close_amount = amount_micro
            .filter(|&a| a > 0)
            .ok_or(PredictionError::MissingParam("amount_micro"))?;
        let req = BuildPredictionOrderReq {
            owner_pubkey: owner_pubkey.into(),
            market_id: position_pubkey.into(),
            position_pubkey: Some(position_pubkey.into()),
            input_mint: Some(position_pubkey.into()),
            output_mint: Some(USDC_MINT.into()),
            is_yes: true,
            is_buy: false,
            deposit_amount_micro: close_amount,
            contracts_micro: None,
            slippage_bps: None,
        };
        self.build_order(&req).await
    }

    async fn build_claim_payout(
        &self,
        _owner_pubkey: &str,
        _position_pubkey: &str,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        Err(PredictionError::ApiError {
            status: 400,
            body: "World winning outcome tokens auto-redeem 1:1 into CASH via on-chain crank."
                .into(),
        })
    }
}
