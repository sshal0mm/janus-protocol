use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub const TOKEN_PROGRAM_ID: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
pub const TOKEN_2022_PROGRAM_ID: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
pub const ATA_PROGRAM_ID: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigInfo {
    pub signature: String,
    pub slot: u64,
    pub block_time: Option<i64>,
    pub err: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenAccountActivity {
    pub token_account: String,
    pub owner: String,
    pub mint: String,
    pub pre_raw_amount: u128,
    pub post_raw_amount: u128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtaCreationEvent {
    pub funding_payer: String,
    pub new_ata: String,
    pub owner: String,
    pub mint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseAccountEvent {
    pub closed_account: String,
    pub destination: String,
    pub authority: Option<String>,
}

/// Complete v0/v1 Solana transaction forensics summary including static keys,
/// Address Lookup Table (ALT) loaded addresses, SOL deltas, SPL ATA owner mapping,
/// ATA rent creation funding, and `CloseAccount` rent sweep destinations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedTransactionV1 {
    pub signature: String,
    pub slot: u64,
    pub block_time: Option<i64>,
    pub version: String,
    pub succeeded: bool,
    pub fee_lamports: u64,
    pub compute_units_consumed: Option<u64>,
    pub fee_payer: Option<String>,
    pub static_accounts: Vec<String>,
    pub loaded_writable: Vec<String>,
    pub loaded_readonly: Vec<String>,
    pub program_ids: Vec<String>,
    /// Account pubkey -> signed lamport delta (`post - pre`).
    pub sol_balance_deltas: Vec<(String, i128)>,
    pub token_activities: Vec<TokenAccountActivity>,
    pub ata_creations: Vec<AtaCreationEvent>,
    pub closed_accounts: Vec<CloseAccountEvent>,
}

impl ParsedTransactionV1 {
    /// Returns every unique account key touched (static + ALT writable/readonly + resolved SPL ATA owners).
    pub fn all_involved_wallets(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for addr in self
            .static_accounts
            .iter()
            .chain(self.loaded_writable.iter())
            .chain(self.loaded_readonly.iter())
            .chain(self.token_activities.iter().map(|t| &t.owner))
            .chain(self.ata_creations.iter().flat_map(|a| [&a.funding_payer, &a.owner]))
            .chain(self.closed_accounts.iter().flat_map(|c| [&c.closed_account, &c.destination]))
        {
            if seen.insert(addr.clone()) {
                out.push(addr.clone());
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulateTxResult {
    pub err: Option<Value>,
    pub units_consumed: Option<u64>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RpcError {
    #[error("HTTP or transport failure calling Solana RPC: {0}")]
    Transport(String),
    #[error("Solana RPC error {code}: {message}")]
    JsonRpc { code: i64, message: String },
    #[error("Unexpected RPC response format: {0}")]
    ParseError(String),
    #[error("All configured RPC endpoints failed: {0}")]
    PoolExhausted(String),
}

#[async_trait]
pub trait SolanaClusterRpc: Send + Sync {
    async fn get_signatures_for_address(
        &self,
        address: &str,
        limit: usize,
    ) -> Result<Vec<SigInfo>, RpcError>;

    async fn get_transaction_v1(&self, signature: &str) -> Result<ParsedTransactionV1, RpcError>;

    async fn get_account_info_base64(&self, address: &str) -> Result<Option<Vec<u8>>, RpcError>;

    async fn get_multiple_accounts_exists(&self, addresses: &[String]) -> Result<Vec<bool>, RpcError> {
        let mut out = Vec::with_capacity(addresses.len());
        for addr in addresses {
            out.push(self.get_account_info_base64(addr).await?.is_some());
        }
        Ok(out)
    }

    async fn get_multiple_accounts_owned_by(
        &self,
        addresses: &[String],
        _expected_owner: &str,
    ) -> Result<Vec<bool>, RpcError> {
        self.get_multiple_accounts_exists(addresses).await
    }

    async fn simulate_transaction_base64(
        &self,
        tx_base64: &str,
    ) -> Result<SimulateTxResult, RpcError>;

    async fn get_latest_blockhash(&self) -> Result<(String, u64), RpcError>;

    async fn get_signatures_for_address_before(
        &self,
        address: &str,
        limit: usize,
        _before: Option<&str>,
    ) -> Result<Vec<SigInfo>, RpcError> {
        self.get_signatures_for_address(address, limit).await
    }

    async fn get_sol_and_usdc_balances(&self, _address: &str) -> Result<(u64, u64), RpcError> {
        Ok((0, 0))
    }
}

#[derive(Debug, Clone)]
pub struct SolanaRpcConfig {
    pub endpoints: Vec<String>,
    pub request_timeout_secs: u64,
    pub max_retries_per_endpoint: usize,
}

impl SolanaRpcConfig {
    pub fn new(primary_url: impl Into<String>, fallback_url: Option<String>) -> Self {
        let mut endpoints = vec![primary_url.into()];
        if let Some(fb) = fallback_url {
            let trimmed = fb.trim().to_string();
            if !trimmed.is_empty() {
                endpoints.push(trimmed);
            }
        }
        Self {
            endpoints,
            request_timeout_secs: 15,
            max_retries_per_endpoint: 2,
        }
    }
}

/// Multi-endpoint Solana JSON-RPC v1 pool with exponential backoff and failover.
/// Always serializes `"maxSupportedTransactionVersion": 1` for transaction reads.
#[derive(Clone)]
pub struct HttpSolanaRpcPool {
    client: reqwest::Client,
    config: SolanaRpcConfig,
}

impl HttpSolanaRpcPool {
    pub fn new(config: SolanaRpcConfig) -> Result<Self, RpcError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.request_timeout_secs))
            .user_agent("janus-backend/0.1")
            .build()
            .map_err(|e| RpcError::Transport(e.to_string()))?;
        Ok(Self { client, config })
    }

    pub fn build_get_tx_payload(signature: &str) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getTransaction",
            "params": [
                signature,
                {
                    "encoding": "jsonParsed",
                    "maxSupportedTransactionVersion": 1,
                    "commitment": "confirmed"
                }
            ]
        })
    }

    pub fn build_get_account_info_payload(address: &str) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getAccountInfo",
            "params": [
                address,
                {
                    "encoding": "base64",
                    "commitment": "confirmed"
                }
            ]
        })
    }

    async fn call_with_failover(&self, payload: &Value) -> Result<Value, RpcError> {
        if self.config.endpoints.is_empty() {
            return Err(RpcError::PoolExhausted("no RPC endpoints configured".into()));
        }

        let mut last_err = String::new();
        for endpoint in &self.config.endpoints {
            for attempt in 0..=self.config.max_retries_per_endpoint {
                let res = self.client.post(endpoint).json(payload).send().await;
                match res {
                    Ok(resp) => {
                        let status = resp.status();
                        if status.as_u16() == 429 || status.is_server_error() {
                            last_err = format!("HTTP {status} from RPC");
                            if attempt < self.config.max_retries_per_endpoint {
                                tokio::time::sleep(Duration::from_millis(200 * (1 << attempt))).await;
                                continue;
                            }
                            break;
                        }
                        let body: Value = resp
                            .json()
                            .await
                            .map_err(|e| RpcError::ParseError(e.to_string()))?;
                        if let Some(err_obj) = body.get("error").filter(|v| !v.is_null()) {
                            let code = err_obj.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
                            let msg = err_obj
                                .get("message")
                                .and_then(|m| m.as_str())
                                .unwrap_or("unknown rpc error")
                                .to_string();
                            let msg_lc = msg.to_ascii_lowercase();
                            let transient_jsonrpc = matches!(code, -32005 | -32016 | -32429 | -32009)
                                || msg_lc.contains("429")
                                || msg_lc.contains("rate limit")
                                || msg_lc.contains("too many requests");
                            if transient_jsonrpc {
                                last_err = format!("JSON-RPC {code}: {msg}");
                                if attempt < self.config.max_retries_per_endpoint {
                                    tokio::time::sleep(Duration::from_millis(200 * (1 << attempt))).await;
                                    continue;
                                }
                                break;
                            }
                            return Err(RpcError::JsonRpc { code, message: msg });
                        }
                        return Ok(body.get("result").cloned().unwrap_or(Value::Null));
                    }
                    Err(e) => {
                        last_err = e.to_string();
                        if attempt < self.config.max_retries_per_endpoint {
                            tokio::time::sleep(Duration::from_millis(200 * (1 << attempt))).await;
                            continue;
                        }
                    }
                }
            }
        }

        Err(RpcError::PoolExhausted(last_err))
    }
}

