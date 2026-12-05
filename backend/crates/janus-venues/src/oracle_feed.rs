use chrono::Utc;
use janus_core::{evaluate_fair_value, FairValueError, FairValuePolicy, FairValueVerdict, MicroUsd, VenueQuote};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum PerpAsset {
    Sol,
    Btc,
    Eth,
}

impl PerpAsset {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Sol => "SOL",
            Self::Btc => "BTC",
            Self::Eth => "ETH",
        }
    }

    pub fn mint(self) -> &'static str {
        match self {
            Self::Sol => "So11111111111111111111111111111111111111112",
            Self::Btc => "3NZ9JMVBmGAqocybic2c7LQCJScmgsAZ6vQqTDzcqmJh",
            Self::Eth => "7vfCXTUXx5WJV5JADk17DUJ4ksgau7utNKj4b963voxs",
        }
    }

    pub fn custody_pubkey(self) -> &'static str {
        match self {
            Self::Sol => janus_solana::SOL_CUSTODY_PUBKEY,
            Self::Btc => janus_solana::BTC_CUSTODY_PUBKEY,
            Self::Eth => janus_solana::ETH_CUSTODY_PUBKEY,
        }
    }

    pub fn binance_pair(self) -> &'static str {
        match self {
            Self::Sol => "SOLUSDT",
            Self::Btc => "BTCUSDT",
            Self::Eth => "ETHUSDT",
        }
    }

    pub fn coinbase_pair(self) -> &'static str {
        match self {
            Self::Sol => "SOL-USD",
            Self::Btc => "BTC-USD",
            Self::Eth => "ETH-USD",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let upper = s.trim().to_ascii_uppercase();
        if upper == "SOL" || s.trim() == Self::Sol.mint() {
            Some(Self::Sol)
        } else if upper == "BTC" || s.trim() == Self::Btc.mint() {
            Some(Self::Btc)
        } else if upper == "ETH" || s.trim() == Self::Eth.mint() {
            Some(Self::Eth)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiveOracleAggregator {
    client: Client,
    jup_api_key: Option<String>,
    policy: FairValuePolicy,
}

impl LiveOracleAggregator {
    pub fn new(client: Client, jup_api_key: Option<String>, policy: FairValuePolicy) -> Self {
        Self {
            client,
            jup_api_key: jup_api_key.filter(|k| !k.trim().is_empty()),
            policy,
        }
    }

    async fn fetch_jupiter(&self, asset: PerpAsset, now: i64) -> Option<VenueQuote> {
        let mint = asset.mint();
        let mut req = self
            .client
            .get(format!("https://api.jup.ag/price/v3?ids={mint}"));
        if let Some(k) = &self.jup_api_key {
            req = req.header("x-api-key", k);
        }
        let resp = match req.send().await {
            Ok(r) if r.status().is_success() => r,
            _ => {
                self.client
                    .get(format!("https://lite-api.jup.ag/price/v3?ids={mint}"))
                    .send()
                    .await
                    .ok()?
            }
        };
        let json: Value = resp.json().await.ok()?;
        let usd = json.get(mint)?.get("usdPrice")?.as_f64()?;
        Some(VenueQuote {
            venue: "jupiter_v3".into(),
            price: MicroUsd::from_dollars_f64(usd)?,
            bid: None,
            ask: None,
            observed_at_unix: now,
            confidence_bps: None,
        })
    }

    async fn fetch_binance(&self, asset: PerpAsset, now: i64) -> Option<VenueQuote> {
        let pair = asset.binance_pair();
        let resp = self
            .client
            .get(format!(
                "https://api.binance.com/api/v3/ticker/bookTicker?symbol={pair}"
            ))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let json: Value = resp.json().await.ok()?;
        let bid = json.get("bidPrice")?.as_str()?.parse::<f64>().ok()?;
        let ask = json.get("askPrice")?.as_str()?.parse::<f64>().ok()?;
        let mid = (bid + ask) / 2.0;
        Some(VenueQuote {
            venue: "binance".into(),
            price: MicroUsd::from_dollars_f64(mid)?,
            bid: MicroUsd::from_dollars_f64(bid),
            ask: MicroUsd::from_dollars_f64(ask),
            observed_at_unix: now,
            confidence_bps: None,
        })
    }

    async fn fetch_coinbase(&self, asset: PerpAsset, now: i64) -> Option<VenueQuote> {
        let pair = asset.coinbase_pair();
        let resp = self
            .client
            .get(format!(
                "https://api.exchange.coinbase.com/products/{pair}/ticker"
            ))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let json: Value = resp.json().await.ok()?;
        let price = json.get("price")?.as_str()?.parse::<f64>().ok()?;
        let observed_at_unix = json
            .get("time")
            .and_then(|v| v.as_str())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp())
            .unwrap_or(now);
        let bid = json
            .get("bid")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .and_then(MicroUsd::from_dollars_f64);
        let ask = json
            .get("ask")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .and_then(MicroUsd::from_dollars_f64);
        Some(VenueQuote {
            venue: "coinbase".into(),
            price: MicroUsd::from_dollars_f64(price)?,
            bid,
            ask,
            observed_at_unix,
            confidence_bps: None,
        })
    }

    pub async fn check_fair_value(&self, asset: PerpAsset) -> Result<FairValueVerdict, FairValueError> {
        let now = Utc::now().timestamp();
        let (jup, bin, cb) = tokio::join!(
            self.fetch_jupiter(asset, now),
            self.fetch_binance(asset, now),
            self.fetch_coinbase(asset, now)
        );
        let quotes: Vec<VenueQuote> = [jup, bin, cb].into_iter().flatten().collect();
        evaluate_fair_value(&quotes, now, &self.policy)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerpCandle {
    pub time: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerpCandlesResponse {
    pub asset: String,
    pub interval: String,
    pub source: String,
    pub candles: Vec<PerpCandle>,
}

fn map_candle_interval(interval: &str) -> (&'static str, &'static str, &'static str) {
    match interval.trim().to_ascii_lowercase().as_str() {
        "1m" | "1_minute" => ("1m", "1_MINUTE", "1m"),
        "5m" | "5_minute" => ("5m", "5_MINUTE", "5m"),
        "1h" | "1_hour" => ("1h", "1_HOUR", "1h"),
        "4h" | "4_hour" => ("4h", "4_HOUR", "4h"),
        "1d" | "1_day" => ("1d", "1_DAY", "1d"),
        _ => ("15m", "15_MINUTE", "15m"),
    }
}

/// Fetches OHLCV candles from Jupiter's native v2 chart API (`datapi.jup.ag/v2/charts`),
/// falling back automatically to Binance `klines` if Jupiter charts returns an error.
pub async fn fetch_perp_candles(
    client: &Client,
    asset: PerpAsset,
    interval: &str,
    limit: usize,
) -> Result<PerpCandlesResponse, String> {
    let (norm_interval, jup_interval, bin_interval) = map_candle_interval(interval);
    let count = limit.clamp(10, 300);
    let now_ms = Utc::now().timestamp_millis();

    let jup_url = format!("https://datapi.jup.ag/v2/charts/{}", asset.mint());
    let jup_res = client
        .get(&jup_url)
        .query(&[
            ("interval", jup_interval),
            ("type", "price"),
            ("to", &now_ms.to_string()),
            ("candles", &count.to_string()),
        ])
        .send()
        .await;

    if let Ok(resp) = jup_res {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some(arr) = json.get("candles").and_then(|c| c.as_array()) {
                    let candles: Vec<PerpCandle> = arr
                        .iter()
                        .filter_map(|c| {
                            Some(PerpCandle {
                                time: c.get("time")?.as_i64()?,
                                open: c.get("open")?.as_f64()?,
                                high: c.get("high")?.as_f64()?,
                                low: c.get("low")?.as_f64()?,
                                close: c.get("close")?.as_f64()?,
                                volume: c.get("volume").and_then(|v| v.as_f64()).unwrap_or(0.0),
                            })
                        })
                        .collect();
                    if !candles.is_empty() {
                        return Ok(PerpCandlesResponse {
                            asset: asset.symbol().into(),
                            interval: norm_interval.into(),
                            source: "jupiter".into(),
                            candles,
                        });
                    }
                }
            }
        }
    }

    let bin_resp = client
        .get("https://api.binance.com/api/v3/klines")
        .query(&[
            ("symbol", asset.binance_pair()),
            ("interval", bin_interval),
            ("limit", &count.to_string()),
        ])
        .send()
        .await
        .map_err(|e| format!("Candle fallback failed: {e}"))?;
    if !bin_resp.status().is_success() {
        return Err(format!("Binance klines returned HTTP {}", bin_resp.status()));
    }
    let rows: Vec<Vec<Value>> = bin_resp
        .json()
        .await
        .map_err(|e| format!("Invalid Binance klines JSON: {e}"))?;
    let candles: Vec<PerpCandle> = rows
        .iter()
        .filter_map(|r| {
            let t_ms = r.first()?.as_i64()?;
            let o = r.get(1)?.as_str()?.parse::<f64>().ok()?;
            let h = r.get(2)?.as_str()?.parse::<f64>().ok()?;
            let l = r.get(3)?.as_str()?.parse::<f64>().ok()?;
            let c = r.get(4)?.as_str()?.parse::<f64>().ok()?;
            let v = r.get(5).and_then(|x| x.as_str()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
            Some(PerpCandle {
                time: t_ms / 1000,
                open: o,
                high: h,
                low: l,
                close: c,
                volume: v,
            })
        })
        .collect();

    Ok(PerpCandlesResponse {
        asset: asset.symbol().into(),
        interval: norm_interval.into(),
        source: "binance".into(),
        candles,
    })
}
