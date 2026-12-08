//! Phoenix Perpetuals market data, proxied.
//!
//! Every call to perp-api.phoenix.trade goes out from this server, never from a user's browser, so
//! Phoenix never sees a user's IP next to a Shield address. Responses are cached and shared across
//! clients: Phoenix sees one steady poller regardless of how many people are watching.

use reqwest::Client;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use futures_util::{SinkExt, StreamExt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, Mutex, RwLock, Semaphore};
use tokio_tungstenite::tungstenite;

pub const PHOENIX_API: &str = "https://perp-api.phoenix.trade";
pub const PHOENIX_WS: &str = "wss://perp-api.phoenix.trade/v1/ws";

/// Live stat fields pushed to browsers, in this order (`k` in every `stats` frame). Static
/// metadata (names, logos, leverage, fees) is loaded once over HTTP and never re-sent.
pub const LIVE_KEYS: [&str; 9] = [
    "mark_price",
    "change_24h_pct",
    "volume_24h_usd",
    "open_interest_usd",
    "funding_rate_hourly",
    "funding_rate_8h",
    "funding_rate_annual",
    "oracle_price",
    "prev_day_price",
];
/// Sparklines kept warm for the busiest markets, so Discover draws them with no extra requests.
pub const SPARK_TOP: usize = 25;

/// What the live feed fans out to every `/api/ws/phoenix` client.
#[derive(Debug)]
pub enum LiveMsg {
    /// `{symbol: [LIVE_KEYS values]}` for markets whose numbers changed.
    Stats(Map<String, Value>),
    /// A fresh order book for one market (same shape as `orderbook()`).
    Book(String, Value),
}

const MARKETS_TTL: Duration = Duration::from_secs(60);
const STATS_TTL: Duration = Duration::from_millis(1500);
const BOOK_TTL: Duration = Duration::from_millis(900);
const CANDLES_TTL: Duration = Duration::from_secs(10);
/// At most this many requests to Phoenix in flight at once (a Discover page asks for ~15 sparklines).
const MAX_INFLIGHT: usize = 4;
/// After a 429, stop calling Phoenix for this long (or its Retry-After) and serve cached data.
const RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(3);
/// Minimum spacing between Phoenix calls (~5 per second).
const MIN_GAP: Duration = Duration::from_millis(200);

/// Candle cache life grows with the bar size: a 1m chart refreshes every 10 s, hourly and daily
/// bars (sparklines) every few minutes.
fn candles_ttl(bar_secs: i64) -> Duration {
    Duration::from_secs((bar_secs / 30).clamp(10, 300) as u64)
}

#[derive(Debug, thiserror::Error)]
pub enum PhoenixError {
    #[error("unknown Phoenix market '{0}'")]
    UnknownSymbol(String),
    #[error("unsupported interval '{0}'")]
    BadInterval(String),
    #[error("Phoenix API unreachable: {0}")]
    Http(String),
    #[error("Phoenix API returned {status}: {body}")]
    Api { status: u16, body: String },
}

type Cached = Mutex<Option<(Instant, Value)>>;

pub struct PhoenixHub {
    http: Client,
    /// Slim per-market metadata (name, logo, leverage, fees), keyed by symbol in list order.
    markets: Cached,
    stats: Cached,
    books: Mutex<HashMap<String, (Instant, Value)>>,
    candles: Mutex<HashMap<String, (Instant, Value)>>,
    gate: Semaphore,
    /// One lock per cache key so simultaneous misses share a single Phoenix call.
    key_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    cooldown_until: Mutex<Option<Instant>>,
    last_sent: Mutex<Option<Instant>>,
    /// 24h hourly closes per symbol, filled in the background.
    sparks: RwLock<HashMap<String, Vec<f64>>>,
    /// Phoenix WebSocket fan-out.
    pub live_tx: broadcast::Sender<Arc<LiveMsg>>,
    /// Last compact stats sent per symbol (to push only what changed).
    live_last: Mutex<HashMap<String, Vec<Value>>>,
    live_up: AtomicBool,
    last_ws_stats: Mutex<Option<Instant>>,
    /// Browsers watching each market's book; the upstream l2Book subscription follows the count.
    book_refs: Mutex<HashMap<String, usize>>,
    book_cmd: mpsc::UnboundedSender<(String, bool)>,
    book_cmd_rx: Mutex<Option<mpsc::UnboundedReceiver<(String, bool)>>>,
    ws_book_at: Mutex<HashMap<String, Instant>>,
}