#[async_trait]
impl SolanaClusterRpc for HttpSolanaRpcPool {
    async fn get_signatures_for_address(
        &self,
        address: &str,
        limit: usize,
    ) -> Result<Vec<SigInfo>, RpcError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getSignaturesForAddress",
            "params": [
                address,
                { "limit": limit, "commitment": "confirmed" }
            ]
        });
        let result = self.call_with_failover(&payload).await?;
        let arr = result
            .as_array()
            .ok_or_else(|| RpcError::ParseError("expected array from getSignaturesForAddress".into()))?;
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(sig) = item.get("signature").and_then(|s| s.as_str()) else {
                continue;
            };
            out.push(SigInfo {
                signature: sig.to_string(),
                slot: item.get("slot").and_then(|s| s.as_u64()).unwrap_or(0),
                block_time: item.get("blockTime").and_then(|t| t.as_i64()),
                err: item.get("err").filter(|v| !v.is_null()).cloned(),
            });
        }
        Ok(out)
    }

    async fn get_transaction_v1(&self, signature: &str) -> Result<ParsedTransactionV1, RpcError> {
        let payload = Self::build_get_tx_payload(signature);
        let result = self.call_with_failover(&payload).await?;
        if result.is_null() {
            return Err(RpcError::ParseError(format!("transaction {signature} not found")));
        }
        parse_transaction_v1(signature, &result)
    }

    async fn get_account_info_base64(&self, address: &str) -> Result<Option<Vec<u8>>, RpcError> {
        let payload = Self::build_get_account_info_payload(address);
        let result = self.call_with_failover(&payload).await?;
        let Some(val) = result.get("value").filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        let b64 = val
            .get("data")
            .and_then(|d| d.as_array())
            .and_then(|a| a.first())
            .and_then(|s| s.as_str())
            .ok_or_else(|| RpcError::ParseError("missing base64 account data".into()))?;
        let bytes = B64
            .decode(b64)
            .map_err(|e| RpcError::ParseError(format!("base64 decode error: {e}")))?;
        Ok(Some(bytes))
    }

    async fn get_multiple_accounts_exists(&self, addresses: &[String]) -> Result<Vec<bool>, RpcError> {
        let arr = fetch_multiple_accounts_values(self, addresses).await?;
        Ok(arr.iter().map(|v| !v.is_null()).collect())
    }

    async fn get_multiple_accounts_owned_by(
        &self,
        addresses: &[String],
        expected_owner: &str,
    ) -> Result<Vec<bool>, RpcError> {
        let arr = fetch_multiple_accounts_values(self, addresses).await?;
        Ok(arr
            .iter()
            .map(|v| v.get("owner").and_then(|o| o.as_str()) == Some(expected_owner))
            .collect())
    }

    async fn simulate_transaction_base64(
        &self,
        tx_base64: &str,
    ) -> Result<SimulateTxResult, RpcError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "simulateTransaction",
            "params": [
                tx_base64,
                {
                    "encoding": "base64",
                    "sigVerify": false,
                    "replaceRecentBlockhash": true,
                    "commitment": "confirmed"
                }
            ]
        });
        let result = self.call_with_failover(&payload).await?;
        let val = result
            .get("value")
            .ok_or_else(|| RpcError::ParseError("missing value in simulateTransaction".into()))?;
        let logs = val
            .get("logs")
            .and_then(|l| l.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        Ok(SimulateTxResult {
            err: val.get("err").filter(|e| !e.is_null()).cloned(),
            units_consumed: val.get("unitsConsumed").and_then(|u| u.as_u64()),
            logs,
        })
    }

    async fn get_latest_blockhash(&self) -> Result<(String, u64), RpcError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getLatestBlockhash",
            "params": [{ "commitment": "confirmed" }]
        });
        let result = self.call_with_failover(&payload).await?;
        let val = result
            .get("value")
            .ok_or_else(|| RpcError::ParseError("missing value in getLatestBlockhash".into()))?;
        let blockhash = val
            .get("blockhash")
            .and_then(|b| b.as_str())
            .ok_or_else(|| RpcError::ParseError("missing blockhash".into()))?
            .to_string();
        let last_valid = val
            .get("lastValidBlockHeight")
            .and_then(|h| h.as_u64())
            .unwrap_or(0);
        Ok((blockhash, last_valid))
    }

    async fn get_signatures_for_address_before(
        &self,
        address: &str,
        limit: usize,
        before: Option<&str>,
    ) -> Result<Vec<SigInfo>, RpcError> {
        let mut opts = json!({ "limit": limit, "commitment": "confirmed" });
        if let Some(sig) = before {
            opts["before"] = json!(sig);
        }
        let payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getSignaturesForAddress",
            "params": [address, opts]
        });
        let result = self.call_with_failover(&payload).await?;
        let arr = result
            .as_array()
            .ok_or_else(|| RpcError::ParseError("expected array from getSignaturesForAddress".into()))?;
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(sig) = item.get("signature").and_then(|s| s.as_str()) else {
                continue;
            };
            out.push(SigInfo {
                signature: sig.to_string(),
                slot: item.get("slot").and_then(|s| s.as_u64()).unwrap_or(0),
                block_time: item.get("blockTime").and_then(|t| t.as_i64()),
                err: item.get("err").filter(|v| !v.is_null()).cloned(),
            });
        }
        Ok(out)
    }

    async fn get_sol_and_usdc_balances(&self, address: &str) -> Result<(u64, u64), RpcError> {
        let owner = janus_core::SolanaPubkey::parse(address)
            .map_err(|_| RpcError::ParseError(format!("invalid wallet pubkey '{address}'")))?;
        let usdc_mint = janus_core::SolanaPubkey::parse("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v")
            .map_err(|e| RpcError::ParseError(e.to_string()))?;
        let tok_prog = janus_core::SolanaPubkey::parse(TOKEN_PROGRAM_ID)
            .map_err(|e| RpcError::ParseError(e.to_string()))?;
        let (usdc_ata, _) = crate::derive_ata(&owner, &usdc_mint, &tok_prog)
            .map_err(|e| RpcError::ParseError(e.to_string()))?;

        let sol_payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getBalance",
            "params": [address, { "commitment": "confirmed" }]
        });
        let usdc_payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getTokenAccountBalance",
            "params": [usdc_ata.as_str(), { "commitment": "confirmed" }]
        });

        let (sol_res, usdc_res) = tokio::join!(
            self.call_with_failover(&sol_payload),
            self.call_with_failover(&usdc_payload),
        );
        let sol_lamports = sol_res?
            .get("value")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let usdc_micro = match usdc_res {
            Ok(v) => v
                .get("value")
                .and_then(|val| val.get("amount"))
                .and_then(|a| a.as_str())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0),
            Err(_) => 0,
        };
        Ok((sol_lamports, usdc_micro))
    }
}

