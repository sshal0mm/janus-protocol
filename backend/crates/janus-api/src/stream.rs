//! Real-time hub. One upstream connection per venue feed, fanned out to every browser over a
//! single Janus WebSocket (`/api/stream`):
//!
//! * World: `wss://api.world.xyz/api/v1/ws`, channel `world_prices`, all markets.
//! * Jupiter Prediction mirrors Polymarket (Jupiter market `POLY-<id>` is Polymarket market
//!   `<id>`, same top of book), so its live prices come from Polymarket's public CLOB market
//!   channel, subscribed only for markets someone is looking at.
//! * Market chat: comments posted through the API are pushed to everyone in the same room.
//!
//! Streams are for display. Orders are always re-quoted by the venue before signing.

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Mutex, Notify, RwLock};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

pub const JUP_PREFIX: &str = "jupiter_prediction:";
pub const WORLD_PREFIX: &str = "world:";
const WORLD_WS: &str = "wss://api.world.xyz/api/v1/ws";
const POLY_WS: &str = "wss://ws-subscriptions-clob.polymarket.com/ws/market";
const GAMMA: &str = "https://gamma-api.polymarket.com/markets";
/// Polymarket markets streamed at once (2 tokens each). Oldest interest is dropped first.
const POLY_MAX_MARKETS: usize = 400;
/// Per-browser price subscriptions.
const CLIENT_MAX_SUBS: usize = 800;
/// Browser flush cadence: updates inside this window are coalesced to the latest value.
const FLUSH_MS: u64 = 40;

/// Top of book for one market, in basis points of probability (0..=10000). `None` means the
/// venue currently has no order at that level.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Tick {
    pub id: String,
    pub yb: Option<u32>,
    pub ya: Option<u32>,
    pub nb: Option<u32>,
    pub na: Option<u32>,
    /// Server receive time, unix ms.
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMsg {
    pub room: String,
    pub id: i64,
    pub handle: String,
    pub body: String,
    pub ts: i64,
}

pub struct StreamHub {
    pub ticks: broadcast::Sender<Arc<Tick>>,
    pub chat: broadcast::Sender<Arc<ChatMsg>>,
    latest: RwLock<HashMap<String, Tick>>,
    poly_want: Mutex<VecDeque<String>>,
    poly_tokens: RwLock<HashMap<String, Option<[String; 2]>>>,
    poly_notify: Notify,
    status: RwLock<HashMap<&'static str, (bool, i64)>>,
    pub chat_rate: Mutex<HashMap<String, i64>>,
    history_cache: Mutex<HashMap<String, (Instant, Value)>>,
    /// Polymarket teams (logo, colour, short name) per Polymarket event id.
    team_cache: Mutex<HashMap<String, (Instant, Vec<Value>)>>,
    /// Event/team logos passed through for the browser to inspect (see `fetch_logo`).
    logo_cache: Mutex<HashMap<String, (Vec<u8>, String)>>,
    /// Per venue+stage: (ok, failed, total ms, max ms) since start.
    order_stats: Mutex<HashMap<String, (u64, u64, u128, u128)>>,
    http: reqwest::Client,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Probability (number or string in [0,1]) to basis points.
fn bps(v: Option<&Value>) -> Option<u32> {
    let f = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !f.is_finite() || !(0.0..=1.0).contains(&f) {
        return None;
    }
    Some((f * 10_000.0).round() as u32)
}

impl StreamHub {
    pub fn new(http: reqwest::Client) -> Arc<Self> {
        Arc::new(Self {
            ticks: broadcast::channel(8192).0,
            chat: broadcast::channel(256).0,
            latest: RwLock::new(HashMap::new()),
            poly_want: Mutex::new(VecDeque::new()),
            poly_tokens: RwLock::new(HashMap::new()),
            poly_notify: Notify::new(),
            status: RwLock::new(HashMap::new()),
            chat_rate: Mutex::new(HashMap::new()),
            history_cache: Mutex::new(HashMap::new()),
            team_cache: Mutex::new(HashMap::new()),
            logo_cache: Mutex::new(HashMap::new()),
            order_stats: Mutex::new(HashMap::new()),
            http,
        })
    }

