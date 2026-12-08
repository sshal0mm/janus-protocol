//! Phoenix order execution support: a warm Solana transaction context (recent blockhash and a
//! priority fee) plus thin proxies and native instruction builders for Phoenix Perpetuals.
//!
//! The browser compiles and signs every transaction with the Shield key; this server never holds a
//! key. Building through here keeps the user's IP away from Phoenix and means placing an order
//! never waits on `getLatestBlockhash` or a fee estimate.

use crate::phoenix::{PhoenixHub, PHOENIX_API};
use janus_core::SolanaPubkey;
use janus_solana::{derive_ata, find_program_address};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Phoenix Eternal program (from the register instructions Phoenix builds).
pub const PHOENIX_PROGRAM: &str = "EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih";
pub const PHOENIX_LOG_AUTHORITY: &str = "GdxfTLSsdSY37G6fZoYtdGDSfgFnbT2EmRpuePZxWShS";
pub const EMBER_PROGRAM: &str = "EMBERpYNE6ehWmXymZZS2skiFmCa9V5dp14e1iduM5qy";
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
pub const SYSTEM_PROGRAM: &str = "11111111111111111111111111111111";
pub const TOKEN_PROGRAM: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
pub const ATA_PROGRAM: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";

/// Ember wrap/unwrap discriminators & Phoenix DepositFunds/WithdrawFunds discriminators
/// verified directly against `@ellipsis-labs/rise`.
const EMBER_WRAP_DISC: [u8; 8] = [0xf2, 0x23, 0xc6, 0x89, 0x52, 0xe1, 0xf2, 0xb6];
const EMBER_UNWRAP_DISC: [u8; 8] = [0xb7, 0x12, 0x46, 0x9c, 0x94, 0x6d, 0xa1, 0x22];
const PHOENIX_DEPOSIT_DISC: [u8; 8] = [0xca, 0x27, 0x34, 0xd3, 0x35, 0x14, 0xfa, 0x58];
const PHOENIX_WITHDRAW_DISC: [u8; 8] = [0xf1, 0x24, 0x1d, 0x6f, 0xd0, 0x1f, 0x68, 0xd9];

/// Priority fee bounds, micro-lamports per compute unit.
pub const FEE_FLOOR: u64 = 10_000;
pub const FEE_CAP: u64 = 250_000;
/// Compute unit limits per transaction kind.
pub const CU_REGISTER: u32 = 220_000;
pub const CU_DEPOSIT: u32 = 250_000;
pub const CU_WITHDRAW: u32 = 550_000;
pub const CU_ORDER: u32 = 450_000;
/// Order that also moves collateral in and/or attaches TP/SL.
pub const CU_ORDER_FULL: u32 = 1_000_000;
/// Every Phoenix trader registered through Janus gets this many position slots.
pub const MAX_POSITIONS: u32 = 32;

#[derive(Clone, Debug)]
pub struct PhoenixExchangeKeys {
    pub global_config: String,
    pub canonical_mint: String,
    pub global_vault: String,
    pub perp_asset_map: String,
    pub global_trader_index_0: String,
    pub active_trader_buffer_0: String,
    pub withdraw_queue: String,
}

impl Default for PhoenixExchangeKeys {
    fn default() -> Self {
        Self {
            global_config: "2zskx2iyCvb6Stg7RBZkt1f6MrF4dpYtMG3yMvKwqtUZ".into(),
            canonical_mint: "PhUsd11YkbjSaWjFncfAAmatntsjx3MgDR9B6g1ks3A".into(),
            global_vault: "csZXgw2G58hbiWc9ndxaxrQVYVvqdXgQzYLuznEzHJu".into(),
            perp_asset_map: "2nHGAaEw3D5dd4hVueaUNoygkQFmoeKqRQWnSPqSMFUC".into(),
            global_trader_index_0: "HCrPXLByGqRh2szQi3gj7oRdRVBNi1gccAyn4CQCT3HK".into(),
            active_trader_buffer_0: "2U32rSzzrQS3eVmGHsnbw5kcqKF3wQXpHGd3hMq5YJok".into(),
            withdraw_queue: "3c3NTwpg7yW91FxijkHBXwVH1xUifun3Z8TC5eW5Si3K".into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("{0}")]
    Bad(String),
    #[error("Phoenix: {0}")]
    Phoenix(String),
    #[error("Solana RPC: {0}")]
    Rpc(String),
}

#[derive(Clone, Debug)]
struct Blockhash {
    hash: String,
    last_valid: u64,
    at: Instant,
}

pub struct ExecHub {
    http: Client,
    rpc_url: Option<String>,
    blockhash: RwLock<Option<Blockhash>>,
    fee: RwLock<Option<(u64, Instant)>>,
    exchange_keys: RwLock<Option<(PhoenixExchangeKeys, Instant)>>,
    flight_builder: Option<String>,
    flight_collector: Option<String>,
}

/// Percentile (0..=100) of a list, nearest-rank.
pub fn percentile(mut v: Vec<u64>, p: u64) -> Option<u64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let rank = ((p as f64 / 100.0) * v.len() as f64).ceil() as usize;
    Some(v[rank.clamp(1, v.len()) - 1])
}

pub fn clamp_fee(f: u64) -> u64 {
    f.clamp(FEE_FLOOR, FEE_CAP)
}