impl PhoenixHub {
    pub fn new(http: Client) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        Self {
            http,
            markets: Mutex::new(None),
            stats: Mutex::new(None),
            books: Mutex::new(HashMap::new()),
            candles: Mutex::new(HashMap::new()),
            gate: Semaphore::new(MAX_INFLIGHT),
            key_locks: Mutex::new(HashMap::new()),
            cooldown_until: Mutex::new(None),
            last_sent: Mutex::new(None),
            sparks: RwLock::new(HashMap::new()),
            live_tx: broadcast::channel(512).0,
            live_last: Mutex::new(HashMap::new()),
            live_up: AtomicBool::new(false),
            last_ws_stats: Mutex::new(None),
            book_refs: Mutex::new(HashMap::new()),
            book_cmd: cmd_tx,
            book_cmd_rx: Mutex::new(Some(cmd_rx)),
            ws_book_at: Mutex::new(HashMap::new()),
        }
    }

    async fn get_json(&self, path_and_query: &str) -> Result<Value, PhoenixError> {
        let url = format!("{PHOENIX_API}{path_and_query}");
        let mut attempt = 0;
        loop {
            // Wait out a rate-limit cooldown (short) instead of failing a user who has no cache yet.
            let until = *self.cooldown_until.lock().await;
            if let Some(until) = until {
                let now = Instant::now();
                if until > now {
                    if until - now > Duration::from_secs(8) {
                        return Err(PhoenixError::Api { status: 429, body: "rate limited".into() });
                    }
                    tokio::time::sleep(until - now).await;
                }
            }
            let _permit = self.gate.acquire().await.map_err(|_| PhoenixError::Http("closed".into()))?;
            // Pace: Phoenix allows only a small burst, so space calls out.
            {
                let mut last = self.last_sent.lock().await;
                if let Some(at) = *last {
                    let gap = at.elapsed();
                    if gap < MIN_GAP {
                        tokio::time::sleep(MIN_GAP - gap).await;
                    }
                }
                *last = Some(Instant::now());
            }
            let res = self
                .http
                .get(&url)
                .timeout(Duration::from_secs(10))
                .send()
                .await
                .map_err(|e| PhoenixError::Http(e.without_url().to_string()))?;
            let status = res.status();
            if status.as_u16() == 429 {
                let wait = res
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .map(|s| Duration::from_secs(s.clamp(1, 60)))
                    .unwrap_or(RATE_LIMIT_COOLDOWN);
                *self.cooldown_until.lock().await = Some(Instant::now() + wait);
                tracing::warn!(wait_secs = wait.as_secs(), "phoenix rate limited");
                attempt += 1;
                if attempt < 3 {
                    continue;
                }
            }
            let text = res.text().await.map_err(|e| PhoenixError::Http(e.without_url().to_string()))?;
            if !status.is_success() {
                return Err(PhoenixError::Api { status: status.as_u16(), body: text.chars().take(300).collect() });
            }
            return serde_json::from_str(&text).map_err(|e| PhoenixError::Http(format!("bad JSON: {e}")));
        }
    }

    /// Slim market list: everything a card, ticket or Discover grid needs, nothing it doesn't
    /// (the raw response is ~260 KB of spline and risk internals).
    pub async fn market_meta(&self) -> Result<Value, PhoenixError> {
        let mut guard = self.markets.lock().await;
        if let Some((at, ref v)) = *guard {
            if at.elapsed() < MARKETS_TTL {
                return Ok(v.clone());
            }
        }
        let raw = match self.get_json("/v1/view/exchange/markets").await {
            Ok(v) => v,
            // Serve stale metadata rather than an empty page if Phoenix blips.
            Err(e) => return guard.as_ref().map(|(_, v)| v.clone()).ok_or(e),
        };
        let list: Vec<Value> = raw.as_array().cloned().unwrap_or_default().iter().map(slim_market).collect();
        let v = Value::Array(list);
        *guard = Some((Instant::now(), v.clone()));
        Ok(v)
    }

    pub async fn ensure_symbol(&self, symbol: &str) -> Result<String, PhoenixError> {
        let meta = self.market_meta().await?;
        meta.as_array()
            .and_then(|a| a.iter().find(|m| m["symbol"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(symbol))))
            .and_then(|m| m["symbol"].as_str().map(str::to_string))
            .ok_or_else(|| PhoenixError::UnknownSymbol(symbol.chars().take(24).collect()))
    }

    async fn stats_by_symbol(&self) -> Result<Map<String, Value>, PhoenixError> {
        let mut guard = self.stats.lock().await;
        if let Some((at, ref v)) = *guard {
            if at.elapsed() < STATS_TTL {
                return Ok(v.as_object().cloned().unwrap_or_default());
            }
        }
        let raw = match self.get_json("/v1/markets/stats/latest").await {
            Ok(v) => v,
            Err(e) => {
                return guard.as_ref().and_then(|(_, v)| v.as_object().cloned()).ok_or(e);
            }
        };
        let mut by = Map::new();
        for s in raw["markets"].as_array().cloned().unwrap_or_default() {
            if let Some(sym) = s["symbol"].as_str() {
                by.insert(sym.to_string(), s.clone());
            }
        }
        *guard = Some((Instant::now(), Value::Object(by.clone())));
        Ok(by)
    }

    /// Markets with live stats merged in: price, 24h change, volume, open interest, funding.
    pub async fn markets_with_stats(&self) -> Result<Value, PhoenixError> {
        let (meta, stats) = tokio::join!(self.market_meta(), self.stats_by_symbol());
        let meta = meta?;
        let stats = stats.unwrap_or_default();
        let sparks = self.sparks.read().await;
        let list: Vec<Value> = meta
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|mut m| {
                let sym = m["symbol"].as_str().unwrap_or_default().to_string();
                if let (Some(obj), Some(s)) = (m.as_object_mut(), stats.get(&sym)) {
                    merge_stats(obj, s);
                }
                // Warm sparklines ride along, so Discover needs no per-card candle requests.
                if let (Some(obj), Some(sp)) = (m.as_object_mut(), sparks.get(&sym)) {
                    obj.insert("spark".into(), json!(sp));
                }
                m
            })
            .collect();
        Ok(json!({ "venue": "phoenix", "markets": list, "fetched_at_ms": chrono::Utc::now().timestamp_millis() }))
    }

    pub async fn orderbook(&self, symbol: &str) -> Result<Value, PhoenixError> {
        let sym = self.ensure_symbol(symbol).await?;
        {
            let books = self.books.lock().await;
            if let Some((at, v)) = books.get(&sym) {
                if at.elapsed() < BOOK_TTL {
                    return Ok(v.clone());
                }
            }
        }
        let raw = match self.get_json(&format!("/v1/view/orderbook/{sym}")).await {
            Ok(v) => v,
            Err(e) => return self.books.lock().await.get(&sym).map(|(_, v)| v.clone()).ok_or(e),
        };
        let book = shape_book(&sym, &raw);
        let mut books = self.books.lock().await;
        if books.len() > 200 {
            books.clear();
        }
        books.insert(sym, (Instant::now(), book.clone()));
        Ok(book)
    }

    /// Candles in the same shape the chart already draws: `{time (s), open, high, low, close, volume}`.
    pub async fn candles(&self, symbol: &str, interval: &str, limit: u32) -> Result<Value, PhoenixError> {
        let sym = self.ensure_symbol(symbol).await?;
        let (tf, secs) = match interval {
            "1m" => ("1m", 60),
            "5m" => ("5m", 300),
            "15m" => ("15m", 900),
            "1h" => ("1h", 3600),
            "4h" => ("4h", 14_400),
            "1d" => ("1d", 86_400),
            other => return Err(PhoenixError::BadInterval(other.chars().take(8).collect())),
        };
        let limit = limit.clamp(2, 500) as i64;
        let key = format!("{sym}:{tf}:{limit}");
        if let Some(v) = self.cached_fresh(&key, candles_ttl(secs)).await {
            return Ok(v);
        }
        let lock = self.key_lock(&key).await;
        let _one = lock.lock().await;
        // Someone else may have fetched it while we waited.
        if let Some(v) = self.cached_fresh(&key, candles_ttl(secs)).await {
            return Ok(v);
        }
        let to = chrono::Utc::now().timestamp_millis();
        let from = to - (limit + 1) * secs * 1000;
        let raw = match self
            .get_json(&format!("/v1/candles_v2/{sym}?timeframe={tf}&from={from}&to={to}&limit={limit}&includePartial=true"))
            .await
        {
            Ok(v) => v,
            Err(e) => return self.cached_any(&key).await.ok_or(e),
        };
        let candles: Vec<Value> = raw["bars"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|b| {
                Some(json!({
                    "time": b["time"].as_i64()? / 1000,
                    "open": b["open"].as_f64()?,
                    "high": b["high"].as_f64()?,
                    "low": b["low"].as_f64()?,
                    "close": b["close"].as_f64()?,
                    "volume": b["volumeQuote"].as_f64().unwrap_or(0.0),
                }))
            })
            .collect();
        let v = json!({ "asset": sym, "interval": tf, "source": "phoenix", "candles": candles });
        let mut c = self.candles.lock().await;
        if c.len() > 400 {
            c.clear();
        }
        c.insert(key, (Instant::now(), v.clone()));
        Ok(v)
    }

    /// Recent fills, largest first. Phoenix fills carry no trader address, only size, price,
    /// time and the transaction signature, so this shows activity without naming anyone.
    pub async fn largest_fills(&self, symbol: &str, limit: u32) -> Result<Value, PhoenixError> {
        let sym = self.ensure_symbol(symbol).await?;
        let limit = limit.clamp(10, 200);
        let key = format!("fills:{sym}:{limit}");
        if let Some(v) = self.cached_fresh(&key, CANDLES_TTL).await {
            return Ok(v);
        }
        let lock = self.key_lock(&key).await;
        let _one = lock.lock().await;
        if let Some(v) = self.cached_fresh(&key, CANDLES_TTL).await {
            return Ok(v);
        }
        let raw = match self.get_json(&format!("/v1/trades/{sym}/fills?limit={limit}")).await {
            Ok(v) => v,
            Err(e) => return self.cached_any(&key).await.ok_or(e),
        };
        let num = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64());
        let mut fills: Vec<Value> = raw["data"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| {
                let base = num(&f["baseQty"])?;
                let price = num(&f["price"])?;
                Some(json!({
                    // Taker side: positive base = bought (long), negative = sold (short).
                    "side": if base >= 0.0 { "long" } else { "short" },
                    "size": base.abs(),
                    "price": price,
                    "notional_usd": num(&f["quoteQty"]).map(f64::abs).unwrap_or(base.abs() * price),
                    "time": f["timestamp"],
                    "signature": f["transactionSignature"],
                    "kind": f["instructionType"],
                }))
            })
            .collect();
        fills.sort_by(|a, b| {
            b["notional_usd"].as_f64().unwrap_or(0.0).total_cmp(&a["notional_usd"].as_f64().unwrap_or(0.0))
        });
        let v = json!({ "symbol": sym, "fills": fills });
        let mut c = self.candles.lock().await;
        c.insert(key, (Instant::now(), v.clone()));
        Ok(v)
    }

    async fn key_lock(&self, key: &str) -> Arc<Mutex<()>> {
        let mut m = self.key_locks.lock().await;
        if m.len() > 1000 {
            m.retain(|_, l| Arc::strong_count(l) > 1);
        }
        m.entry(key.to_string()).or_default().clone()
    }

    /// Fresh cached value for a key, if younger than `ttl`.
    async fn cached_fresh(&self, key: &str, ttl: Duration) -> Option<Value> {
        self.candles.lock().await.get(key).filter(|(at, _)| at.elapsed() < ttl).map(|(_, v)| v.clone())
    }

    /// Last good value for a key, however old: better a slightly stale chart than an error.
    async fn cached_any(&self, key: &str) -> Option<Value> {
        self.candles.lock().await.get(key).map(|(_, v)| v.clone())
    }

    /// 24h of hourly closes for one market, from the candle cache.
    async fn spark(&self, sym: &str) -> Option<Vec<f64>> {
        let v = self.candles(sym, "1h", 24).await.ok()?;
        let closes: Vec<f64> = v["candles"].as_array()?.iter().filter_map(|c| c["close"].as_f64()).collect();
        if closes.len() < 2 {
            return None;
        }
        self.sparks.write().await.insert(sym.to_string(), closes.clone());
        Some(closes)
    }

    /// Sparklines for several markets in one response: warm ones from memory, the rest fetched
    /// (paced by the shared Phoenix gate). Unknown symbols are skipped.
    pub async fn sparks_for(&self, symbols: &[String]) -> Value {
        let mut out = Map::new();
        let mut todo = Vec::new();
        {
            let warm = self.sparks.read().await;
            for s in symbols.iter().take(60) {
                let s = s.trim().to_ascii_uppercase();
                match warm.get(&s) {
                    Some(v) => {
                        out.insert(s, json!(v));
                    }
                    None if !s.is_empty() => todo.push(s),
                    None => {}
                }
            }
        }
        let fetched = futures_util::future::join_all(todo.iter().map(|s| async move {
            let sym = self.ensure_symbol(s).await.ok()?;
            Some((sym.clone(), self.spark(&sym).await?))
        }))
        .await;
        for (sym, v) in fetched.into_iter().flatten() {
            out.insert(sym, json!(v));
        }
        Value::Object(out)
    }

    /// Refresh sparklines for the busiest markets (by 24h volume).
    pub async fn warm_sparks(&self) {
        let Ok(m) = self.markets_with_stats().await else { return };
        let mut list: Vec<(String, f64)> = m["markets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|m| m["status"].as_str() == Some("active"))
            .filter_map(|m| Some((m["symbol"].as_str()?.to_string(), m["volume_24h_usd"].as_f64().unwrap_or(0.0))))
            .collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (sym, _) in list.into_iter().take(SPARK_TOP) {
            let _ = self.spark(&sym).await;
        }
    }

    // ---- Live feed: Phoenix WebSocket -> compact deltas for every browser ----

    /// Start the upstream Phoenix WebSocket (reconnecting forever) plus a REST fallback that
    /// keeps stats flowing whenever the socket is down.
    pub fn start_live(self: &Arc<Self>) {
        let hub = self.clone();
        tokio::spawn(async move {
            let Some(mut rx) = hub.book_cmd_rx.lock().await.take() else { return };
            let mut backoff = 1u64;
            loop {
                let started = Instant::now();
                if let Err(e) = hub.live_once(&mut rx).await {
                    tracing::warn!(error = %e, "phoenix ws disconnected");
                }
                hub.live_up.store(false, Ordering::Relaxed);
                if started.elapsed() > Duration::from_secs(60) {
                    backoff = 1;
                }
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(30);
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            loop {
                tick.tick().await;
                let stale = self_stale(&hub).await;
                if stale {
                    if let Ok(by) = hub.stats_by_symbol().await {
                        hub.ingest_stats(by.into_iter().collect()).await;
                    }
                }
            }
        });
    }

    async fn live_once(&self, rx: &mut mpsc::UnboundedReceiver<(String, bool)>) -> Result<(), String> {
        let (mut ws, _) = tokio_tungstenite::connect_async(PHOENIX_WS).await.map_err(|e| e.to_string())?;
        let sub = |channel: &str, coin: Option<&str>, on: bool| {
            let mut s = json!({ "channel": channel });
            if let Some(c) = coin {
                s["coin"] = json!(c);
            }
            tungstenite::Message::Text(
                json!({ "type": if on { "subscribe" } else { "unsubscribe" }, "subscription": s }).to_string(),
            )
        };
        ws.send(sub("marketStatsV2", None, true)).await.map_err(|e| e.to_string())?;
        let watched: Vec<String> =
            self.book_refs.lock().await.iter().filter(|(_, n)| **n > 0).map(|(k, _)| k.clone()).collect();
        for c in &watched {
            ws.send(sub("l2Book", Some(c), true)).await.map_err(|e| e.to_string())?;
        }
        self.live_up.store(true, Ordering::Relaxed);
        tracing::info!(books = watched.len(), "phoenix ws connected");
        let mut ping = tokio::time::interval(Duration::from_secs(20));
        ping.tick().await;
        loop {
            tokio::select! {
                msg = ws.next() => match msg {
                    Some(Ok(tungstenite::Message::Text(t))) => self.on_live(&t).await,
                    Some(Ok(tungstenite::Message::Ping(p))) => { ws.send(tungstenite::Message::Pong(p)).await.map_err(|e| e.to_string())?; }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Err("closed by Phoenix".into()),
                    Some(Err(e)) => return Err(e.to_string()),
                    _ => {}
                },
                cmd = rx.recv() => {
                    if let Some((coin, on)) = cmd {
                        ws.send(sub("l2Book", Some(&coin), on)).await.map_err(|e| e.to_string())?;
                    }
                }
                _ = ping.tick() => { ws.send(tungstenite::Message::Ping(Vec::new())).await.map_err(|e| e.to_string())?; }
            }
        }
    }

    async fn on_live(&self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        match v["channel"].as_str() {
            Some("marketStatsV2") => {
                let rows: Vec<(String, Value)> = v["stats"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|s| Some((s["symbol"].as_str()?.to_string(), ws_stats_to_rest(s)))).collect())
                    .unwrap_or_default();
                if rows.is_empty() {
                    return;
                }
                *self.last_ws_stats.lock().await = Some(Instant::now());
                // Keep the REST-shaped cache current too, so /api/phoenix/markets never polls Phoenix
                // while the socket is healthy.
                {
                    let mut g = self.stats.lock().await;
                    let mut map = g.as_ref().and_then(|(_, v)| v.as_object().cloned()).unwrap_or_default();
                    for (sym, s) in &rows {
                        map.insert(sym.clone(), s.clone());
                    }
                    *g = Some((Instant::now(), Value::Object(map)));
                }
                self.ingest_stats(rows).await;
            }
            Some("l2Book") => {
                let Some(coin) = v["coin"].as_str().map(str::to_string) else { return };
                let book = shape_book(&coin, &v);
                self.ws_book_at.lock().await.insert(coin.clone(), Instant::now());
                self.books.lock().await.insert(coin.clone(), (Instant::now(), book.clone()));
                let _ = self.live_tx.send(Arc::new(LiveMsg::Book(coin, book)));
            }
            _ => {}
        }
    }

    /// Turn REST-shaped stats into compact rows and broadcast the ones that changed.
    async fn ingest_stats(&self, rows: Vec<(String, Value)>) {
        let mut last = self.live_last.lock().await;
        let mut changed = Map::new();
        for (sym, s) in rows {
            let row = compact_stats(&s);
            if last.get(&sym) != Some(&row) {
                last.insert(sym.clone(), row.clone());
                changed.insert(sym, Value::Array(row));
            }
        }
        if !changed.is_empty() {
            let _ = self.live_tx.send(Arc::new(LiveMsg::Stats(changed)));
        }
    }

    /// Every market's latest compact stats (sent once when a browser connects).
    pub async fn live_snapshot(&self) -> Map<String, Value> {
        let have = self.live_last.lock().await.clone();
        if !have.is_empty() {
            return have.into_iter().map(|(k, v)| (k, Value::Array(v))).collect();
        }
        self.stats_by_symbol().await.unwrap_or_default().into_iter().map(|(k, s)| (k, Value::Array(compact_stats(&s)))).collect()
    }

    /// A browser started (`on`) or stopped watching a market's book.
    pub async fn watch_book(&self, sym: &str, on: bool) {
        let mut refs = self.book_refs.lock().await;
        let n = refs.entry(sym.to_string()).or_insert(0);
        if on {
            *n += 1;
            if *n == 1 {
                let _ = self.book_cmd.send((sym.to_string(), true));
            }
        } else if *n > 0 {
            *n -= 1;
            if *n == 0 {
                refs.remove(sym);
                let _ = self.book_cmd.send((sym.to_string(), false));
            }
        }
    }

    /// True when the WebSocket delivered this market's book recently (no REST poll needed).
    pub async fn ws_book_fresh(&self, sym: &str) -> bool {
        self.ws_book_at.lock().await.get(sym).is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }

    pub async fn funding_history(&self, symbol: &str) -> Result<Value, PhoenixError> {
        let sym = self.ensure_symbol(symbol).await?;
        self.get_json(&format!("/v1/funding/{sym}/rates")).await
    }
}