    /// Start upstream feeds. World needs the API key; Polymarket's market channel is public.
    pub fn start(self: &Arc<Self>, world_key: Option<String>) {
        if let Some(key) = world_key.filter(|k| !k.trim().is_empty()) {
            let hub = self.clone();
            tokio::spawn(async move { hub.run_upstream("world", move |h| Box::pin(h.world_once(key.clone()))).await });
        } else {
            tracing::info!("stream: WORLD_API_KEY not set, World live prices disabled");
        }
        let hub = self.clone();
        tokio::spawn(async move { hub.run_upstream("polymarket", |h| Box::pin(h.poly_once())).await });
    }

    pub async fn health(&self) -> Value {
        let st = self.status.read().await;
        let mut out = serde_json::Map::new();
        for (k, (up, since)) in st.iter() {
            out.insert((*k).to_string(), json!({ "connected": up, "since_ms": since }));
        }
        out.insert("markets_tracked".into(), json!(self.latest.read().await.len()));
        let stats: serde_json::Map<String, Value> = self
            .order_stats
            .lock()
            .await
            .iter()
            .map(|(k, (ok, fail, total, max))| {
                let n = (ok + fail).max(1) as u128;
                (k.clone(), json!({ "ok": ok, "failed": fail, "avg_ms": total / n, "max_ms": max }))
            })
            .collect();
        out.insert("orders".into(), Value::Object(stats));
        out.insert("polymarket_markets_wanted".into(), json!(self.poly_want.lock().await.len()));
        Value::Object(out)
    }

    /// Team logos for Jupiter sports markets, from Polymarket (Jupiter mirrors Polymarket, and
    /// Polymarket lists each game's teams with logo, colour and short name). Fills
    /// `image_url` (when empty), `team_color` and `team_abbr` on outcomes that name a team.
    /// Never waits on Polymarket: unknown events are looked up in the background (one request
    /// each, 8 at a time, since its batch endpoint takes ~20s) and show logos on the next refresh.
    /// Cached 6h per event, misses included.
    pub async fn enrich_teams(self: &Arc<Self>, events: &mut [Value]) {
        let ids: Vec<String> = events
            .iter()
            .filter(|e| e["venue"].as_str() == Some("jupiter_prediction"))
            .filter(|e| e["category"].as_str().is_some_and(|c| c.contains("sport")))
            .filter_map(|e| e["event_id"].as_str()?.strip_prefix("POLY-").map(str::to_string))
            .collect();
        if ids.is_empty() {
            return;
        }
        let missing: Vec<String> = {
            let mut c = self.team_cache.lock().await;
            if c.len() > 5000 {
                c.clear();
            }
            let stale = |at: &Instant| at.elapsed() > Duration::from_secs(6 * 3600);
            let m: Vec<String> = ids.iter().filter(|id| c.get(*id).map_or(true, |(at, _)| stale(at))).cloned().collect();
            // Mark as looked-up now (empty) so concurrent requests don't fetch the same event.
            for id in &m {
                c.insert(id.clone(), (Instant::now(), Vec::new()));
            }
            m
        };
        if !missing.is_empty() {
            let hub = Arc::clone(self);
            tokio::spawn(async move {
                use futures_util::StreamExt;
                futures_util::stream::iter(missing)
                    .for_each_concurrent(8, |id| {
                        let hub = Arc::clone(&hub);
                        async move {
                            let url = format!("https://gamma-api.polymarket.com/events/{id}");
                            let got = tokio::time::timeout(Duration::from_secs(10), async {
                                hub.http.get(&url).send().await.ok()?.json::<Value>().await.ok()
                            })
                            .await
                            .ok()
                            .flatten();
                            // A reply without teams (a futures market) is a real answer: keep it 6h.
                            match got.map(|ev| ev["teams"].as_array().cloned().unwrap_or_default()) {
                                Some(teams) => {
                                    hub.team_cache.lock().await.insert(id, (Instant::now(), teams));
                                }
                                None => {
                                    // Lookup failed: retry after 10 minutes instead of 6 hours.
                                    let back = Instant::now().checked_sub(Duration::from_secs(6 * 3600 - 600)).unwrap_or_else(Instant::now);
                                    let mut c = hub.team_cache.lock().await;
                                    if c.get(&id).is_some_and(|(_, t)| t.is_empty()) {
                                        c.insert(id, (back, Vec::new()));
                                    }
                                }
                            }
                        }
                    })
                    .await;
            });
        }
        let c = self.team_cache.lock().await;
        let norm = |s: &str| s.trim().to_ascii_lowercase();
        for e in events.iter_mut() {
            let Some(id) = e["event_id"].as_str().and_then(|i| i.strip_prefix("POLY-")).map(str::to_string) else { continue };
            let Some((_, teams)) = c.get(&id) else { continue };
            if teams.is_empty() {
                continue;
            }
            if let Some(ms) = e["markets"].as_array_mut() {
                for m in ms {
                    let t = norm(m["title"].as_str().unwrap_or(""));
                    if t.is_empty() {
                        continue;
                    }
                    let hit = teams.iter().find(|tm| {
                        let n = norm(tm["name"].as_str().unwrap_or(""));
                        let a = norm(tm["alias"].as_str().unwrap_or(""));
                        (!n.is_empty() && (n == t || n.contains(&t) || t.contains(&n))) || (!a.is_empty() && a == t)
                    });
                    if let Some(tm) = hit {
                        if m["image_url"].as_str().map_or(true, str::is_empty) {
                            m["image_url"] = tm["logo"].clone();
                        }
                        m["team_color"] = tm["color"].clone();
                        m["team_abbr"] = tm["abbreviation"].clone();
                    }
                }
            }
        }
    }

