use super::{
    BuildPredictionOrderReq, ExecutePredictionOrderReq, ExecutionReceipt, NormalizedEvent,
    NormalizedMarket, NormalizedOrderbook, OrderbookLevel, PredictionError, PredictionVenue,
    UnsignedOrderTx,
};
use async_trait::async_trait;
use janus_core::SolanaPubkey;
use reqwest::Client;
use serde_json::{json, Value};

pub const JUP_PRED_BASE_URL: &str = "https://api.jup.ag/prediction/v1";
pub const JUP_PRED_MIN_BUY_MICRO_USD: u64 = 5_000_000; // $5.00
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

#[derive(Debug, Clone)]
pub struct JupiterPredictionAdapter {
    client: Client,
    base_url: String,
    api_key: Option<String>,
}

impl JupiterPredictionAdapter {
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

    /// Parses raw `GET https://api.jup.ag/prediction/v1/events` JSON payload, preserving exact
    /// 1e6 micro-USD precision on `volumeUsd` / `volume24hr`.
    pub fn parse_events_json(body: &Value) -> Vec<NormalizedEvent> {
        let Some(items) = body.get("data").and_then(|d| d.as_array()) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(items.len());
        for ev in items {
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
                    // Jupiter market `pricing.volume` is WHOLE USD, whereas event `volumeUsd` is 1e6 micro-USD.
                    let market_vol_micro = Self::parse_micro_usd(pricing.get("volume"))
                        .saturating_mul(1_000_000);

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
                        volume_micro_usd: market_vol_micro,
                        close_time_unix: m.get("closeTime").and_then(|v| v.as_i64()),
                    });
                }
            }

            out.push(NormalizedEvent {
                venue: "jupiter_prediction".into(),
                event_id,
                title,
                category,
                is_live,
                volume_micro_usd,
                volume_24h_micro_usd,
                image_url,
                markets,
            });
        }
        out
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
                        ("limit", &limit.clamp(1, 100).to_string()),
                    ]),
            )
            .send()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }
}

#[async_trait]
impl PredictionVenue for JupiterPredictionAdapter {
    fn id(&self) -> &'static str {
        "jupiter_prediction"
    }

    async fn list_events(&self, limit: usize) -> Result<Vec<NormalizedEvent>, PredictionError> {
        let url = format!(
            "{}/events?limit={}&includeMarkets=true",
            self.base_url,
            limit.clamp(1, 50)
        );
        let resp = self
            .apply_auth(self.client.get(url))
            .send()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        Ok(Self::parse_events_json(&json))
    }

    async fn get_orderbook(
        &self,
        market_id: &str,
    ) -> Result<NormalizedOrderbook, PredictionError> {
        let url = format!("{}/orderbook/{}", self.base_url, market_id.trim());
        let resp = self
            .apply_auth(self.client.get(url))
            .send()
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
            .send()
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
            .send()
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
            .send()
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
                    .delete(format!("{}/positions/{position_pubkey}", self.base_url))
                    .json(&json!({ "ownerPubkey": owner_pubkey })),
            )
            .send()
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
                    .post(format!("{}/positions/{position_pubkey}/claim", self.base_url))
                    .json(&json!({ "ownerPubkey": owner_pubkey })),
            )
            .send()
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
