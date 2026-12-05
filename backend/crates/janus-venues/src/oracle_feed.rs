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
        match s.trim().to_ascii_uppercase().as_str() {
            "SOL" | "SO11111111111111111111111111111111111111112" => Some(Self::Sol),
            "BTC" | "3NZ9JMVBMGAQOCYBIC2C7LQCJSCMGSaz6VQQTdzcqmjh" => Some(Self::Btc),
            "ETH" | "7VFCXTUXX5WJV5JADK17DUJ4KSGAU7UTNKJ4B963VOXS" => Some(Self::Eth),
            _ => {
                // Exact case-sensitive mint match fallback
                if s.trim() == Self::Btc.mint() {
                    Some(Self::Btc)
                } else if s.trim() == Self::Eth.mint() {
                    Some(Self::Eth)
                } else if s.trim() == Self::Sol.mint() {
                    Some(Self::Sol)
                } else {
                    None
                }
            }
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
            observed_at_unix: now,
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