async fn self_stale(hub: &PhoenixHub) -> bool {
    !hub.live_up.load(Ordering::Relaxed)
        || hub.last_ws_stats.lock().await.map_or(true, |t| t.elapsed() > Duration::from_secs(6))
}

/// Order book in the shape the UI draws, from either REST or a WebSocket `l2Book` frame.
fn shape_book(sym: &str, raw: &Value) -> Value {
    let side = |k: &str| -> Vec<Value> { raw[k].as_array().cloned().unwrap_or_default().into_iter().take(40).collect() };
    let (bids, asks) = (side("bids"), side("asks"));
    let best = |levels: &[Value]| levels.first().and_then(|l| l[0].as_f64());
    let (bb, ba) = (best(&bids), best(&asks));
    json!({
        "symbol": sym,
        "slot": raw["slot"],
        "bids": bids,
        "asks": asks,
        "best_bid": bb,
        "best_ask": ba,
        "mid": match (bb, ba) { (Some(b), Some(a)) => Some((a + b) / 2.0), _ => None },
        "spread": match (bb, ba) { (Some(b), Some(a)) => Some(a - b), _ => None },
        "fetched_at_ms": chrono::Utc::now().timestamp_millis(),
    })
}

/// WebSocket `marketStatsV2` rows are camelCase; REST stats are snake_case. Normalise to REST.
fn ws_stats_to_rest(s: &Value) -> Value {
    json!({
        "symbol": s["symbol"],
        "mark_price": s["markPrice"],
        "prev_day_mark_price": s["prevDayMarkPrice"],
        "oracle_price": s["oraclePrice"],
        "open_interest": s["openInterest"],
        "day_volume_usd": s["dayVolumeUsd"],
        "current_funding_rate": s["currentFundingRate"],
        "eight_hour_funding_rate": s["eightHourFundingRate"],
        "annualized_funding_rate": s["annualizedFundingRate"],
        "timestamp_ms": s["timestamp"].as_i64().map(|t| t * 1000),
    })
}