    /// Fetches a venue logo so the page can read its pixels (the venues' image hosts send no
    /// CORS headers). The page uses it only to decide whether a dark, see-through logo needs a
    /// white tile behind it. Only the venues' own image hosts are allowed, https only, images
    /// only, at most 2 MB; cached in memory (bounded).
    pub async fn fetch_logo(&self, raw: &str) -> Option<(Vec<u8>, String)> {
        const HOSTS: [&str; 3] = ["polymarket-upload.s3.us-east-2.amazonaws.com", "m.world.xyz", "phoenixcdn.trade"];
        let url = reqwest::Url::parse(raw).ok()?;
        if url.scheme() != "https" || !HOSTS.contains(&url.host_str()?) || url.port().is_some() {
            return None;
        }
        if let Some(hit) = self.logo_cache.lock().await.get(raw) {
            return Some(hit.clone());
        }
        let res = tokio::time::timeout(Duration::from_secs(8), self.http.get(url).send()).await.ok()?.ok()?;
        if !res.status().is_success() || !res.url().host_str().is_some_and(|h| HOSTS.contains(&h)) {
            return None;
        }
        let ctype = res.headers().get("content-type")?.to_str().ok()?.to_string();
        // SVG only from Phoenix's logo CDN (its market logos are SVG). The response carries a
        // sandbox CSP, so a script inside an SVG can never run on our origin.
        let host_is_phoenix = res.url().host_str() == Some("phoenixcdn.trade");
        if !ctype.starts_with("image/") || (ctype.contains("svg") && !host_is_phoenix) {
            return None;
        }
        if res.content_length().is_some_and(|n| n > 2_000_000) {
            return None;
        }
        let bytes = tokio::time::timeout(Duration::from_secs(8), res.bytes()).await.ok()?.ok()?;
        if bytes.len() > 2_000_000 {
            return None;
        }
        let out = (bytes.to_vec(), ctype);
        let mut c = self.logo_cache.lock().await;
        if c.len() >= 400 {
            c.clear();
        }
        c.insert(raw.to_string(), out.clone());
        Some(out)
    }

    /// Execution reliability per venue, so venue choices are made on measured numbers.
    pub async fn record_order(&self, venue: &str, stage: &str, ok: bool, took: Duration) {
        let ms = took.as_millis();
        let mut m = self.order_stats.lock().await;
        let e = m.entry(format!("{venue}:{stage}")).or_insert((0, 0, 0, 0));
        if ok { e.0 += 1 } else { e.1 += 1 }
        e.2 += ms;
        e.3 = e.3.max(ms);
    }

    async fn set_status(&self, name: &'static str, up: bool) {
        self.status.write().await.insert(name, (up, now_ms()));
    }

