use borsh::{BorshDeserialize, BorshSerialize};
use ed25519_dalek::VerifyingKey;
use janus_core::{CustodyRiskParams, Side, SolanaPubkey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

// Canonical mainnet addresses verified in `julianfssen/jupiter-perps-anchor-idl-parsing`
pub const JUPITER_PERPS_PROGRAM_ID: &str = "PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu";
pub const EVENT_AUTHORITY_PUBKEY: &str = "37hJBDnntwqhGbK7L6M1bLyvccj4u55CCUiLPdYkiqBN";
pub const DOVES_ORACLE_PROGRAM_ID: &str = "DoVEsk76QybCEHQGzkvYPWLQu9gzNoZZZt3TPiL597e";
pub const JLP_POOL_PUBKEY: &str = "5BUwFW4nRbftYTDMbgxykoFWqWHPzahFSNAaaaJtVKsq";
pub const JLP_MINT_PUBKEY: &str = "27G8MtK7VtTcCHkpASjSDdkWWYfoqT6ggEuKidVJidD4";

pub const SOL_CUSTODY_PUBKEY: &str = "7xS2gz2bTp3fwCC7knJvUWTEU9Tycczu6VhJYKgi1wdz";
pub const ETH_CUSTODY_PUBKEY: &str = "AQCGyheWPLeo6Qp9WpYS9m3Qj479t7R636N9ey1rEjEn";
pub const BTC_CUSTODY_PUBKEY: &str = "5Pv3gM9JrFFH883SWAhvJC9RPYmo8UNxuFtv5bMMALkm";
pub const USDC_CUSTODY_PUBKEY: &str = "G18jKKXQwBbrHeiK3C9MRXhkHsLHf7XgCSisykV46EZa";
pub const USDT_CUSTODY_PUBKEY: &str = "4vkNeXiYEUizLdrpdPS1eC2mccyM4NUPRtERrk6ZETkk";
pub const JUPUSD_CUSTODY_PUBKEY: &str = "DdwY1ELc9rRK7xNL3hTXabSFBmVrTPpfsUZSv2Y3LL1U";

pub const SPL_TOKEN_PROGRAM_ID: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
pub const SPL_ATA_PROGRAM_ID: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";

const PDA_MARKER: &[u8] = b"ProgramDerivedAddress";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PerpsOnchainError {
    #[error("Unable to find valid off-curve PDA bump")]
    PdaExhausted,
    #[error("Invalid Anchor account discriminator for {expected}")]
    DiscriminatorMismatch { expected: &'static str },
    #[error("Borsh deserialization failed: {0}")]
    BorshError(String),
    #[error("Invalid pubkey: {0}")]
    InvalidPubkey(String),
}

fn pk_bytes(addr: &str) -> Result<[u8; 32], PerpsOnchainError> {
    SolanaPubkey::parse(addr)
        .map(|pk| *pk.as_bytes())
        .map_err(|e| PerpsOnchainError::InvalidPubkey(e.to_string()))
}

fn anchor_account_discriminator(account_name: &str) -> [u8; 8] {
    let mut h = Sha256::new();
    h.update(b"account:");
    h.update(account_name.as_bytes());
    let digest = h.finalize();
    let mut disc = [0u8; 8];
    disc.copy_from_slice(&digest[..8]);
    disc
}

fn anchor_ix_discriminator(ix_name: &str) -> [u8; 8] {
    let mut h = Sha256::new();
    h.update(b"global:");
    h.update(ix_name.as_bytes());
    let digest = h.finalize();
    let mut disc = [0u8; 8];
    disc.copy_from_slice(&digest[..8]);
    disc
}

/// Pure-Rust Solana `Pubkey::find_program_address` implementation checking off-curve via Ed25519.
pub fn find_program_address(
    seeds: &[&[u8]],
    program_id: &[u8; 32],
) -> Result<(SolanaPubkey, u8), PerpsOnchainError> {
    for bump in (0u8..=255).rev() {
        let mut h = Sha256::new();
        for seed in seeds {
            h.update(seed);
        }
        h.update([bump]);
        h.update(program_id);
        h.update(PDA_MARKER);
        let candidate: [u8; 32] = h.finalize().into();
        // A valid Solana PDA must NOT lie on the Ed25519 curve.
        if VerifyingKey::from_bytes(&candidate).is_err() {
            return Ok((SolanaPubkey::from_bytes(candidate), bump));
        }
    }
    Err(PerpsOnchainError::PdaExhausted)
}

/// Derives canonical Jupiter Perps `Position` PDA:
/// `["position", owner, pool, custody, collateralCustody, [side]]`
pub fn derive_position_pda(
    owner: &SolanaPubkey,
    pool: &SolanaPubkey,
    custody: &SolanaPubkey,
    collateral_custody: &SolanaPubkey,
    side: Side,
) -> Result<(SolanaPubkey, u8), PerpsOnchainError> {
    let prog = pk_bytes(JUPITER_PERPS_PROGRAM_ID)?;
    let side_byte = [side.perps_seed_byte()];
    find_program_address(
        &[
            b"position",
            owner.as_bytes(),
            pool.as_bytes(),
            custody.as_bytes(),
            collateral_custody.as_bytes(),
            &side_byte,
        ],
        &prog,
    )
}

/// Derives canonical Jupiter Perps `PositionRequest` PDA:
/// `["position_request", position, counter_le_bytes, [requestChange]]`
pub fn derive_position_request_pda(
    position: &SolanaPubkey,
    counter: u64,
    request_change: RequestChange,
) -> Result<(SolanaPubkey, u8), PerpsOnchainError> {
    let prog = pk_bytes(JUPITER_PERPS_PROGRAM_ID)?;
    let counter_bytes = counter.to_le_bytes();
    let change_byte = [request_change.seed_byte()];
    find_program_address(
        &[
            b"position_request",
            position.as_bytes(),
            &counter_bytes,
            &change_byte,
        ],
        &prog,
    )
}

/// Derives canonical SPL Associated Token Account PDA.
pub fn derive_ata(
    owner: &SolanaPubkey,
    mint: &SolanaPubkey,
    token_program: &SolanaPubkey,
) -> Result<(SolanaPubkey, u8), PerpsOnchainError> {
    let ata_prog = pk_bytes(SPL_ATA_PROGRAM_ID)?;
    find_program_address(
        &[owner.as_bytes(), token_program.as_bytes(), mint.as_bytes()],
        &ata_prog,
    )
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize,
)]
#[borsh(use_discriminant = true)]
#[repr(u8)]
pub enum PerpsSide {
    None = 0,
    Long = 1,
    Short = 2,
}

impl PerpsSide {
    pub fn from_core(side: Side) -> Self {
        match side {
            Side::Long => Self::Long,
            Side::Short => Self::Short,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize,
)]
#[borsh(use_discriminant = true)]
#[repr(u8)]
pub enum RequestChange {
    None = 0,
    Increase = 1,
    Decrease = 2,
}

impl RequestChange {
    pub fn seed_byte(self) -> u8 {
        self as u8
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize,
)]
#[borsh(use_discriminant = true)]
#[repr(u8)]
pub enum RequestType {
    Market = 0,
    Trigger = 1,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize,
)]
#[borsh(use_discriminant = true)]
#[repr(u8)]
pub enum OracleType {
    None = 0,
    Test = 1,
    Pyth = 2,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct Limit {
    pub max_aum_usd: u128,
    pub token_weightage_buffer_bps: u128,
    pub buffer: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct Fees {
    pub swap_multiplier: u64,
    pub stable_swap_multiplier: u64,
    pub add_remove_liquidity_bps: u64,
    pub swap_bps: u64,
    pub tax_bps: u64,
    pub stable_swap_bps: u64,
    pub stable_swap_tax_bps: u64,
    pub liquidation_reward_bps: u64,
    pub protocol_share_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct PoolApr {
    pub last_updated: i64,
    pub fee_apr_bps: u64,
    pub realized_fee_usd: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct Secp256k1Pubkey {
    pub prefix: u8,
    pub key: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct PoolAccount {
    pub name: String,
    pub custodies: Vec<[u8; 32]>,
    pub aum_usd: u128,
    pub limit: Limit,
    pub fees: Fees,
    pub pool_apr: PoolApr,
    pub max_request_execution_sec: i64,
    pub bump: u8,
    pub lp_token_bump: u8,
    pub inception_time: i64,
    pub parameter_update_oracle: Secp256k1Pubkey,
    pub aum_usd_updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct OracleParams {
    pub oracle_account: [u8; 32],
    pub oracle_type: OracleType,
    pub buffer: u64,
    pub max_price_age_sec: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct PricingParams {
    pub trade_impact_fee_scalar: u64,
    pub buffer: u64,
    pub swap_spread: u64,
    pub max_leverage: u64,
    pub max_global_long_sizes: u64,
    pub max_global_short_sizes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct Permissions {
    pub allow_swap: bool,
    pub allow_add_liquidity: bool,
    pub allow_remove_liquidity: bool,
    pub allow_increase_position: bool,
    pub allow_decrease_position: bool,
    pub allow_collateral_withdrawal: bool,
    pub allow_liquidate_position: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct Assets {
    pub fees_reserves: u64,
    pub owned: u64,
    pub locked: u64,
    pub guaranteed_usd: u64,
    pub global_short_sizes: u64,
    pub global_short_average_prices: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct FundingRateState {
    pub cumulative_interest_rate: u128,
    pub last_update: i64,
    pub hourly_funding_dbps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct JumpRateState {
    pub min_rate_bps: u64,
    pub max_rate_bps: u64,
    pub target_rate_bps: u64,
    pub target_utilization_rate: u64,
}

mod serde_i64_60 {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(arr: &[i64; 60], ser: S) -> Result<S::Ok, S::Error> {
        arr.as_slice().serialize(ser)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[i64; 60], D::Error> {
        let vec = Vec::<i64>::deserialize(de)?;
        vec.try_into()
            .map_err(|v: Vec<i64>| serde::de::Error::invalid_length(v.len(), &"array of 60 i64s"))
    }
}

#[derive(Debug, Clone, PartialEq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct PriceImpactBuffer {
    #[serde(with = "serde_i64_60")]
    pub open_interest: [i64; 60],
    pub last_updated: i64,
    pub fee_factor: u64,
    pub exponent: f32,
    pub delta_imbalance_threshold_decimal: u64,
    pub max_fee_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct BorrowLendParams {
    pub borrows_limit_in_bps: u64,
    pub maintainance_margin_bps: u64,
    pub protocol_fee_bps: u64,
    pub liquidation_margin: u64,
    pub liquidation_fee_bps: u64,
}

#[derive(Debug, Clone, PartialEq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct CustodyAccount {
    pub pool: [u8; 32],
    pub mint: [u8; 32],
    pub token_account: [u8; 32],
    pub decimals: u8,
    pub is_stable: bool,
    pub oracle: OracleParams,
    pub pricing: PricingParams,
    pub permissions: Permissions,
    pub target_ratio_bps: u64,
    pub assets: Assets,
    pub funding_rate_state: FundingRateState,
    pub bump: u8,
    pub token_account_bump: u8,
    pub increase_position_bps: u64,
    pub decrease_position_bps: u64,
    pub max_position_size_usd: u64,
    pub doves_oracle: [u8; 32],
    pub jump_rate_state: JumpRateState,
    pub doves_ag_oracle: [u8; 32],
    pub price_impact_buffer: PriceImpactBuffer,
    pub borrow_lend_parameters: BorrowLendParams,
    pub borrows_funding_rate_state: FundingRateState,
    pub debt: u128,
    pub borrow_lend_interests_accured: u128,
    pub borrow_limit_in_token_amount: u64,
    pub min_interest_fee_bps: u64,
    pub min_interest_fee_grace_period_seconds: u64,
}

impl CustodyAccount {
    pub fn to_risk_params(&self) -> CustodyRiskParams {
        CustodyRiskParams {
            increase_position_bps: self.increase_position_bps,
            decrease_position_bps: self.decrease_position_bps,
            max_leverage_scaled_bps: self.pricing.max_leverage,
            trade_impact_fee_scalar_micro: self.pricing.trade_impact_fee_scalar as u128,
            cumulative_interest_rate: self.funding_rate_state.cumulative_interest_rate,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct PositionAccount {
    pub owner: [u8; 32],
    pub pool: [u8; 32],
    pub custody: [u8; 32],
    pub collateral_custody: [u8; 32],
    pub open_time: i64,
    pub update_time: i64,
    pub side: PerpsSide,
    pub price: u64,
    pub size_usd: u64,
    pub collateral_usd: u64,
    pub realised_pnl_usd: i64,
    pub cumulative_interest_snapshot: u128,
    pub locked_amount: u64,
    pub bump: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct PositionRequestAccount {
    pub owner: [u8; 32],
    pub pool: [u8; 32],
    pub custody: [u8; 32],
    pub position: [u8; 32],
    pub mint: [u8; 32],
    pub open_time: i64,
    pub update_time: i64,
    pub size_usd_delta: u64,
    pub collateral_delta: u64,
    pub request_change: RequestChange,
    pub request_type: RequestType,
    pub side: PerpsSide,
    pub price_slippage: Option<u64>,
    pub jupiter_minimum_out: Option<u64>,
    pub pre_swap_amount: Option<u64>,
    pub trigger_price: Option<u64>,
    pub trigger_above_threshold: Option<bool>,
    pub entire_position: Option<bool>,
    pub executed: bool,
    pub counter: u64,
    pub bump: u8,
    pub referral: Option<[u8; 32]>,
}

fn decode_anchor_account<T: BorshDeserialize>(
    raw: &[u8],
    account_name: &'static str,
) -> Result<T, PerpsOnchainError> {
    if raw.len() < 8 {
        return Err(PerpsOnchainError::DiscriminatorMismatch {
            expected: account_name,
        });
    }
    let expected_disc = anchor_account_discriminator(account_name);
    if raw[..8] != expected_disc {
        return Err(PerpsOnchainError::DiscriminatorMismatch {
            expected: account_name,
        });
    }
    let mut cursor = &raw[8..];
    T::deserialize(&mut cursor).map_err(|e| PerpsOnchainError::BorshError(e.to_string()))
}

pub fn decode_pool(raw: &[u8]) -> Result<PoolAccount, PerpsOnchainError> {
    decode_anchor_account(raw, "Pool")
}

pub fn decode_custody(raw: &[u8]) -> Result<CustodyAccount, PerpsOnchainError> {
    decode_anchor_account(raw, "Custody")
}

pub fn decode_position(raw: &[u8]) -> Result<PositionAccount, PerpsOnchainError> {
    decode_anchor_account(raw, "Position")
}

pub fn decode_position_request(raw: &[u8]) -> Result<PositionRequestAccount, PerpsOnchainError> {
    decode_anchor_account(raw, "PositionRequest")
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct CreateIncreasePositionMarketRequestParams {
    pub size_usd_delta: u64,
    pub collateral_token_delta: u64,
    pub side: PerpsSide,
    pub price_slippage: u64,
    pub jupiter_minimum_out: Option<u64>,
    pub counter: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, BorshDeserialize, BorshSerialize, Serialize, Deserialize)]
pub struct CreateDecreasePositionRequest2Params {
    pub collateral_usd_delta: u64,
    pub size_usd_delta: u64,
    pub request_type: RequestType,
    pub price_slippage: Option<u64>,
    pub jupiter_minimum_out: Option<u64>,
    pub trigger_price: Option<u64>,
    pub trigger_above_threshold: Option<bool>,
    pub entire_position: Option<bool>,
    pub counter: u64,
}

/// Serializes owner-only fallback instruction data for `create_increase_position_market_request`.
pub fn serialize_create_increase_position_market_request(
    params: &CreateIncreasePositionMarketRequestParams,
) -> Result<Vec<u8>, PerpsOnchainError> {
    let mut out = anchor_ix_discriminator("create_increase_position_market_request").to_vec();
    borsh::to_writer(&mut out, params).map_err(|e| PerpsOnchainError::BorshError(e.to_string()))?;
    Ok(out)
}

/// Serializes owner-only fallback instruction data for `create_decrease_position_request2` (Market or Trigger TP/SL).
pub fn serialize_create_decrease_position_request2(
    params: &CreateDecreasePositionRequest2Params,
) -> Result<Vec<u8>, PerpsOnchainError> {
    let mut out = anchor_ix_discriminator("create_decrease_position_request2").to_vec();
    borsh::to_writer(&mut out, params).map_err(|e| PerpsOnchainError::BorshError(e.to_string()))?;
    Ok(out)
}