/// One market's live numbers, in `LIVE_KEYS` order.
fn compact_stats(s: &Value) -> Vec<Value> {
    let mut obj = Map::new();
    merge_stats(&mut obj, s);
    LIVE_KEYS.iter().map(|k| obj.get(*k).cloned().unwrap_or(Value::Null)).collect()
}

fn slim_market(m: &Value) -> Value {
    let meta = &m["metadata"];
    let tiers = m["leverageTiers"].as_array().cloned().unwrap_or_default();
    let max_lev = tiers.iter().filter_map(|t| t["maxLeverage"].as_f64()).fold(0.0_f64, f64::max);
    // Next upcoming report (Phoenix lists dates as YYYY-MM-DD with "bmo"/"amc" timing).
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let next = meta["earningsDatesV2"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| Some((d["date"].as_str()?.to_string(), d["time"].as_str().map(str::to_string))))
        .filter(|(date, _)| *date >= today)
        .min_by(|a, b| a.0.cmp(&b.0));
    let (next_earnings, next_earnings_time) = match next {
        Some((d, t)) => (Some(d), t),
        None => (None, None),
    };
    json!({
        "symbol": m["symbol"],
        "name": meta["name"].as_str().unwrap_or_else(|| m["symbol"].as_str().unwrap_or("")),
        "asset_class": meta["assetClass"],
        "classifications": meta["classifications"],
        "logo": meta["logoUri"],
        "color": meta["displayColor"],
        "description": meta["description"],
        "next_earnings": next_earnings,
        "next_earnings_time": next_earnings_time,
        "status": m["marketStatus"],
        "max_leverage": max_lev,
        "isolated_only": m["isolatedOnly"],
        "taker_fee": m["takerFee"],
        "maker_fee": m["makerFee"],
        "tick_size": m["tickSize"],
        "base_lots_decimals": m["baseLotsDecimals"],
        "max_funding_rate_pct": m["maxFundingRatePerIntervalPercentage"],
        "funding_interval_s": m["fundingIntervalSeconds"],
    })
}