fn ix_key(pubkey: impl Into<String>, is_signer: bool, is_writable: bool) -> Value {
    json!({
        "pubkey": pubkey.into(),
        "isSigner": is_signer,
        "isWritable": is_writable,
    })
}

fn ix_json(program_id: &str, keys: Vec<Value>, data: &[u8]) -> Value {
    json!({
        "programId": program_id,
        "keys": keys,
        "data": data,
    })
}

fn derive_deposit_accounts(
    authority: &str,
    keys: &PhoenixExchangeKeys,
) -> Result<(String, String, String, String, String), ExecError> {
    let auth_pk = SolanaPubkey::parse(authority).map_err(|_| ExecError::Bad("invalid public key".into()))?;
    let tok_pk = SolanaPubkey::parse(TOKEN_PROGRAM).map_err(|e| ExecError::Bad(e.to_string()))?;
    let usdc_pk = SolanaPubkey::parse(USDC_MINT).map_err(|e| ExecError::Bad(e.to_string()))?;
    let canonical_pk =
        SolanaPubkey::parse(&keys.canonical_mint).map_err(|e| ExecError::Bad(e.to_string()))?;
    let phx_pk = SolanaPubkey::parse(PHOENIX_PROGRAM).map_err(|e| ExecError::Bad(e.to_string()))?;
    let ember_pk = SolanaPubkey::parse(EMBER_PROGRAM).map_err(|e| ExecError::Bad(e.to_string()))?;

    let (usdc_ata, _) = derive_ata(&auth_pk, &usdc_pk, &tok_pk).map_err(|e| ExecError::Bad(e.to_string()))?;
    let (phusd_ata, _) =
        derive_ata(&auth_pk, &canonical_pk, &tok_pk).map_err(|e| ExecError::Bad(e.to_string()))?;
    let (trader_subaccount_0, _) = find_program_address(
        &[b"trader", auth_pk.as_bytes(), &[0u8], &[0u8]],
        phx_pk.as_bytes(),
    )
    .map_err(|e| ExecError::Bad(e.to_string()))?;
    let (ember_state, _) = find_program_address(&[phx_pk.as_bytes(), b"state"], ember_pk.as_bytes())
        .map_err(|e| ExecError::Bad(e.to_string()))?;
    let (ember_vault, _) = find_program_address(&[phx_pk.as_bytes(), b"vault"], ember_pk.as_bytes())
        .map_err(|e| ExecError::Bad(e.to_string()))?;

    Ok((
        usdc_ata.to_string(),
        phusd_ata.to_string(),
        trader_subaccount_0.to_string(),
        ember_state.to_string(),
        ember_vault.to_string(),
    ))
}

/// Pure builder for wrapping Shield USDC -> phUSD via Ember and depositing into Phoenix trader subaccount 0.
pub fn build_deposit_instructions(
    authority: &str,
    amount_micro: u64,
    keys: &PhoenixExchangeKeys,
) -> Result<Vec<Value>, ExecError> {
    if amount_micro == 0 {
        return Err(ExecError::Bad("deposit amount must be positive".into()));
    }
    let (usdc_ata, phusd_ata, trader_subaccount_0, ember_state, ember_vault) =
        derive_deposit_accounts(authority, keys)?;
    let amt = amount_micro.to_le_bytes();

    let ix_create_phusd_ata = ix_json(
        ATA_PROGRAM,
        vec![
            ix_key(authority, true, true),
            ix_key(&phusd_ata, false, true),
            ix_key(authority, false, false),
            ix_key(&keys.canonical_mint, false, false),
            ix_key(SYSTEM_PROGRAM, false, false),
            ix_key(TOKEN_PROGRAM, false, false),
        ],
        &[1u8],
    );

    let mut wrap_data = Vec::with_capacity(16);
    wrap_data.extend_from_slice(&EMBER_WRAP_DISC);
    wrap_data.extend_from_slice(&amt);
    let ix_ember_wrap = ix_json(
        EMBER_PROGRAM,
        vec![
            ix_key(authority, true, false),
            ix_key(&ember_state, false, false),
            ix_key(USDC_MINT, false, false),
            ix_key(&keys.canonical_mint, false, true),
            ix_key(&usdc_ata, false, true),
            ix_key(&phusd_ata, false, true),
            ix_key(&ember_vault, false, true),
            ix_key(TOKEN_PROGRAM, false, false),
        ],
        &wrap_data,
    );

    let mut dep_data = Vec::with_capacity(16);
    dep_data.extend_from_slice(&PHOENIX_DEPOSIT_DISC);
    dep_data.extend_from_slice(&amt);
    let ix_phoenix_deposit = ix_json(
        PHOENIX_PROGRAM,
        vec![
            ix_key(PHOENIX_PROGRAM, false, false),
            ix_key(PHOENIX_LOG_AUTHORITY, false, false),
            ix_key(&keys.global_config, false, true),
            ix_key(authority, true, false),
            ix_key(&phusd_ata, false, true),
            ix_key(&trader_subaccount_0, false, true),
            ix_key(&keys.global_vault, false, true),
            ix_key(TOKEN_PROGRAM, false, false),
            ix_key(&keys.global_trader_index_0, false, true),
            ix_key(&keys.active_trader_buffer_0, false, true),
        ],
        &dep_data,
    );

    Ok(vec![ix_create_phusd_ata, ix_ember_wrap, ix_phoenix_deposit])
}