    /// Reconnect forever with capped exponential backoff; a connection that lived a minute
    /// resets the backoff.
    async fn run_upstream<F>(self: Arc<Self>, name: &'static str, once: F)
    where
        F: Fn(Arc<Self>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send>>,
    {
        let mut backoff = 1u64;
        loop {
            let started = Instant::now();
            let res = once(self.clone()).await;
            self.set_status(name, false).await;
            match res {
                // Planned reconnect (e.g. to shed old subscriptions): go straight back.
                Ok(()) => {
                    backoff = 1;
                    continue;
                }
                Err(e) => tracing::warn!(feed = name, error = %e, "stream: upstream disconnected"),
            }
            if started.elapsed() > Duration::from_secs(60) {
                backoff = 1;
            }
            tokio::time::sleep(Duration::from_secs(backoff)).await;
            backoff = (backoff * 2).min(30);
        }
    }

    async fn publish(&self, t: Tick) {
        {
            let mut latest = self.latest.write().await;
            if let Some(prev) = latest.get(&t.id) {
                if prev.yb == t.yb && prev.ya == t.ya && prev.nb == t.nb && prev.na == t.na {
                    return;
                }
            }
            latest.insert(t.id.clone(), t.clone());
        }
        let _ = self.ticks.send(Arc::new(t));
    }

    pub async fn snapshot(&self, ids: &[String]) -> Vec<Arc<Tick>> {
        let latest = self.latest.read().await;
        ids.iter().filter_map(|id| latest.get(id).cloned().map(Arc::new)).collect()
    }

    /// 1-week YES price history for a Jupiter market straight from Polymarket's public CLOB
    /// (same market, same prices; no Jupiter rate limit). Cached 60s. `None` = fall back.
    pub async fn polymarket_history(&self, market_id: &str, points: usize) -> Option<Value> {
        let key = format!("{market_id}:{points}");
        if let Some((at, v)) = self.history_cache.lock().await.get(&key) {
            if at.elapsed() < Duration::from_secs(60) {
                return Some(v.clone());
            }
        }
        let tokens = self.resolve_tokens(&[market_id.to_string()]).await;
        let yes = tokens.iter().find(|(_, (_, is_yes))| *is_yes).map(|(t, _)| t.clone())?;
        let res = self
            .http
            .get("https://clob.polymarket.com/prices-history")
            .query(&[("market", yes.as_str()), ("interval", "1w"), ("fidelity", "15")])
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            tracing::warn!(status = %res.status(), "polymarket history failed; falling back");
            return None;
        }
        let body: Value = res.json().await.ok()?;
        let hist = body.get("history")?.as_array()?;
        if hist.is_empty() {
            return None;
        }
        let step = (hist.len() / points.max(2)).max(1);
        let mut pts: Vec<Value> = hist
            .iter()
            .step_by(step)
            .filter_map(|h| {
                let t = h.get("t")?.as_i64()?;
                let p = h.get("p")?.as_f64()?;
                Some(json!([t, (p * 1000.0).round() / 10.0]))
            })
            .collect();
        // Always end on the latest point.
        if let Some(last) = hist.last() {
            if let (Some(t), Some(p)) = (last.get("t").and_then(Value::as_i64), last.get("p").and_then(Value::as_f64)) {
                if pts.last().and_then(|v| v.get(0)).and_then(Value::as_i64) != Some(t) {
                    pts.push(json!([t, (p * 1000.0).round() / 10.0]));
                }
            }
        }
        let v = json!({ "market_id": market_id, "points": pts, "source": "polymarket" });
        let mut c = self.history_cache.lock().await;
        if c.len() > 2000 {
            c.clear();
        }
        c.insert(key, (Instant::now(), v.clone()));
        Some(v)
    }

    // ---------------- World ----------------

    async fn world_once(self: Arc<Self>, key: String) -> Result<(), String> {
        let mut req = WORLD_WS.into_client_request().map_err(|e| e.to_string())?;
        req.headers_mut()
            .insert("x-api-key", key.parse().map_err(|_| "invalid WORLD_API_KEY header".to_string())?);
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.map_err(|e| e.to_string())?;
        ws.send(tungstenite::Message::Text(
            json!({ "type": "subscribe", "channel": "world_prices", "all": true }).to_string(),
        ))
        .await
        .map_err(|e| e.to_string())?;
        self.set_status("world", true).await;
        tracing::info!("stream: World price feed connected");
        let mut ping = tokio::time::interval(Duration::from_secs(20));
        ping.tick().await;
        loop {
            tokio::select! {
                msg = ws.next() => match msg {
                    Some(Ok(tungstenite::Message::Text(t))) => self.on_world(&t).await,
                    Some(Ok(tungstenite::Message::Ping(p))) => { ws.send(tungstenite::Message::Pong(p)).await.map_err(|e| e.to_string())?; }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Err("closed by World".into()),
                    Some(Err(e)) => return Err(e.to_string()),
                    _ => {}
                },
                _ = ping.tick() => { ws.send(tungstenite::Message::Ping(Vec::new())).await.map_err(|e| e.to_string())?; }
            }
        }
    }

    async fn on_world(&self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        if v.get("channel").and_then(Value::as_str) != Some("world_prices") {
            return;
        }
        let Some(ticker) = v.get("market_ticker").and_then(Value::as_str) else { return };
        let mut yb = bps(v.get("yes_bid"));
        let mut ya = bps(v.get("yes_ask"));
        let mut nb = bps(v.get("no_bid"));
        let mut na = bps(v.get("no_ask"));
        // Per World docs NO mirrors YES: fill a missing side from the other one, exactly as the
        // REST adapter does, so streamed and fetched prices always agree.
        if yb.is_none() { yb = na.map(|x| 10_000 - x); }
        if ya.is_none() { ya = nb.map(|x| 10_000 - x); }
        if nb.is_none() { nb = ya.map(|x| 10_000 - x); }
        if na.is_none() { na = yb.map(|x| 10_000 - x); }
        self.publish(Tick { id: format!("{WORLD_PREFIX}{ticker}"), yb, ya, nb, na, ts: now_ms() }).await;
    }

    // ---------------- Polymarket (Jupiter) ----------------

    /// A browser is looking at Jupiter market `POLY-<id>`: make sure it is streamed.
    pub async fn want_jupiter(&self, market_id: &str) {
        if !market_id.starts_with("POLY-") || market_id.len() > 40 {
            return;
        }
        let mut want = self.poly_want.lock().await;
        if let Some(pos) = want.iter().position(|m| m == market_id) {
            // Refresh recency so actively viewed markets are the last to be dropped.
            let m = want.remove(pos).unwrap();
            want.push_back(m);
            return;
        }
        want.push_back(market_id.to_string());
        while want.len() > POLY_MAX_MARKETS {
            want.pop_front();
        }
        drop(want);
        self.poly_notify.notify_one();
    }

    /// Polymarket CLOB token ids [yes, no] for each wanted market (Gamma API, cached).
    async fn resolve_tokens(&self, ids: &[String]) -> HashMap<String, (String, bool)> {
        let missing: Vec<String> = {
            let cache = self.poly_tokens.read().await;
            ids.iter().filter(|id| !cache.contains_key(*id)).cloned().collect()
        };
        for chunk in missing.chunks(40) {
            let q: Vec<(&str, &str)> = chunk.iter().map(|id| ("id", id.trim_start_matches("POLY-"))).collect();
            let res = self.http.get(GAMMA).query(&q).send().await;
            let arr = match res {
                Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or(Value::Null),
                Ok(r) => {
                    tracing::warn!(status = %r.status(), "stream: Polymarket token lookup failed");
                    continue;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "stream: Polymarket token lookup failed");
                    continue;
                }
            };
            let mut cache = self.poly_tokens.write().await;
            for id in chunk {
                cache.entry(id.clone()).or_insert(None);
            }
            for m in arr.as_array().into_iter().flatten() {
                let Some(pid) = m.get("id").and_then(|x| x.as_str().map(String::from).or_else(|| x.as_i64().map(|n| n.to_string()))) else { continue };
                let parse = |k: &str| -> Option<Vec<String>> {
                    serde_json::from_str::<Vec<String>>(m.get(k)?.as_str()?).ok()
                };
                let (Some(tokens), Some(outcomes)) = (parse("clobTokenIds"), parse("outcomes")) else { continue };
                if tokens.len() != 2 || outcomes.len() != 2 {
                    continue;
                }
                let yes_first = outcomes[0].eq_ignore_ascii_case("yes");
                if !yes_first && !outcomes[1].eq_ignore_ascii_case("yes") {
                    continue;
                }
                let pair = if yes_first { [tokens[0].clone(), tokens[1].clone()] } else { [tokens[1].clone(), tokens[0].clone()] };
                cache.insert(format!("POLY-{pid}"), Some(pair));
            }
        }
        let cache = self.poly_tokens.read().await;
        let mut out = HashMap::new();
        for id in ids {
            if let Some(Some([y, n])) = cache.get(id) {
                out.insert(y.clone(), (id.clone(), true));
                out.insert(n.clone(), (id.clone(), false));
            }
        }
        out
    }