fn merge_stats(obj: &mut Map<String, Value>, s: &Value) {
    let mark = s["mark_price"].as_f64();
    let prev = s["prev_day_mark_price"].as_f64();
    let change = match (mark, prev) {
        (Some(m), Some(p)) if p > 0.0 => Some((m - p) / p * 100.0),
        _ => None,
    };
    let oi_usd = match (s["open_interest"].as_f64(), mark) {
        (Some(oi), Some(m)) => Some(oi * m),
        _ => None,
    };
    obj.insert("mark_price".into(), json!(mark));
    obj.insert("oracle_price".into(), s["oracle_price"].clone());
    obj.insert("prev_day_price".into(), json!(prev));
    obj.insert("change_24h_pct".into(), json!(change));
    obj.insert("volume_24h_usd".into(), s["day_volume_usd"].clone());
    obj.insert("open_interest_usd".into(), json!(oi_usd));
    obj.insert("funding_rate_hourly".into(), s["current_funding_rate"].clone());
    obj.insert("funding_rate_8h".into(), s["eight_hour_funding_rate"].clone());
    obj.insert("funding_rate_annual".into(), s["annualized_funding_rate"].clone());
    obj.insert("stats_at_ms".into(), s["timestamp_ms"].clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slim_market_keeps_what_the_ui_needs() {
        let raw = json!({
            "symbol": "SOL", "marketStatus": "active", "isolatedOnly": false, "takerFee": 0.00035, "makerFee": 0.00005,
            "tickSize": 100, "baseLotsDecimals": 2, "maxFundingRatePerIntervalPercentage": 0.1, "fundingIntervalSeconds": 3600,
            "leverageTiers": [{"maxLeverage": 25.0}, {"maxLeverage": 1.0}],
            "metadata": {"name": "Solana", "assetClass": "crypto", "logoUri": "https://phoenixcdn.trade/x.svg",
                         "displayColor": "#9945FF", "classifications": ["featured"], "earningsDatesV2": []},
            "splinePubkey": "huge-internal-field"
        });
        let s = slim_market(&raw);
        assert_eq!(s["symbol"], "SOL");
        assert_eq!(s["max_leverage"], 25.0);
        assert_eq!(s["asset_class"], "crypto");
        assert!(s.get("splinePubkey").is_none());
    }

    #[test]
    fn ws_stats_become_compact_rows() {
        let ws = json!({"symbol": "SOL", "markPrice": 110.0, "prevDayMarkPrice": 100.0, "openInterest": 2.0,
            "dayVolumeUsd": 5.0, "currentFundingRate": 0.0001, "timestamp": 1});
        let row = compact_stats(&ws_stats_to_rest(&ws));
        assert_eq!(row.len(), LIVE_KEYS.len());
        assert_eq!(row[0], 110.0);
        assert!((row[1].as_f64().unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(row[2], 5.0);
        assert_eq!(row[3], 220.0);
    }

    #[test]
    fn l2book_frame_is_shaped_like_rest() {
        let b = shape_book("SOL", &json!({"slot": 9, "bids": [[99.0, 1.0]], "asks": [[101.0, 2.0]]}));
        assert_eq!(b["mid"], 100.0);
        assert_eq!(b["spread"], 2.0);
    }

    #[test]
    fn merge_stats_computes_change_and_oi() {
        let mut obj = Map::new();
        merge_stats(&mut obj, &json!({"mark_price": 110.0, "prev_day_mark_price": 100.0, "open_interest": 2.0}));
        assert!((obj["change_24h_pct"].as_f64().unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(obj["open_interest_usd"], 220.0);
    }
}