/// Pure builder for withdrawing Phoenix subaccount 0 collateral -> phUSD -> Shield USDC via Ember.
pub fn build_withdraw_instructions(
    authority: &str,
    amount_micro: u64,
    keys: &PhoenixExchangeKeys,
) -> Result<Vec<Value>, ExecError> {
    if amount_micro == 0 {
        return Err(ExecError::Bad("withdraw amount must be positive".into()));
    }
    let (usdc_ata, phusd_ata, trader_subaccount_0, ember_state, ember_vault) =
        derive_deposit_accounts(authority, keys)?;
    let amt = amount_micro.to_le_bytes();

    let ix_create_phusd_ata = ix_json(
        ATA_PROGRAM,
        vec![
            ix_key(authority, true, true),
            ix_key(&phusd_ata, false, true),
            ix_key(authority, false, false),
            ix_key(&keys.canonical_mint, false, false),
            ix_key(SYSTEM_PROGRAM, false, false),
            ix_key(TOKEN_PROGRAM, false, false),
        ],
        &[1u8],
    );

    let mut approve_data = Vec::with_capacity(9);
    approve_data.push(4u8); // SPL Token Approve
    approve_data.extend_from_slice(&amt);
    let ix_approve = ix_json(
        TOKEN_PROGRAM,
        vec![
            ix_key(&phusd_ata, false, true),
            ix_key(&ember_state, false, false),
            ix_key(authority, true, false),
        ],
        &approve_data,
    );

    let ix_create_usdc_ata = ix_json(
        ATA_PROGRAM,
        vec![
            ix_key(authority, true, true),
            ix_key(&usdc_ata, false, true),
            ix_key(authority, false, false),
            ix_key(USDC_MINT, false, false),
            ix_key(SYSTEM_PROGRAM, false, false),
            ix_key(TOKEN_PROGRAM, false, false),
        ],
        &[1u8],
    );

    let mut wd_data = Vec::with_capacity(16);
    wd_data.extend_from_slice(&PHOENIX_WITHDRAW_DISC);
    wd_data.extend_from_slice(&amt);
    let ix_phoenix_withdraw = ix_json(
        PHOENIX_PROGRAM,
        vec![
            ix_key(PHOENIX_PROGRAM, false, false),
            ix_key(PHOENIX_LOG_AUTHORITY, false, false),
            ix_key(&keys.global_config, false, true),
            ix_key(authority, true, false),
            ix_key(&trader_subaccount_0, false, true),
            ix_key(&keys.perp_asset_map, false, true),
            ix_key(&keys.global_vault, false, true),
            ix_key(&phusd_ata, false, true),
            ix_key(TOKEN_PROGRAM, false, false),
            ix_key(&keys.global_trader_index_0, false, true),
            ix_key(&keys.active_trader_buffer_0, false, true),
            ix_key(&keys.withdraw_queue, false, true),
        ],
        &wd_data,
    );

    let mut unwrap_data = Vec::with_capacity(17);
    unwrap_data.extend_from_slice(&EMBER_UNWRAP_DISC);
    unwrap_data.push(1u8); // instant unwrap mode matching @ellipsis-labs/rise
    unwrap_data.extend_from_slice(&amt);
    let ix_ember_unwrap = ix_json(
        EMBER_PROGRAM,
        vec![
            ix_key(authority, true, false),
            ix_key(&ember_state, false, false),
            ix_key(USDC_MINT, false, false),
            ix_key(&keys.canonical_mint, false, true),
            ix_key(&usdc_ata, false, true),
            ix_key(&phusd_ata, false, true),
            ix_key(&ember_vault, false, true),
            ix_key(TOKEN_PROGRAM, false, false),
        ],
        &unwrap_data,
    );

    Ok(vec![
        ix_create_phusd_ata,
        ix_approve,
        ix_create_usdc_ata,
        ix_phoenix_withdraw,
        ix_ember_unwrap,
    ])
}

fn parse_ui_usd(v: &Value) -> Option<f64> {
    v["ui"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            v["value"].as_f64().map(|val| {
                let dec = v["decimals"].as_i64().unwrap_or(6) as i32;
                val / 10f64.powi(dec)
            })
        })
}

fn parse_micro_usd(v: &Value) -> f64 {
    let raw = v
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| v.as_f64())
        .unwrap_or(0.0);
    raw / 1_000_000.0
}