async fn fetch_multiple_accounts_values(
    pool: &HttpSolanaRpcPool,
    addresses: &[String],
) -> Result<Vec<Value>, RpcError> {
    if addresses.is_empty() {
        return Ok(vec![]);
    }
    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "getMultipleAccounts",
        "params": [
            addresses,
            { "encoding": "base64", "commitment": "confirmed" }
        ]
    });
    let result = pool.call_with_failover(&payload).await?;
    let arr = result
        .get("value")
        .and_then(|v| v.as_array())
        .ok_or_else(|| RpcError::ParseError("missing getMultipleAccounts value array".into()))?;
    if arr.len() != addresses.len() {
        return Err(RpcError::ParseError(format!(
            "getMultipleAccounts returned {} entries for {} addresses",
            arr.len(),
            addresses.len()
        )));
    }
    Ok(arr.clone())
}

fn extract_pubkeys(arr: Option<&Vec<Value>>) -> Vec<String> {
    let Some(items) = arr else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            v.as_str()
                .map(String::from)
                .or_else(|| v.get("pubkey").and_then(|p| p.as_str()).map(String::from))
        })
        .collect()
}

fn collect_token_balances(arr: Option<&Vec<Value>>) -> HashMap<(u64, String), (String, String, u128)> {
    let mut map = HashMap::new();
    let Some(items) = arr else {
        return map;
    };
    for item in items {
        let Some(idx) = item.get("accountIndex").and_then(|v| v.as_u64()) else {
            continue;
        };
        let mint = item
            .get("mint")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let owner = item
            .get("owner")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let amount_str = item
            .get("uiTokenAmount")
            .and_then(|u| u.get("amount"))
            .and_then(|a| a.as_str())
            .unwrap_or("0");
        let raw_amount = amount_str.parse::<u128>().unwrap_or(0);
        if !owner.is_empty() && !mint.is_empty() {
            map.insert((idx, mint.clone()), (owner, mint, raw_amount));
        }
    }
    map
}