    async fn poly_once(self: Arc<Self>) -> Result<(), String> {
        // Idle until someone views a Jupiter market.
        loop {
            if !self.poly_want.lock().await.is_empty() {
                break;
            }
            self.poly_notify.notified().await;
        }
        let wanted: Vec<String> = self.poly_want.lock().await.iter().cloned().collect();
        let mut tokens = self.resolve_tokens(&wanted).await;
        if tokens.is_empty() {
            // Nothing resolvable yet: wait for new interest instead of spinning.
            tokio::time::timeout(Duration::from_secs(30), self.poly_notify.notified()).await.ok();
            return Ok(());
        }
        let (mut ws, _) = tokio_tungstenite::connect_async(POLY_WS).await.map_err(|e| e.to_string())?;
        let ids: Vec<&String> = tokens.keys().collect();
        ws.send(tungstenite::Message::Text(
            json!({ "assets_ids": ids, "type": "market", "custom_feature_enabled": true }).to_string(),
        ))
        .await
        .map_err(|e| e.to_string())?;
        self.set_status("polymarket", true).await;
        tracing::info!(markets = wanted.len(), "stream: Polymarket feed connected");
        let mut ping = tokio::time::interval(Duration::from_secs(10));
        ping.tick().await;
        loop {
            tokio::select! {
                msg = ws.next() => match msg {
                    Some(Ok(tungstenite::Message::Text(t))) => self.on_poly(&t, &tokens).await,
                    Some(Ok(tungstenite::Message::Ping(p))) => { ws.send(tungstenite::Message::Pong(p)).await.map_err(|e| e.to_string())?; }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Err("closed by Polymarket".into()),
                    Some(Err(e)) => return Err(e.to_string()),
                    _ => {}
                },
                _ = ping.tick() => { ws.send(tungstenite::Message::Text("PING".into())).await.map_err(|e| e.to_string())?; }
                _ = self.poly_notify.notified() => {
                    // New markets wanted: let a burst of interest gather, then add them to the
                    // open connection (Polymarket supports `operation: subscribe`). When the set
                    // has grown well past the cap, reconnect fresh to shed stale subscriptions.
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let wanted: Vec<String> = self.poly_want.lock().await.iter().cloned().collect();
                    let next = self.resolve_tokens(&wanted).await;
                    let fresh: Vec<String> = next.keys().filter(|k| !tokens.contains_key(*k)).cloned().collect();
                    if fresh.is_empty() { continue; }
                    if tokens.len() + fresh.len() > POLY_MAX_MARKETS * 3 {
                        let _ = ws.close(None).await;
                        return Ok(());
                    }
                    ws.send(tungstenite::Message::Text(
                        json!({ "assets_ids": fresh, "operation": "subscribe", "custom_feature_enabled": true }).to_string(),
                    )).await.map_err(|e| e.to_string())?;
                    tokens.extend(next);
                }
            }
        }
    }

