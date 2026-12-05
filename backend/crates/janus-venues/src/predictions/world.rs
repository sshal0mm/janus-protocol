use super::{
    BuildPredictionOrderReq, ExecutePredictionOrderReq, ExecutionReceipt, NormalizedEvent,
    NormalizedMarket, NormalizedOrderbook, PredictionError, PredictionVenue, UnsignedOrderTx,
};
use async_trait::async_trait;
use janus_core::SolanaPubkey;
use reqwest::Client;
use serde_json::{json, Value};

pub const WORLD_META_BASE: &str = "https://api.world.xyz";
pub const WORLD_ORDER_BASE: &str = "https://quote-api.world.xyz";
pub const WORLD_LANDER_URL: &str = "https://lander.world.xyz";
pub const WORLD_CASH_MINT: &str = "CASHx9KJUStyftLFWGvEVf59SGeG9sh5FfcnZMVPCASH";
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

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

    pub fn parse_events_json(body: &Value) -> Vec<NormalizedEvent> {
        let Some(items) = body
            .as_array()
            .or_else(|| body.get("events").and_then(|v| v.as_array()))
            .or_else(|| body.get("data").and_then(|v| v.as_array()))
        else {
            return Vec::new();
        };

        items
            .iter()
            .map(|ev| {
                let event_id = ev
                    .get("ticker")
                    .or_else(|| ev.get("event_ticker"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let title = ev
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&event_id)
                    .to_string();
                let category = ev
                    .get("category")
                    .and_then(|v| v.as_str())
                    .unwrap_or("world")
                    .to_string();
                let markets = ev
                    .get("markets")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .map(|m| NormalizedMarket {
                                venue: "world".into(),
                                market_id: m
                                    .get("ticker")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string(),
                                title: m
                                    .get("title")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string(),
                                status: m
                                    .get("status")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("active")
                                    .to_string(),
                                yes_mint: m
                                    .get("yesMint")
                                    .or_else(|| m.get("yes_mint"))
                                    .and_then(|v| v.as_str())
                                    .map(String::from),
                                no_mint: m
                                    .get("noMint")
                                    .or_else(|| m.get("no_mint"))
                                    .and_then(|v| v.as_str())
                                    .map(String::from),
                                yes_bid_bps: None,
                                yes_ask_bps: None,
                                volume_micro_usd: m
                                    .get("volume")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0),
                                close_time_unix: m.get("closeTime").and_then(|v| v.as_i64()),
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                NormalizedEvent {
                    venue: "world".into(),
                    event_id,
                    title,
                    category,
                    is_live: true,
                    volume_micro_usd: ev.get("volume").and_then(|v| v.as_u64()).unwrap_or(0),
                    volume_24h_micro_usd: 0,
                    image_url: ev
                        .get("imageUrl")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    markets,
                }
            })
            .collect()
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
        let url = format!("{}/api/v1/events?limit={}", self.meta_base, limit.clamp(1, 50));
        let resp = self
            .client
            .get(url)
            .header("x-api-key", &self.api_key)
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
        let url = format!("{}/api/v1/market/{}/orderbook", self.meta_base, market_id.trim());
        let resp = self
            .client
            .get(url)
            .header("x-api-key", &self.api_key)
            .send()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        let yes_levels = super::jupiter::JupiterPredictionAdapter::parse_ob_side(json.get("yes"));
        let no_levels = super::jupiter::JupiterPredictionAdapter::parse_ob_side(json.get("no"));
        Ok(NormalizedOrderbook {
            venue: self.id().into(),
            market_id: market_id.to_string(),
            yes_levels,
            no_levels,
            raw: json,
        })
    }

    async fn build_order(
        &self,
        req: &BuildPredictionOrderReq,
    ) -> Result<UnsignedOrderTx, PredictionError> {
        SolanaPubkey::parse(&req.owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(req.owner_pubkey.clone()))?;
        let output_mint = req
            .output_mint
            .as_deref()
            .ok_or(PredictionError::MissingParam("output_mint"))?;
        let input_mint = req.input_mint.as_deref().unwrap_or(USDC_MINT);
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
                ("amount", &req.deposit_amount_micro.to_string()),
                ("slippageBps", &slippage),
                ("dynamicComputeUnitLimit", "true"),
            ])
            .send()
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
            .send()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        let json = Self::read_json(resp).await?;
        Self::parse_lander_response(json)
    }

    async fn get_positions(&self, owner_pubkey: &str) -> Result<Value, PredictionError> {
        SolanaPubkey::parse(owner_pubkey)
            .map_err(|_| PredictionError::InvalidWallet(owner_pubkey.into()))?;
        let resp = self
            .client
            .get(format!("{}/api/v1/positions", self.meta_base))
            .query(&[("wallet", owner_pubkey)])
            .header("x-api-key", &self.api_key)
            .send()
            .await
            .map_err(|e| PredictionError::Http(e.to_string()))?;
        Self::read_json(resp).await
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
            output_mint: Some(WORLD_CASH_MINT.into()),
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
