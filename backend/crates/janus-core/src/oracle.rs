use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VenuePrice {
    pub venue: String,
    pub price_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FairValueVerdict {
    pub median_price_usd: f64,
    pub min_price_usd: f64,
    pub max_price_usd: f64,
    pub spread_bps: u16,
    pub venues_used: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
pub enum FairValueError {
    #[error("Need at least 2 valid positive price quotes, got {0}")]
    InsufficientQuotes(usize),
    #[error("Oracle divergence {spread_bps} bps exceeds safe limit {max_spread_bps} bps")]
    OracleDivergenceBlocked {
        spread_bps: u16,
        max_spread_bps: u16,
    },
}

pub fn evaluate_fair_value(
    quotes: &[VenuePrice],
    max_spread_bps: u16,
) -> Result<FairValueVerdict, FairValueError> {
    let mut valid: Vec<&VenuePrice> = quotes
        .iter()
        .filter(|q| q.price_usd.is_finite() && q.price_usd > 0.0)
        .collect();

    if valid.len() < 2 {
        return Err(FairValueError::InsufficientQuotes(valid.len()));
    }

    valid.sort_by(|a, b| a.price_usd.total_cmp(&b.price_usd));
    let n = valid.len();
    let median = if n % 2 == 1 {
        valid[n / 2].price_usd
    } else {
        (valid[n / 2 - 1].price_usd + valid[n / 2].price_usd) / 2.0
    };

    let min_p = valid[0].price_usd;
    let max_p = valid[n - 1].price_usd;
    let max_dev = (median - min_p).abs().max((max_p - median).abs());
    let spread_bps = ((max_dev / median) * 10_000.0).round().min(u16::MAX as f64) as u16;

    if spread_bps > max_spread_bps {
        return Err(FairValueError::OracleDivergenceBlocked {
            spread_bps,
            max_spread_bps,
        });
    }

    Ok(FairValueVerdict {
        median_price_usd: median,
        min_price_usd: min_p,
        max_price_usd: max_p,
        spread_bps,
        venues_used: valid.iter().map(|q| q.venue.clone()).collect(),
    })
}
