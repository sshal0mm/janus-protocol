use crate::oracle_feed::PerpAsset;
use janus_core::{CustodyRiskParams, FairValueVerdict, SolanaPubkey};
use janus_solana::{decode_custody, SolanaClusterRpc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, thiserror::Error)]
pub enum PerpsError {
    #[error("Unknown perpetual asset '{0}'")]
    UnknownAsset(String),
    #[error("Invalid wallet pubkey '{0}'")]
    InvalidWallet(String),
    #[error("HTTP failure calling Jupiter Perps API: {0}")]
    Http(String),
    #[error("Jupiter Perps API returned error ({status}): {body}")]
    ApiError { status: u16, body: String },
    #[error("Fair-value oracle rejected trade: {0}")]
    OracleRejected(String),
    #[error("Failed decoding on-chain custody account: {0}")]
    OnchainDecode(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolInfo {
    pub long_available_liquidity: Option<String>,
    pub long_borrow_rate_percent: Option<String>,
    pub long_utilization_percent: Option<String>,
    pub short_available_liquidity: Option<String>,
    pub short_borrow_rate_percent: Option<String>,
    pub short_utilization_percent: Option<String>,
    pub open_fee_percent: Option<String>,
    pub max_request_execution_sec: Option<String>,
    pub max_price_impact_fee_percent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketStats {
    pub price: String,
    #[serde(rename = "priceChange24H")]
    pub price_change_24h: Option<String>,
    #[serde(rename = "priceHigh24H")]
    pub price_high_24h: Option<String>,
    #[serde(rename = "priceLow24H")]
    pub price_low_24h: Option<String>,
    pub volume: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerpMarketOverview {
    pub asset: PerpAsset,
    pub symbol: String,
    pub mint: String,
    pub custody_pubkey: String,
    pub stats: MarketStats,
    pub pool_info: Option<PoolInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TpslInput {
    pub receive_token: String,
    pub trigger_price: String,
    pub request_type: String, // "tp" | "sl"
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncreasePositionRequest {
    pub asset: String,
    pub input_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_token_amount: Option<String>,
    pub side: String, // "long" | "short"
    pub max_slippage_bps: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leverage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_usd_delta: Option<String>,
    pub wallet_address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tpsl: Option<Vec<TpslInput>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncreasePositionResponse {
    pub position_pubkey: Option<String>,
    pub quote: Value,
    pub serialized_tx_base64: String,
    pub tpsl: Option<Vec<Value>>,
    pub tx_metadata: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecreasePositionRequest {
    pub position_pubkey: String,
    pub receive_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_usd_delta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entire_position: Option<bool>,
    pub max_slippage_bps: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecreasePositionResponse {
    pub position_pubkey: Option<String>,
    pub quote: Value,
    pub serialized_tx_base64: String,
    pub tx_metadata: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseAllResponse {
    pub serialized_txs: Vec<Value>,
    pub tx_metadata: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitOrderRequest {
    pub asset: String,
    pub input_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_token_amount: Option<String>,
    pub side: String,
    pub trigger_price: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leverage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_usd_delta: Option<String>,
    pub wallet_address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TpslCreateItem {
    pub receive_token: String,
    pub trigger_price: String,
    pub request_type: String,
    pub entire_position: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_usd_delta: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TpslCreateRequest {
    pub wallet_address: String,
    pub position_pubkey: String,
    pub tpsl: Vec<TpslCreateItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TpslPatchRequest {
    pub position_request_pubkey: String,
    pub trigger_price: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutePerpsTxRequest {
    pub action: String,
    pub serialized_tx_base64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutePerpsTxResponse {
    pub action: String,
    pub txid: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionItem {
    pub asset: String,
    pub position_pubkey: String,
    pub side: String,
    pub leverage: String,
    pub size_usd: String,
    pub collateral_usd: String,
    pub entry_price_usd: String,
    pub mark_price_usd: String,
    pub liquidation_price_usd: String,
    pub pnl_after_fees_usd: Option<String>,
    pub tpsl_requests: Option<Vec<Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitOrderItem {
    #[serde(flatten)]
    pub fields: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeItem {
    #[serde(flatten)]
    pub fields: Value,
}

/// Real Jupiter Perps v2/v1 execution & telemetry client matching `@jup-ag/cli/PerpsClient.ts`.
#[derive(Debug, Clone)]
pub struct JupiterPerpsClient {
    client: Client,
    base_v2: String,
    base_v1: String,
    jup_api_key: Option<String>,
}

impl JupiterPerpsClient {
    pub fn new(client: Client, jup_api_key: Option<String>) -> Self {
        Self {
            client,
            base_v2: "https://perps-api.jup.ag/v2".into(),
            base_v1: "https://perps-api.jup.ag/v1".into(),
            jup_api_key: jup_api_key.filter(|k| !k.trim().is_empty()),
        }
    }

    pub fn with_base_urls(
        client: Client,
        base_v2: impl Into<String>,
        base_v1: impl Into<String>,
        jup_api_key: Option<String>,
    ) -> Self {
        Self {
            client,
            base_v2: base_v2.into().trim_end_matches('/').to_string(),
            base_v1: base_v1.into().trim_end_matches('/').to_string(),
            jup_api_key: jup_api_key.filter(|k| !k.trim().is_empty()),
        }
    }

    fn apply_auth(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(k) = &self.jup_api_key {
            rb.header("x-api-key", k)
        } else {
            rb
        }
    }

    async fn decode_json<T: serde::de::DeserializeOwned>(
        resp: reqwest::Response,
    ) -> Result<T, PerpsError> {
        let status = resp.status();
        let text = resp.text().await.map_err(|e| PerpsError::Http(e.to_string()))?;
        if !status.is_success() {
            return Err(PerpsError::ApiError {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text)
            .map_err(|e| PerpsError::Http(format!("JSON decode error: {e}; raw={text}")))
    }

    pub async fn get_market_overview(&self, asset: PerpAsset) -> Result<PerpMarketOverview, PerpsError> {
        let mint = asset.mint();
        let stats_req = self.apply_auth(
            self.client
                .get(format!("{}/market-stats?mint={mint}", self.base_v2)),
        );
        let pool_req = self.apply_auth(
            self.client
                .get(format!("{}/pool-info?mint={mint}", self.base_v1)),
        );
        let (stats_res, pool_res) = tokio::join!(stats_req.send(), pool_req.send());
        let stats_resp = stats_res.map_err(|e| PerpsError::Http(e.to_string()))?;
        let stats: MarketStats = Self::decode_json(stats_resp).await?;

        let pool_info = match pool_res {
            Ok(r) if r.status().is_success() => r.json::<PoolInfo>().await.ok(),
            _ => None,
        };

        Ok(PerpMarketOverview {
            asset,
            symbol: asset.symbol().into(),
            mint: mint.into(),
            custody_pubkey: asset.custody_pubkey().into(),
            stats,
            pool_info,
        })
    }

    pub async fn get_all_markets(&self) -> Result<Vec<PerpMarketOverview>, PerpsError> {
        let (sol, btc, eth) = tokio::join!(
            self.get_market_overview(PerpAsset::Sol),
            self.get_market_overview(PerpAsset::Btc),
            self.get_market_overview(PerpAsset::Eth),
        );
        Ok(vec![sol?, btc?, eth?])
    }

    pub async fn get_positions(&self, wallet_address: &str) -> Result<Value, PerpsError> {
        SolanaPubkey::parse(wallet_address)
            .map_err(|_| PerpsError::InvalidWallet(wallet_address.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/positions?walletAddress={wallet_address}", self.base_v2)),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn get_limit_orders(&self, wallet_address: &str) -> Result<Value, PerpsError> {
        SolanaPubkey::parse(wallet_address)
            .map_err(|_| PerpsError::InvalidWallet(wallet_address.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/orders/limit?walletAddress={wallet_address}", self.base_v2)),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn get_trades(&self, wallet_address: &str) -> Result<Value, PerpsError> {
        SolanaPubkey::parse(wallet_address)
            .map_err(|_| PerpsError::InvalidWallet(wallet_address.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .get(format!("{}/trades?walletAddress={wallet_address}", self.base_v2)),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    /// Validates fair-value verdict first, then requests an unsigned serialized tx from `POST /v2/positions/increase`.
    pub async fn build_increase_position(
        &self,
        req: &IncreasePositionRequest,
        fair_value: &FairValueVerdict,
    ) -> Result<IncreasePositionResponse, PerpsError> {
        SolanaPubkey::parse(&req.wallet_address)
            .map_err(|_| PerpsError::InvalidWallet(req.wallet_address.clone()))?;
        if PerpAsset::parse(&req.asset).is_none() {
            return Err(PerpsError::UnknownAsset(req.asset.clone()));
        }
        if fair_value.accepted_venues.len() < 2 {
            return Err(PerpsError::OracleRejected(
                "Fair-value oracle quorum below minimum 2".into(),
            ));
        }

        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/positions/increase", self.base_v2))
                    .json(req),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn build_decrease_position(
        &self,
        req: &DecreasePositionRequest,
    ) -> Result<DecreasePositionResponse, PerpsError> {
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/positions/decrease", self.base_v2))
                    .json(req),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn build_close_all(&self, wallet_address: &str) -> Result<CloseAllResponse, PerpsError> {
        SolanaPubkey::parse(wallet_address)
            .map_err(|_| PerpsError::InvalidWallet(wallet_address.into()))?;
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/positions/close-all", self.base_v2))
                    .json(&serde_json::json!({ "walletAddress": wallet_address })),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn build_limit_order(&self, req: &LimitOrderRequest) -> Result<Value, PerpsError> {
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/orders/limit", self.base_v2))
                    .json(req),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn build_tpsl(&self, req: &TpslCreateRequest) -> Result<Value, PerpsError> {
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/tpsl", self.base_v2))
                    .json(req),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn patch_tpsl(&self, req: &TpslPatchRequest) -> Result<Value, PerpsError> {
        let resp = self
            .apply_auth(
                self.client
                    .patch(format!("{}/tpsl", self.base_v2))
                    .json(req),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn delete_tpsl(&self, position_request_pubkey: &str) -> Result<Value, PerpsError> {
        let resp = self
            .apply_auth(
                self.client
                    .delete(format!("{}/tpsl", self.base_v2))
                    .json(&serde_json::json!({ "positionRequestPubkey": position_request_pubkey })),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn execute_signed_tx(
        &self,
        req: &ExecutePerpsTxRequest,
    ) -> Result<ExecutePerpsTxResponse, PerpsError> {
        let resp = self
            .apply_auth(
                self.client
                    .post(format!("{}/transaction/execute", self.base_v2))
                    .json(req),
            )
            .send()
            .await
            .map_err(|e| PerpsError::Http(e.to_string()))?;
        Self::decode_json(resp).await
    }

    pub async fn fetch_onchain_custody_risk(
        &self,
        rpc: &dyn SolanaClusterRpc,
        asset: PerpAsset,
    ) -> Result<CustodyRiskParams, PerpsError> {
        let raw = rpc
            .get_account_info_base64(asset.custody_pubkey())
            .await
            .map_err(|e| PerpsError::OnchainDecode(e.to_string()))?
            .ok_or_else(|| PerpsError::OnchainDecode("custody account missing".into()))?;
        let custody =
            decode_custody(&raw).map_err(|e| PerpsError::OnchainDecode(e.to_string()))?;
        Ok(custody.to_risk_params())
    }
}
