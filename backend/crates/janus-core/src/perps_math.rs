use crate::types::{Bps, MicroUsd, Side, SignedMicroUsd, BPS_SCALE};
use serde::{Deserialize, Serialize};

pub const BPS_POWER: u128 = 10_000;
pub const RATE_POWER: u128 = 1_000_000_000;

/// On-chain Jupiter Perps custody fee and leverage parameters.
/// `max_leverage_scaled_bps` follows Jupiter's `custody.pricing.maxLeverage` convention
/// where `10_000 = 1x`, `200_000 = 20x`, `1_000_000 = 100x`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyRiskParams {
    pub increase_position_bps: u64,
    pub decrease_position_bps: u64,
    pub max_leverage_scaled_bps: u64,
    pub trade_impact_fee_scalar_micro: u128,
    pub cumulative_interest_rate: u128,
}

impl CustodyRiskParams {
    pub fn from_leverage_x(
        increase_position_bps: u64,
        decrease_position_bps: u64,
        max_leverage_x: u64,
        trade_impact_fee_scalar_micro: u128,
        cumulative_interest_rate: u128,
    ) -> Self {
        Self {
            increase_position_bps,
            decrease_position_bps,
            max_leverage_scaled_bps: max_leverage_x.saturating_mul(BPS_SCALE as u64),
            trade_impact_fee_scalar_micro,
            cumulative_interest_rate,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixedRiskOrderRequest {
    pub side: Side,
    pub max_loss_budget: MicroUsd,
    pub entry_price: MicroUsd,
    pub stop_loss_price: MicroUsd,
    pub custody: CustodyRiskParams,
    pub max_allowed_leverage_x: u64,
    pub min_collateral: MicroUsd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizedPerpTicket {
    pub side: Side,
    pub entry_price: MicroUsd,
    pub stop_loss_price: MicroUsd,
    pub size_usd: MicroUsd,
    pub collateral_usd: MicroUsd,
    pub implied_leverage_bps: u64,
    pub open_base_fee: MicroUsd,
    pub close_base_fee: MicroUsd,
    pub price_impact_fee: MicroUsd,
    pub liquidation_price: MicroUsd,
    pub max_loss_at_stop: MicroUsd,
    pub safety_buffer_bps_to_liq: Bps,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum PerpsMathError {
    #[error("Zero or non-positive parameter: {0}")]
    InvalidZeroInput(&'static str),
    #[error("Stop loss (${stop_micro}u) is on the wrong side of entry (${entry_micro}u) for {side:?}")]
    InvalidStopDirection {
        side: Side,
        entry_micro: u64,
        stop_micro: u64,
    },
    #[error("Requested stop distance implies {implied_leverage_bps} bps leverage, exceeding limit {max_allowed_bps} bps")]
    LeverageLimitExceeded {
        implied_leverage_bps: u64,
        max_allowed_bps: u64,
    },
    #[error("Calculated collateral ${collateral_micro}u is below custody minimum ${min_micro}u")]
    CollateralBelowMinimum { collateral_micro: u64, min_micro: u64 },
    #[error("Stop loss (${stop_micro}u) would trigger after liquidation (${liq_micro}u)")]
    StopPastLiquidation { stop_micro: u64, liq_micro: u64 },
    #[error("Arithmetic overflow in fixed-point computation")]
    MathOverflow,
}

fn bps_fee(size_usd_micro: u64, bps: u64) -> Result<u64, PerpsMathError> {
    let v = (size_usd_micro as u128)
        .checked_mul(bps as u128)
        .ok_or(PerpsMathError::MathOverflow)?
        / BPS_POWER;
    u64::try_from(v).map_err(|_| PerpsMathError::MathOverflow)
}

pub fn open_fee_micro(size_usd: MicroUsd, increase_position_bps: u64) -> Result<MicroUsd, PerpsMathError> {
    Ok(MicroUsd(bps_fee(size_usd.0, increase_position_bps)?))
}

pub fn close_fee_micro(size_usd: MicroUsd, decrease_position_bps: u64) -> Result<MicroUsd, PerpsMathError> {
    Ok(MicroUsd(bps_fee(size_usd.0, decrease_position_bps)?))
}

/// Linear price impact fee in basis points: `div_ceil(size_usd * 10_000, trade_impact_fee_scalar)`.
pub fn linear_price_impact_bps(
    size_usd: MicroUsd,
    trade_impact_fee_scalar_micro: u128,
) -> Result<Bps, PerpsMathError> {
    if trade_impact_fee_scalar_micro == 0 {
        return Ok(Bps(0));
    }
    let numerator = (size_usd.0 as u128)
        .checked_mul(BPS_POWER)
        .ok_or(PerpsMathError::MathOverflow)?;
    let bps = numerator.div_ceil(trade_impact_fee_scalar_micro);
    let capped = bps.min(BPS_POWER) as u16;
    Ok(Bps(capped))
}

pub fn linear_price_impact_fee_micro(
    size_usd: MicroUsd,
    trade_impact_fee_scalar_micro: u128,
) -> Result<MicroUsd, PerpsMathError> {
    let impact_bps = linear_price_impact_bps(size_usd, trade_impact_fee_scalar_micro)?;
    Ok(MicroUsd(bps_fee(size_usd.0, impact_bps.0 as u64)?))
}

/// Accrued borrow fee from Jupiter Perps `cumulativeInterestRate` snapshots (1e9 precision).
pub fn accrued_borrow_fee_micro(
    size_usd: MicroUsd,
    current_cumulative_rate: u128,
    snapshot_cumulative_rate: u128,
) -> Result<MicroUsd, PerpsMathError> {
    let delta_rate = current_cumulative_rate.saturating_sub(snapshot_cumulative_rate);
    let fee = (size_usd.0 as u128)
        .checked_mul(delta_rate)
        .ok_or(PerpsMathError::MathOverflow)?
        / RATE_POWER;
    Ok(MicroUsd(u64::try_from(fee).map_err(|_| PerpsMathError::MathOverflow)?))
}

/// Exact Jupiter Perps liquidation price matching `julianfssen/jupiter-perps-anchor-idl-parsing`:
/// `closeFeeUsd = sizeUsd * (decreasePositionBps + priceImpactBps) / 10_000`
/// `maxLossUsd  = (sizeUsd * 10_000 / maxLeverage) + closeFeeUsd + borrowFeeUsd`
/// `maxPriceDiff = |maxLossUsd - collateralUsd| * entryPrice / sizeUsd`
pub fn liquidation_price_micro(
    side: Side,
    entry_price: MicroUsd,
    size_usd: MicroUsd,
    collateral_usd: MicroUsd,
    borrow_fee: MicroUsd,
    custody: &CustodyRiskParams,
) -> Result<MicroUsd, PerpsMathError> {
    if entry_price.0 == 0 {
        return Err(PerpsMathError::InvalidZeroInput("entry_price"));
    }
    if size_usd.0 == 0 {
        return Err(PerpsMathError::InvalidZeroInput("size_usd"));
    }
    if custody.max_leverage_scaled_bps == 0 {
        return Err(PerpsMathError::InvalidZeroInput("max_leverage_scaled_bps"));
    }

    let impact_bps = linear_price_impact_bps(size_usd, custody.trade_impact_fee_scalar_micro)?;
    let close_total_bps = custody
        .decrease_position_bps
        .saturating_add(impact_bps.0 as u64);
    let close_fee = bps_fee(size_usd.0, close_total_bps)? as u128;

    let min_maintenance_margin = (size_usd.0 as u128)
        .checked_mul(BPS_POWER)
        .ok_or(PerpsMathError::MathOverflow)?
        / (custody.max_leverage_scaled_bps as u128);

    let max_loss = min_maintenance_margin
        .checked_add(close_fee)
        .and_then(|v| v.checked_add(borrow_fee.0 as u128))
        .ok_or(PerpsMathError::MathOverflow)?;

    let collateral = collateral_usd.0 as u128;
    let abs_diff = max_loss.abs_diff(collateral);
    let max_price_diff = abs_diff
        .checked_mul(entry_price.0 as u128)
        .ok_or(PerpsMathError::MathOverflow)?
        / (size_usd.0 as u128);

    let entry = entry_price.0 as u128;
    let liq = match side {
        Side::Long => {
            if max_loss > collateral {
                entry.checked_add(max_price_diff).ok_or(PerpsMathError::MathOverflow)?
            } else {
                entry.saturating_sub(max_price_diff)
            }
        }
        Side::Short => {
            if max_loss > collateral {
                entry.saturating_sub(max_price_diff)
            } else {
                entry.checked_add(max_price_diff).ok_or(PerpsMathError::MathOverflow)?
            }
        }
    };

    Ok(MicroUsd(u64::try_from(liq).map_err(|_| PerpsMathError::MathOverflow)?))
}

/// Computes mark-to-market unrealized PnL in micro-USD (before fees).
pub fn unrealized_pnl_micro(
    side: Side,
    entry_price: MicroUsd,
    mark_price: MicroUsd,
    size_usd: MicroUsd,
) -> Result<SignedMicroUsd, PerpsMathError> {
    if entry_price.0 == 0 {
        return Err(PerpsMathError::InvalidZeroInput("entry_price"));
    }
    let price_delta: i128 = match side {
        Side::Long => mark_price.0 as i128 - entry_price.0 as i128,
        Side::Short => entry_price.0 as i128 - mark_price.0 as i128,
    };
    let pnl = price_delta
        .checked_mul(size_usd.0 as i128)
        .ok_or(PerpsMathError::MathOverflow)?
        / (entry_price.0 as i128);
    Ok(SignedMicroUsd(
        i64::try_from(pnl).map_err(|_| PerpsMathError::MathOverflow)?,
    ))
}

/// Sizes an isolated Jupiter Perps order so that hitting `stop_loss_price` + fees fits within
/// `max_loss_budget`, and proves the stop price is safely inside the exact liquidation threshold.
pub fn size_fixed_risk_position(req: &FixedRiskOrderRequest) -> Result<SizedPerpTicket, PerpsMathError> {
    if req.max_loss_budget.0 == 0 {
        return Err(PerpsMathError::InvalidZeroInput("max_loss_budget"));
    }
    if req.entry_price.0 == 0 {
        return Err(PerpsMathError::InvalidZeroInput("entry_price"));
    }
    if req.max_allowed_leverage_x == 0 {
        return Err(PerpsMathError::InvalidZeroInput("max_allowed_leverage_x"));
    }

    let valid_stop = match req.side {
        Side::Long => req.stop_loss_price.0 > 0 && req.stop_loss_price.0 < req.entry_price.0,
        Side::Short => req.stop_loss_price.0 > req.entry_price.0,
    };
    if !valid_stop {
        return Err(PerpsMathError::InvalidStopDirection {
            side: req.side,
            entry_micro: req.entry_price.0,
            stop_micro: req.stop_loss_price.0,
        });
    }

    let price_risk = req.entry_price.0.abs_diff(req.stop_loss_price.0) as u128;
    // size_usd = max_loss_budget * entry_price / price_risk
    let size_u128 = (req.max_loss_budget.0 as u128)
        .checked_mul(req.entry_price.0 as u128)
        .ok_or(PerpsMathError::MathOverflow)?
        / price_risk;
    if size_u128 == 0 {
        return Err(PerpsMathError::InvalidZeroInput("size_usd"));
    }
    let size_usd = MicroUsd(u64::try_from(size_u128).map_err(|_| PerpsMathError::MathOverflow)?);

    let open_base_fee = open_fee_micro(size_usd, req.custody.increase_position_bps)?;
    let close_base_fee = close_fee_micro(size_usd, req.custody.decrease_position_bps)?;
    let price_impact_fee =
        linear_price_impact_fee_micro(size_usd, req.custody.trade_impact_fee_scalar_micro)?;

    if req.custody.max_leverage_scaled_bps == 0 {
        return Err(PerpsMathError::InvalidZeroInput("max_leverage_scaled_bps"));
    }
    let min_maintenance_margin = u64::try_from(
        (size_usd.0 as u128)
            .checked_mul(BPS_POWER)
            .ok_or(PerpsMathError::MathOverflow)?
            / (req.custody.max_leverage_scaled_bps as u128),
    )
    .map_err(|_| PerpsMathError::MathOverflow)?;

    // Collateral guarantees full stop-loss distance PLUS open fee, close+impact fees,
    // custody maintenance margin, and a 5 bps ($0.25 min) borrow/rounding safety buffer
    // so Jupiter Perps liquidation never pre-empts the stop-loss.
    let safety_cushion = bps_fee(size_usd.0, 5)?.max(250_000);
    let total_fee_and_margin_reserve = open_base_fee
        .0
        .saturating_add(close_base_fee.0)
        .saturating_add(price_impact_fee.0.saturating_mul(2))
        .saturating_add(min_maintenance_margin)
        .saturating_add(safety_cushion);
    let required_collateral = req
        .max_loss_budget
        .0
        .saturating_add(total_fee_and_margin_reserve);
    if required_collateral < req.min_collateral.0 {
        return Err(PerpsMathError::CollateralBelowMinimum {
            collateral_micro: required_collateral,
            min_micro: req.min_collateral.0,
        });
    }
    let collateral_usd = MicroUsd(required_collateral);
    // Post-open margin on-chain has open base + open impact fee deducted.
    let post_open_collateral = MicroUsd(
        collateral_usd
            .0
            .saturating_sub(open_base_fee.0)
            .saturating_sub(price_impact_fee.0),
    );

    let implied_leverage_bps = u64::try_from(
        (size_usd.0 as u128)
            .checked_mul(BPS_POWER)
            .ok_or(PerpsMathError::MathOverflow)?
            / (collateral_usd.0 as u128),
    )
    .map_err(|_| PerpsMathError::MathOverflow)?;

    let custody_max_bps = req.custody.max_leverage_scaled_bps;
    let req_max_bps = req.max_allowed_leverage_x.saturating_mul(BPS_SCALE as u64);
    let effective_max_bps = custody_max_bps.min(req_max_bps);
    if implied_leverage_bps > effective_max_bps {
        return Err(PerpsMathError::LeverageLimitExceeded {
            implied_leverage_bps,
            max_allowed_bps: effective_max_bps,
        });
    }

    let liq = liquidation_price_micro(
        req.side,
        req.entry_price,
        size_usd,
        post_open_collateral,
        MicroUsd::ZERO,
        &req.custody,
    )?;

    let stop_safe = match req.side {
        Side::Long => req.stop_loss_price.0 > liq.0,
        Side::Short => req.stop_loss_price.0 < liq.0,
    };
    if !stop_safe {
        return Err(PerpsMathError::StopPastLiquidation {
            stop_micro: req.stop_loss_price.0,
            liq_micro: liq.0,
        });
    }

    let safety_gap = req.stop_loss_price.0.abs_diff(liq.0) as u128;
    let safety_buffer_bps = ((safety_gap * BPS_POWER) / (req.entry_price.0 as u128))
        .min(BPS_POWER) as u16;

    Ok(SizedPerpTicket {
        side: req.side,
        entry_price: req.entry_price,
        stop_loss_price: req.stop_loss_price,
        size_usd,
        collateral_usd,
        implied_leverage_bps,
        open_base_fee,
        close_base_fee,
        price_impact_fee,
        liquidation_price: liq,
        max_loss_at_stop: req.max_loss_budget,
        safety_buffer_bps_to_liq: Bps(safety_buffer_bps),
    })
}