    async fn on_poly(&self, text: &str, tokens: &HashMap<String, (String, bool)>) {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        let items: Vec<&Value> = match &v {
            Value::Array(a) => a.iter().collect(),
            other => vec![other],
        };
        let mut updates: Vec<(String, Option<u32>, Option<u32>)> = Vec::new();
        for it in items {
            if let Some(changes) = it.get("price_changes").and_then(Value::as_array) {
                for c in changes {
                    if let Some(a) = c.get("asset_id").and_then(Value::as_str) {
                        if c.get("best_bid").is_some() || c.get("best_ask").is_some() {
                            updates.push((a.to_string(), bps(c.get("best_bid")), bps(c.get("best_ask"))));
                        }
                    }
                }
            } else if let Some(a) = it.get("asset_id").and_then(Value::as_str) {
                if it.get("bids").is_some() || it.get("asks").is_some() {
                    // Book snapshot: best bid is the highest bid, best ask the lowest ask.
                    let best = |k: &str, max: bool| -> Option<u32> {
                        let lv = it.get(k)?.as_array()?;
                        let prices = lv.iter().filter_map(|l| bps(l.get("price")));
                        if max { prices.max() } else { prices.min() }
                    };
                    updates.push((a.to_string(), best("bids", true), best("asks", false)));
                } else if it.get("best_bid").is_some() || it.get("best_ask").is_some() {
                    updates.push((a.to_string(), bps(it.get("best_bid")), bps(it.get("best_ask"))));
                }
            }
        }
        for (asset, bid, ask) in updates {
            let Some((market, is_yes)) = tokens.get(&asset) else { continue };
            let id = format!("{JUP_PREFIX}{market}");
            let mut t = self.latest.read().await.get(&id).cloned().unwrap_or(Tick {
                id: id.clone(),
                yb: None,
                ya: None,
                nb: None,
                na: None,
                ts: 0,
            });
            if *is_yes {
                t.yb = bid;
                t.ya = ask;
            } else {
                t.nb = bid;
                t.na = ask;
            }
            t.ts = now_ms();
            self.publish(t).await;
        }
    }
}

/// One browser connection. Client → server:
///   {"op":"sub","ids":["world:WX…","jupiter_prediction:POLY-…"]}
///   {"op":"unsub","ids":[…]}
///   {"op":"room","room":"world:EVENT"}   (chat room; null leaves)
/// Server → client:
///   {"t":"hello"} · {"t":"px","d":[Tick…]} (coalesced every 40ms) · {"t":"chat","m":ChatMsg}
pub async fn client_session(hub: Arc<StreamHub>, socket: WebSocket) {
    let (mut tx, mut rx) = socket.split();
    let mut prices = hub.ticks.subscribe();
    let mut chat = hub.chat.subscribe();
    let mut subs: HashSet<String> = HashSet::new();
    let mut room: Option<String> = None;
    let mut pending: HashMap<String, Arc<Tick>> = HashMap::new();
    let mut flush = tokio::time::interval(Duration::from_millis(FLUSH_MS));
    flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.tick().await;

    if tx.send(Message::Text(json!({ "t": "hello" }).to_string())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            m = rx.next() => match m {
                Some(Ok(Message::Text(t))) => {
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    let ids: Vec<String> = v.get("ids").and_then(Value::as_array).map(|a| {
                        a.iter().filter_map(Value::as_str).filter(|s| s.len() < 200).map(String::from).take(CLIENT_MAX_SUBS).collect()
                    }).unwrap_or_default();
                    match v.get("op").and_then(Value::as_str) {
                        Some("sub") => {
                            let mut fresh = Vec::new();
                            for id in ids {
                                if subs.len() >= CLIENT_MAX_SUBS { break; }
                                if let Some(m) = id.strip_prefix(JUP_PREFIX) { hub.want_jupiter(m).await; }
                                if subs.insert(id.clone()) { fresh.push(id); }
                            }
                            for t in hub.snapshot(&fresh).await { pending.insert(t.id.clone(), t); }
                        }
                        Some("unsub") => { for id in ids { subs.remove(&id); pending.remove(&id); } }
                        Some("room") => {
                            room = v.get("room").and_then(Value::as_str).filter(|r| r.len() < 200).map(String::from);
                        }
                        _ => {}
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
            r = prices.recv() => match r {
                Ok(t) => { if subs.contains(&t.id) { pending.insert(t.id.clone(), t); } }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // We missed updates: resend the latest for everything this client watches,
                    // so what it shows is current again.
                    let ids: Vec<String> = subs.iter().cloned().collect();
                    for t in hub.snapshot(&ids).await { pending.insert(t.id.clone(), t); }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            r = chat.recv() => {
                if let Ok(c) = r {
                    if room.as_deref() == Some(c.room.as_str()) {
                        let msg = json!({ "t": "chat", "m": &*c }).to_string();
                        if tx.send(Message::Text(msg)).await.is_err() { break; }
                    }
                }
            },
            _ = flush.tick() => {
                if !pending.is_empty() {
                    let d: Vec<Tick> = pending.drain().map(|(_, v)| (*v).clone()).collect();
                    let msg = json!({ "t": "px", "d": d }).to_string();
                    if tx.send(Message::Text(msg)).await.is_err() { break; }
                }
            },
            _ = ping.tick() => {
                if tx.send(Message::Ping(Vec::new())).await.is_err() { break; }
            }
        }
    }
}