/// Normalizes Phoenix `snapshot.subaccounts[].positions[]` using per-market lot decimals & mark prices.
pub fn parse_trader_snapshot(
    snapshot: &Value,
    market_meta: &HashMap<String, (u32, Option<f64>, Option<String>)>,
) -> (f64, f64, Vec<Value>) {
    let mut cross_collateral_usd = 0.0_f64;
    let mut total_collateral_usd = 0.0_f64;
    let mut positions = Vec::new();

    for sub in snapshot["subaccounts"].as_array().into_iter().flatten() {
        let sub_idx = sub["subaccountIndex"].as_u64().unwrap_or(0);
        let effective_coll = parse_ui_usd(&sub["margin"]["effectiveCollateral"])
            .unwrap_or_else(|| parse_micro_usd(&sub["collateral"]));
        let withdrawable_coll = parse_ui_usd(&sub["margin"]["withdrawableQuoteCollateral"])
            .unwrap_or(effective_coll);
        if sub_idx == 0 {
            cross_collateral_usd += withdrawable_coll;
        }
        total_collateral_usd += effective_coll;

        for p in sub["positions"].as_array().into_iter().flatten() {
            let base_lots = p["basePositionLots"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
                .or_else(|| p["basePositionLots"].as_i64())
                .unwrap_or(0);
            if base_lots == 0 {
                continue;
            }
            let symbol = p["symbol"].as_str().unwrap_or("").to_string();
            let (decimals, mark_price_usd, logo) = market_meta
                .get(&symbol)
                .cloned()
                .unwrap_or((2, None, None));
            let size_base = (base_lots.unsigned_abs() as f64) / 10f64.powi(decimals as i32);
            let side = if base_lots > 0 { "long" } else { "short" };
            let entry_price_usd = p["entryPriceUsd"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| p["entryPriceUsd"].as_f64());
            let notional_usd = mark_price_usd.map(|m| m * size_base);
            let unrealized_pnl_usd = match (entry_price_usd, mark_price_usd) {
                (Some(entry), Some(mark)) => {
                    let dir = if base_lots > 0 { 1.0 } else { -1.0 };
                    Some(dir * size_base * (mark - entry))
                }
                _ => None,
            };
            positions.push(json!({
                "venue": "phoenix",
                "symbol": symbol,
                "logo": logo,
                "subaccount_index": sub_idx,
                "is_isolated": sub_idx > 0,
                "side": side,
                "base_lots": base_lots,
                "size_base": size_base,
                "entry_price_usd": entry_price_usd,
                "mark_price_usd": mark_price_usd,
                "notional_usd": notional_usd,
                "unrealized_pnl_usd": unrealized_pnl_usd,
                "collateral_usd": effective_coll,
                "stop_loss_triggers": p["stopLossTriggers"],
                "take_profit_triggers": p["takeProfitTriggers"],
                "conditional_stop_loss_triggers": p["conditionalStopLossTriggers"],
                "conditional_take_profit_triggers": p["conditionalTakeProfitTriggers"],
            }));
        }
    }

    (cross_collateral_usd, total_collateral_usd, positions)
}

impl ExecHub {
    pub fn new(http: Client) -> Arc<Self> {
        let env = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        Arc::new(Self {
            http,
            rpc_url: env("SOLANA_RPC_URL"),
            blockhash: RwLock::new(None),
            fee: RwLock::new(None),
            exchange_keys: RwLock::new(None),
            flight_builder: env("PHOENIX_FLIGHT_BUILDER_AUTHORITY"),
            flight_collector: env("PHOENIX_FLIGHT_FEE_COLLECTOR"),
        })
    }

    async fn exchange_keys(&self) -> PhoenixExchangeKeys {
        if let Some((keys, at)) = self.exchange_keys.read().await.as_ref() {
            if at.elapsed() < Duration::from_secs(300) {
                return keys.clone();
            }
        }
        let fetched = async {
            let res = self
                .http
                .get(format!("{PHOENIX_API}/v1/view/exchange/keys"))
                .timeout(Duration::from_secs(6))
                .send()
                .await
                .ok()?;
            if !res.status().is_success() {
                return None;
            }
            let v: Value = res.json().await.ok()?;
            let def = PhoenixExchangeKeys::default();
            let s = |k: &str, d: String| v[k].as_str().filter(|x| !x.is_empty()).map(str::to_string).unwrap_or(d);
            let a0 = |k: &str, d: String| {
                v[k].as_array()
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str())
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
                    .unwrap_or(d)
            };
            Some(PhoenixExchangeKeys {
                global_config: s("globalConfig", def.global_config),
                canonical_mint: s("canonicalMint", def.canonical_mint),
                global_vault: s("globalVault", def.global_vault),
                perp_asset_map: s("perpAssetMap", def.perp_asset_map),
                global_trader_index_0: a0("globalTraderIndex", def.global_trader_index_0),
                active_trader_buffer_0: a0("activeTraderBuffer", def.active_trader_buffer_0),
                withdraw_queue: s("withdrawQueue", def.withdraw_queue),
            })
        }
        .await
        .unwrap_or_default();

        *self.exchange_keys.write().await = Some((fetched.clone(), Instant::now()));
        fetched
    }

    async fn rpc(&self, method: &str, params: Value) -> Result<Value, ExecError> {
        let url = self.rpc_url.as_deref().ok_or_else(|| ExecError::Rpc("SOLANA_RPC_URL not set".into()))?;
        let res = self
            .http
            .post(url)
            .timeout(Duration::from_secs(8))
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
            .send()
            .await
            // Never echo the URL: it carries the RPC key.
            .map_err(|e| ExecError::Rpc(e.without_url().to_string()))?;
        let v: Value = res.json().await.map_err(|e| ExecError::Rpc(e.without_url().to_string()))?;
        if let Some(err) = v.get("error") {
            return Err(ExecError::Rpc(err["message"].as_str().unwrap_or("error").chars().take(300).collect()));
        }
        Ok(v["result"].clone())
    }

    async fn refresh_blockhash(&self) -> Result<(), ExecError> {
        let r = self.rpc("getLatestBlockhash", json!([{ "commitment": "confirmed" }])).await?;
        let hash = r["value"]["blockhash"].as_str().ok_or_else(|| ExecError::Rpc("no blockhash".into()))?;
        let last_valid = r["value"]["lastValidBlockHeight"].as_u64().unwrap_or(0);
        *self.blockhash.write().await = Some(Blockhash { hash: hash.to_string(), last_valid, at: Instant::now() });
        Ok(())
    }

    /// Helius `getPriorityFeeEstimate` (High ≈ 75th percentile) when the RPC is Helius, else the
    /// 85th percentile of `getRecentPrioritizationFees` for the Phoenix program. Clamped.
    async fn refresh_fee(&self) -> Result<(), ExecError> {
        let helius = self
            .rpc(
                "getPriorityFeeEstimate",
                json!([{ "accountKeys": [PHOENIX_PROGRAM], "options": { "priorityLevel": "High" } }]),
            )
            .await
            .ok()
            .and_then(|r| r["priorityFeeEstimate"].as_f64())
            .map(|f| f.round() as u64);
        let fee = match helius {
            Some(f) => f,
            None => {
                let r = self.rpc("getRecentPrioritizationFees", json!([[PHOENIX_PROGRAM]])).await?;
                let fees: Vec<u64> = r
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x["prioritizationFee"].as_u64()).filter(|f| *f > 0).collect())
                    .unwrap_or_default();
                percentile(fees, 85).unwrap_or(FEE_FLOOR)
            }
        };
        *self.fee.write().await = Some((clamp_fee(fee), Instant::now()));
        Ok(())
    }

    /// Background refresh: blockhash every 2 s, priority fee every 5 s.
    pub fn start(self: &Arc<Self>) {
        if self.rpc_url.is_none() {
            tracing::info!("exec: SOLANA_RPC_URL not set, no warm blockhash");
            return;
        }
        let hub = self.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(Duration::from_secs(2));
            let mut n: u64 = 0;
            loop {
                t.tick().await;
                if let Err(e) = hub.refresh_blockhash().await {
                    tracing::warn!(error = %e, "exec: blockhash refresh failed");
                }
                if n % 3 == 0 {
                    if let Err(e) = hub.refresh_fee().await {
                        tracing::warn!(error = %e, "exec: priority fee refresh failed");
                    }
                }
                n += 1;
            }
        });
    }

    /// Recent blockhash + priority fee. Served from memory; fetched inline only if cold or stale.
    pub async fn context(&self) -> Result<Value, ExecError> {
        let fresh = self.blockhash.read().await.clone().filter(|b| b.at.elapsed() < Duration::from_secs(20));
        let bh = match fresh {
            Some(b) => b,
            None => {
                self.refresh_blockhash().await?;
                self.blockhash.read().await.clone().ok_or_else(|| ExecError::Rpc("no blockhash".into()))?
            }
        };
        let fee = match *self.fee.read().await {
            Some((f, at)) if at.elapsed() < Duration::from_secs(30) => f,
            _ => {
                let _ = self.refresh_fee().await;
                self.fee.read().await.map(|(f, _)| f).unwrap_or(FEE_FLOOR)
            }
        };
        Ok(json!({
            "blockhash": bh.hash,
            "last_valid_block_height": bh.last_valid,
            "blockhash_age_ms": bh.at.elapsed().as_millis() as u64,
            "cu_price_micro_lamports": fee,
        }))
    }

    async fn phoenix_post(&self, path: &str, body: &Value) -> Result<Value, ExecError> {
        let res = self
            .http
            .post(format!("{PHOENIX_API}{path}"))
            .timeout(Duration::from_secs(10))
            .json(body)
            .send()
            .await
            .map_err(|e| ExecError::Phoenix(e.without_url().to_string()))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|e| ExecError::Phoenix(e.without_url().to_string()))?;
        if !status.is_success() || v.get("error").is_some() {
            let msg = v["error"].as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
            return Err(ExecError::Phoenix(msg.chars().take(300).collect()));
        }
        Ok(v)
    }

    pub async fn trader_state(&self, authority: &str, phoenix: &PhoenixHub) -> Result<Value, ExecError> {
        check_pubkey(authority)?;
        let res = self
            .http
            .get(format!("{PHOENIX_API}/v1/trader/state/{authority}?traderPdaIndex=0"))
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| ExecError::Phoenix(e.without_url().to_string()))?;
        let v: Value = res.json().await.map_err(|e| ExecError::Phoenix(e.without_url().to_string()))?;
        let snap = &v["snapshot"];
        let state = snap["capabilities"]["state"].as_str().unwrap_or("uninitialized").to_string();

        let mut meta_map = HashMap::new();
        if snap["subaccounts"].as_array().is_some_and(|a| !a.is_empty()) {
            if let Ok(mres) = phoenix.markets_with_stats().await {
                for m in mres["markets"].as_array().into_iter().flatten() {
                    if let Some(sym) = m["symbol"].as_str() {
                        let dec = m["base_lots_decimals"].as_u64().unwrap_or(2) as u32;
                        let mark = m["mark_price"].as_f64();
                        let logo = m["logo"].as_str().map(str::to_string);
                        meta_map.insert(sym.to_string(), (dec, mark, logo));
                    }
                }
            }
        }
        let (cross_collateral_usd, total_collateral_usd, positions) = parse_trader_snapshot(snap, &meta_map);

        Ok(json!({
            "registered": state != "uninitialized",
            "state": state,
            "cross_collateral_usd": cross_collateral_usd,
            "total_collateral_usd": total_collateral_usd,
            "positions": positions,
            "raw": snap,
        }))
    }

    /// Tx 1, once per Shield: Phoenix's register instructions (the Shield pays; Phoenix's
    /// onboarder co-signs when the signed transaction comes back through `send_register`).
    pub async fn build_register(&self, authority: &str) -> Result<Value, ExecError> {
        check_pubkey(authority)?;
        let r = self
            .phoenix_post(
                "/v1/exchange/build-register-ixs",
                &json!({ "traderAuthority": authority, "txFeePayer": authority, "maxPositions": MAX_POSITIONS }),
            )
            .await?;
        Ok(json!({
            "instructions": r["instructions"],
            "trader_pda": r["traderPda"],
            "onboarder": r["traderOnboarder"],
            "cu_limit": CU_REGISTER,
            "context": self.context().await?,
        }))
    }

    pub async fn send_register(&self, authority: &str, transaction_b64: &str) -> Result<Value, ExecError> {
        check_pubkey(authority)?;
        if transaction_b64.len() > 4000 {
            return Err(ExecError::Bad("transaction too large".into()));
        }
        let r = self
            .phoenix_post(
                "/v1/exchange/send-register-ixs",
                &json!({
                    "transaction": transaction_b64,
                    "traderAuthority": authority,
                    "txFeePayer": authority,
                    "maxPositions": MAX_POSITIONS,
                }),
            )
            .await?;
        Ok(json!({ "signature": r["signature"], "trader_pda": r["traderPda"] }))
    }

    /// Wrap Shield USDC -> phUSD and deposit into Phoenix subaccount 0 (cross-margin).
    pub async fn build_deposit(&self, authority: &str, amount_usd: f64) -> Result<Value, ExecError> {
        check_pubkey(authority)?;
        if !(amount_usd.is_finite() && amount_usd >= 0.01) {
            return Err(ExecError::Bad("deposit amount must be at least $0.01".into()));
        }
        let amount_micro = (amount_usd * 1_000_000.0).round() as u64;
        let keys = self.exchange_keys().await;
        let instructions = build_deposit_instructions(authority, amount_micro, &keys)?;
        Ok(json!({
            "instructions": instructions,
            "amount_micro": amount_micro,
            "cu_limit": CU_DEPOSIT,
            "context": self.context().await?,
        }))
    }

    /// Withdraw from Phoenix subaccount 0 -> phUSD -> Shield USDC (instant Ember unwrap, ~0.19% Ember fee).
    pub async fn build_withdraw(&self, authority: &str, amount_usd: f64) -> Result<Value, ExecError> {
        check_pubkey(authority)?;
        if !(amount_usd.is_finite() && amount_usd >= 1.0) {
            return Err(ExecError::Bad("minimum Phoenix instant withdrawal is $1.00 USDC".into()));
        }
        let amount_micro = (amount_usd * 1_000_000.0).round() as u64;
        let keys = self.exchange_keys().await;
        let instructions = build_withdraw_instructions(authority, amount_micro, &keys)?;
        Ok(json!({
            "instructions": instructions,
            "amount_micro": amount_micro,
            "cu_limit": CU_WITHDRAW,
            "context": self.context().await?,
        }))
    }

    /// Tx 2 and every trade after: the order, its collateral transfer and optional TP/SL, built by
    /// Phoenix as one instruction list so they land atomically, plus the Flight builder fee when
    /// configured. The browser prepends ComputeBudget and signs.
    pub async fn build_order(&self, o: &OrderReq) -> Result<Value, ExecError> {
        let body = order_body(o, self.flight_builder.as_deref(), self.flight_collector.as_deref())?;
        let path = if o.kind == "limit" { "/v1/ix/place-isolated-limit-order" } else { "/v1/ix/place-isolated-market-order" };
        let ixs = self.phoenix_post(path, &body).await?;
        let heavy = o.transfer_usd.unwrap_or(0.0) > 0.0 || o.take_profit.is_some() || o.stop_loss.is_some();
        Ok(json!({
            "instructions": ixs,
            "cu_limit": if heavy { CU_ORDER_FULL } else { CU_ORDER },
            "has_tp_sl": o.take_profit.is_some() || o.stop_loss.is_some(),
            "flight": self.flight_builder.is_some() && self.flight_collector.is_some(),
            "context": self.context().await?,
        }))
    }

    /// Submit a fully signed transaction to Solana.
    pub async fn send(&self, transaction_b64: &str) -> Result<Value, ExecError> {
        if transaction_b64.len() > 4000 {
            return Err(ExecError::Bad("transaction too large".into()));
        }
        let sig = self
            .rpc(
                "sendTransaction",
                json!([transaction_b64, { "encoding": "base64", "skipPreflight": false, "preflightCommitment": "confirmed", "maxRetries": 3 }]),
            )
            .await?;
        Ok(json!({ "signature": sig }))
    }
}