fn inspect_instruction_for_leaks(
    ix: &Value,
    ata_creations: &mut Vec<AtaCreationEvent>,
    closed_accounts: &mut Vec<CloseAccountEvent>,
    program_ids: &mut HashSet<String>,
) {
    if let Some(pid) = ix.get("programId").and_then(|v| v.as_str()) {
        program_ids.insert(pid.to_string());
    }
    let Some(parsed) = ix.get("parsed").filter(|v| v.is_object()) else {
        return;
    };
    let ix_type = parsed.get("type").and_then(|t| t.as_str()).unwrap_or("");
    let info = parsed.get("info").unwrap_or(&Value::Null);

    match ix_type {
        "create" | "createIdempotent" => {
            let source = info.get("source").and_then(|v| v.as_str());
            let account = info.get("account").and_then(|v| v.as_str());
            let wallet = info.get("wallet").and_then(|v| v.as_str());
            let mint = info.get("mint").and_then(|v| v.as_str()).map(String::from);
            if let (Some(funding_payer), Some(new_ata), Some(owner)) = (source, account, wallet) {
                ata_creations.push(AtaCreationEvent {
                    funding_payer: funding_payer.to_string(),
                    new_ata: new_ata.to_string(),
                    owner: owner.to_string(),
                    mint,
                });
            }
        }
        "closeAccount" => {
            let closed = info.get("account").and_then(|v| v.as_str());
            let dest = info.get("destination").and_then(|v| v.as_str());
            let auth = info
                .get("owner")
                .or_else(|| info.get("authority"))
                .and_then(|v| v.as_str())
                .map(String::from);
            if let (Some(closed_account), Some(destination)) = (closed, dest) {
                closed_accounts.push(CloseAccountEvent {
                    closed_account: closed_account.to_string(),
                    destination: destination.to_string(),
                    authority: auth,
                });
            }
        }
        _ => {}
    }
}