#[derive(Debug, Deserialize)]
pub struct OrderReq {
    pub authority: String,
    pub symbol: String,
    /// "long" | "short"
    pub side: String,
    /// "market" | "limit"
    #[serde(default = "default_kind")]
    pub kind: String,
    /// Size in base units (e.g. 0.5 SOL).
    pub quantity: f64,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub post_only: bool,
    #[serde(default)]
    pub reduce_only: bool,
    /// USDC moved from the trader's cross-margin balance into this isolated position.
    #[serde(default)]
    pub transfer_usd: Option<f64>,
    #[serde(default)]
    pub take_profit: Option<f64>,
    #[serde(default)]
    pub stop_loss: Option<f64>,
}

fn default_kind() -> String {
    "market".into()
}

fn check_pubkey(s: &str) -> Result<(), ExecError> {
    let ok = (32..=44).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() && !"0OIl".contains(c));
    if ok {
        Ok(())
    } else {
        Err(ExecError::Bad("invalid public key".into()))
    }
}

/// Phoenix request body for an isolated order. Pure, so it is unit-tested.
pub fn order_body(o: &OrderReq, flight_builder: Option<&str>, flight_collector: Option<&str>) -> Result<Value, ExecError> {
    check_pubkey(&o.authority)?;
    let side = match o.side.as_str() {
        "long" => "bid",
        "short" => "ask",
        _ => return Err(ExecError::Bad("side must be long or short".into())),
    };
    if !(o.quantity.is_finite() && o.quantity > 0.0) {
        return Err(ExecError::Bad("quantity must be positive".into()));
    }
    let sym = o.symbol.trim().to_ascii_uppercase();
    if sym.is_empty() || sym.len() > 24 {
        return Err(ExecError::Bad("bad symbol".into()));
    }
    let mut body = json!({ "authority": o.authority, "feePayer": o.authority, "symbol": sym, "side": side, "quantity": o.quantity });
    match o.kind.as_str() {
        "market" => {}
        "limit" => {
            let p = o.price.filter(|p| p.is_finite() && *p > 0.0).ok_or_else(|| ExecError::Bad("limit price required".into()))?;
            body["price"] = json!(p);
            if o.post_only {
                body["isPostOnly"] = json!(true);
            }
        }
        _ => return Err(ExecError::Bad("kind must be market or limit".into())),
    }
    if o.reduce_only {
        body["isReduceOnly"] = json!(true);
    }
    // Collateral is in quote lots: USDC with 6 decimals.
    let transfer = if o.reduce_only { 0.0 } else { o.transfer_usd.unwrap_or(0.0) };
    if !(transfer.is_finite() && transfer >= 0.0) {
        return Err(ExecError::Bad("bad transfer amount".into()));
    }
    body["transferAmount"] = json!((transfer * 1_000_000.0).round() as u64);
    // TP/SL ride on the same order request, so Phoenix returns them in the same instruction list.
    let px = o.price.unwrap_or(0.0);
    let (tp, sl) = (o.take_profit, o.stop_loss);
    for (v, name) in [(tp, "take profit"), (sl, "stop loss")] {
        if let Some(v) = v {
            if !(v.is_finite() && v > 0.0) {
                return Err(ExecError::Bad(format!("{name} must be a positive price")));
            }
        }
    }
    if px > 0.0 {
        let long = side == "bid";
        if let Some(t) = tp {
            if (long && t <= px) || (!long && t >= px) {
                return Err(ExecError::Bad("take profit must be on the profitable side of the price".into()));
            }
        }
        if let Some(s) = sl {
            if (long && s >= px) || (!long && s <= px) {
                return Err(ExecError::Bad("stop loss must be on the losing side of the price".into()));
            }
        }
    }
    if tp.is_some() || sl.is_some() {
        let long = side == "bid";
        let mut c = json!({});
        if let Some(t) = tp {
            c["takeProfitTriggerPrice"] = json!(t);
            c["takeProfitExecutionPrice"] = json!(t);
        }
        if let Some(s) = sl {
            // 2% slippage buffer in the closing direction so the on-chain stop fills as IOC.
            let sl_exec = if long { (s * 0.98).max(1e-6) } else { s * 1.02 };
            c["stopLossTriggerPrice"] = json!(s);
            c["stopLossExecutionPrice"] = json!((sl_exec * 1e6).round() / 1e6);
        }
        body["tpSl"] = c;
    }
    if let (Some(b), Some(c)) = (flight_builder, flight_collector) {
        body["flightBuilderAuthority"] = json!(b);
        body["flightFeeCollectorTrader"] = json!(c);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PK: &str = "4tiz41rtjS1zCAnyvERjkPKesFWjEiKD7mSu7cPUU1S7";

    fn req() -> OrderReq {
        OrderReq {
            authority: PK.into(),
            symbol: "sol".into(),
            side: "long".into(),
            kind: "market".into(),
            quantity: 0.5,
            price: Some(100.0),
            post_only: false,
            reduce_only: false,
            transfer_usd: Some(12.5),
            take_profit: Some(120.0),
            stop_loss: Some(90.0),
        }
    }

    #[test]
    fn market_order_with_tp_sl_is_one_request() {
        let b = order_body(&req(), None, None).unwrap();
        assert_eq!(b["side"], "bid");
        assert_eq!(b["symbol"], "SOL");
        assert_eq!(b["transferAmount"], 12_500_000u64);
        assert_eq!(b["tpSl"]["takeProfitTriggerPrice"], 120.0);
        assert_eq!(b["tpSl"]["takeProfitExecutionPrice"], 120.0);
        assert_eq!(b["tpSl"]["stopLossTriggerPrice"], 90.0);
        assert!(b["tpSl"]["stopLossExecutionPrice"].as_f64().unwrap() > 0.0);
        assert!(b["tpSl"]["stopLossExecutionPrice"].as_f64().unwrap() < 90.0);
        assert!(b.get("flightBuilderAuthority").is_none());
    }

    #[test]
    fn stop_loss_on_wrong_side_is_rejected() {
        let mut r = req();
        r.stop_loss = Some(110.0);
        assert!(order_body(&r, None, None).is_err());
        let mut r = req();
        r.side = "short".into();
        r.take_profit = Some(80.0);
        r.stop_loss = Some(110.0);
        assert!(order_body(&r, None, None).is_ok());
    }

    #[test]
    fn limit_needs_price_and_flight_is_added() {
        let mut r = req();
        r.kind = "limit".into();
        r.price = None;
        r.take_profit = None;
        r.stop_loss = None;
        assert!(order_body(&r, None, None).is_err());
        r.price = Some(99.0);
        r.post_only = true;
        let b = order_body(&r, Some(PK), Some(PK)).unwrap();
        assert_eq!(b["price"], 99.0);
        assert_eq!(b["isPostOnly"], true);
        assert_eq!(b["flightBuilderAuthority"], PK);
    }

    #[test]
    fn fees_use_percentile_and_clamp() {
        assert_eq!(percentile(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 85), Some(9));
        assert_eq!(percentile(vec![], 85), None);
        assert_eq!(clamp_fee(1), FEE_FLOOR);
        assert_eq!(clamp_fee(9_999_999), FEE_CAP);
        assert_eq!(clamp_fee(50_000), 50_000);
    }

    #[test]
    fn bad_pubkey_is_rejected() {
        let mut r = req();
        r.authority = "not-a-key".into();
        assert!(order_body(&r, None, None).is_err());
    }

    #[test]
    fn deposit_and_withdraw_match_rise_sdk_pdas_and_bytes() {
        let keys = PhoenixExchangeKeys::default();
        let (usdc_ata, phusd_ata, trader_sub0, ember_state, ember_vault) =
            derive_deposit_accounts(PK, &keys).unwrap();
        assert_eq!(usdc_ata, "FoQEQHv49tvrsEFuCn5gYmHc5GEnZa1yD7NSfNrn442w");
        assert_eq!(phusd_ata, "3F97EwrQoYsVoX8LytqQTSe2kRkehAFng2GSH5ZP4uFy");
        assert_eq!(trader_sub0, "8wNPGTNWfNmr5MCeHvvyNeyRQwLYpoWckiApVDUvrc3S");
        assert_eq!(ember_state, "6ur7v6AXNpnHeEb6xuk7PyezvZ1i5GrgYyWZkNCpzbRz");
        assert_eq!(ember_vault, "FKcEb4TdPDTRuMnQDpSEPQBcrm15S73xiUD6Qf8ZLUkq");

        let dep = build_deposit_instructions(PK, 10_000_000, &keys).unwrap();
        assert_eq!(dep.len(), 3);
        assert_eq!(dep[0]["data"], json!([1]));
        let mut expected_wrap = EMBER_WRAP_DISC.to_vec();
        expected_wrap.extend_from_slice(&10_000_000u64.to_le_bytes());
        assert_eq!(dep[1]["data"], json!(expected_wrap));
        let mut expected_dep = PHOENIX_DEPOSIT_DISC.to_vec();
        expected_dep.extend_from_slice(&10_000_000u64.to_le_bytes());
        assert_eq!(dep[2]["data"], json!(expected_dep));

        let wd = build_withdraw_instructions(PK, 10_000_000, &keys).unwrap();
        assert_eq!(wd.len(), 5);
        assert_eq!(wd[1]["programId"], TOKEN_PROGRAM);
        let mut expected_wd = PHOENIX_WITHDRAW_DISC.to_vec();
        expected_wd.extend_from_slice(&10_000_000u64.to_le_bytes());
        assert_eq!(wd[3]["data"], json!(expected_wd));
        assert_eq!(wd[3]["keys"][5]["pubkey"], keys.perp_asset_map);
        assert_eq!(wd[3]["keys"][5]["isWritable"], true);
    }

    #[test]
    fn parse_trader_snapshot_computes_collateral_and_pnl() {
        let snap = json!({
            "subaccounts": [
                {
                    "subaccountIndex": 0,
                    "collateral": "15250000",
                    "margin": {
                        "effectiveCollateral": { "value": 15250000, "decimals": 6, "ui": "15.250000" },
                        "withdrawableQuoteCollateral": { "value": 12000000, "decimals": 6, "ui": "12.000000" }
                    },
                    "positions": []
                },
                {
                    "subaccountIndex": 1,
                    "collateral": "10000000",
                    "positions": [
                        {
                            "symbol": "SOL",
                            "basePositionLots": "-25",
                            "entryPriceUsd": "60.0",
                            "stopLossTriggers": [],
                            "takeProfitTriggers": []
                        }
                    ]
                }
            ]
        });
        let mut meta = HashMap::new();
        meta.insert("SOL".to_string(), (2u32, Some(56.0), None));
        let (cross, total, pos) = parse_trader_snapshot(&snap, &meta);
        assert!((cross - 12.0).abs() < 1e-9);
        assert!((total - 25.25).abs() < 1e-9);
        assert_eq!(pos.len(), 1);
        assert_eq!(pos[0]["side"], "short");
        assert!((pos[0]["size_base"].as_f64().unwrap() - 0.25).abs() < 1e-9);
        assert!((pos[0]["unrealized_pnl_usd"].as_f64().unwrap() - 1.0).abs() < 1e-9);
        assert!((pos[0]["collateral_usd"].as_f64().unwrap() - 10.0).abs() < 1e-9);
    }
}