/// Parses a `getTransaction(..., { encoding: "jsonParsed", maxSupportedTransactionVersion: 1 })`
/// result object into full v0/v1 forensic metadata.
pub fn parse_transaction_v1(signature: &str, result: &Value) -> Result<ParsedTransactionV1, RpcError> {
    let slot = result.get("slot").and_then(|v| v.as_u64()).unwrap_or(0);
    let block_time = result.get("blockTime").and_then(|v| v.as_i64());
    let version = match result.get("version") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => "legacy".to_string(),
    };

    let meta = result
        .get("meta")
        .ok_or_else(|| RpcError::ParseError("missing meta in transaction".into()))?;
    let succeeded = meta.get("err").map(|v| v.is_null()).unwrap_or(true);
    let fee_lamports = meta.get("fee").and_then(|v| v.as_u64()).unwrap_or(0);
    let compute_units_consumed = meta.get("computeUnitsConsumed").and_then(|v| v.as_u64());

    let message = result
        .get("transaction")
        .and_then(|t| t.get("message"))
        .ok_or_else(|| RpcError::ParseError("missing transaction.message".into()))?;

    let static_accounts = extract_pubkeys(message.get("accountKeys").and_then(|v| v.as_array()));
    let fee_payer = static_accounts.first().cloned();

    let loaded = meta.get("loadedAddresses").unwrap_or(&Value::Null);
    let loaded_writable = extract_pubkeys(loaded.get("writable").and_then(|v| v.as_array()));
    let loaded_readonly = extract_pubkeys(loaded.get("readonly").and_then(|v| v.as_array()));

    let mut full_keys = static_accounts.clone();
    full_keys.extend(loaded_writable.iter().cloned());
    full_keys.extend(loaded_readonly.iter().cloned());

    // SOL balance deltas across all resolved account indices.
    let pre_bals = meta.get("preBalances").and_then(|v| v.as_array());
    let post_bals = meta.get("postBalances").and_then(|v| v.as_array());
    let mut sol_balance_deltas = Vec::new();
    if let (Some(pre), Some(post)) = (pre_bals, post_bals) {
        for (i, addr) in full_keys.iter().enumerate() {
            if let (Some(p0), Some(p1)) = (
                pre.get(i).and_then(|v| v.as_u64()),
                post.get(i).and_then(|v| v.as_u64()),
            ) {
                let delta = p1 as i128 - p0 as i128;
                if delta != 0 {
                    sol_balance_deltas.push((addr.clone(), delta));
                }
            }
        }
    }

    // SPL Token pre/post balances + owner mapping.
    let pre_tok = collect_token_balances(meta.get("preTokenBalances").and_then(|v| v.as_array()));
    let post_tok = collect_token_balances(meta.get("postTokenBalances").and_then(|v| v.as_array()));
    let mut seen_tok_keys: HashSet<(u64, String)> = pre_tok.keys().cloned().collect();
    seen_tok_keys.extend(post_tok.keys().cloned());

    let mut token_activities = Vec::new();
    for (acct_idx, mint) in seen_tok_keys {
        let token_account = full_keys
            .get(acct_idx as usize)
            .cloned()
            .unwrap_or_else(|| format!("index:{acct_idx}"));
        let pre_entry = pre_tok.get(&(acct_idx, mint.clone()));
        let post_entry = post_tok.get(&(acct_idx, mint.clone()));
        let owner = post_entry
            .or(pre_entry)
            .map(|e| e.0.clone())
            .unwrap_or_default();
        let pre_raw_amount = pre_entry.map(|e| e.2).unwrap_or(0);
        let post_raw_amount = post_entry.map(|e| e.2).unwrap_or(0);
        token_activities.push(TokenAccountActivity {
            token_account,
            owner,
            mint,
            pre_raw_amount,
            post_raw_amount,
        });
    }

    // Collect programs, ATA creations, and CloseAccount rent sweeps from outer + inner instructions.
    let mut program_ids = HashSet::new();
    let mut ata_creations = Vec::new();
    let mut closed_accounts = Vec::new();

    if let Some(ixs) = message.get("instructions").and_then(|v| v.as_array()) {
        for ix in ixs {
            inspect_instruction_for_leaks(
                ix,
                &mut ata_creations,
                &mut closed_accounts,
                &mut program_ids,
            );
        }
    }
    if let Some(inner_groups) = meta.get("innerInstructions").and_then(|v| v.as_array()) {
        for grp in inner_groups {
            if let Some(ixs) = grp.get("instructions").and_then(|v| v.as_array()) {
                for ix in ixs {
                    inspect_instruction_for_leaks(
                        ix,
                        &mut ata_creations,
                        &mut closed_accounts,
                        &mut program_ids,
                    );
                }
            }
        }
    }

    let mut sorted_programs: Vec<String> = program_ids.into_iter().collect();
    sorted_programs.sort();

    Ok(ParsedTransactionV1 {
        signature: signature.to_string(),
        slot,
        block_time,
        version,
        succeeded,
        fee_lamports,
        compute_units_consumed,
        fee_payer,
        static_accounts,
        loaded_writable,
        loaded_readonly,
        program_ids: sorted_programs,
        sol_balance_deltas,
        token_activities,
        ata_creations,
        closed_accounts,
    })
}
