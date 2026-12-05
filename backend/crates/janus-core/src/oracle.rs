use crate::types::{Bps, MicroUsd};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenueQuote {
    pub venue: String,
    pub price: MicroUsd,
    pub bid: Option<MicroUsd>,
    pub ask: Option<MicroUsd>,
    pub observed_at_unix: i64,
    pub confidence_bps: Option<Bps>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FairValuePolicy {
    pub max_staleness_secs: i64,
    pub max_quote_spread_bps: Bps,
    pub max_divergence_bps: Bps,
    pub min_quorum: usize,
    pub allow_single_outlier_trim: bool,
}

impl Default for FairValuePolicy {
    fn default() -> Self {
        Self {
            max_staleness_secs: 15,
            max_quote_spread_bps: Bps(100),
            max_divergence_bps: Bps(300),
            min_quorum: 2,
            allow_single_outlier_trim: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FairValueStatus {
    Healthy,
    DegradedOutlierTrimmed { dropped_venues: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FairValueVerdict {
    pub status: FairValueStatus,
    pub median_price: MicroUsd,
    pub min_price: MicroUsd,
    pub max_price: MicroUsd,
    pub divergence_bps: Bps,
    pub accepted_venues: Vec<String>,
    pub rejected_quotes: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum FairValueError {
    #[error("Insufficient fresh valid quotes: needed {needed}, got {got}")]
    InsufficientQuorum { needed: usize, got: usize },
    #[error("Oracle divergence {divergence_bps} bps exceeds safe limit {max_divergence_bps} bps")]
    CircuitBreakerTripped {
        divergence_bps: u16,
        max_divergence_bps: u16,
        venues: Vec<String>,
    },
}

fn calc_median_and_spread(sorted: &[&VenueQuote]) -> (MicroUsd, MicroUsd, MicroUsd, u16) {
    let n = sorted.len();
    let median = if n % 2 == 1 {
        sorted[n / 2].price.0
    } else {
        ((sorted[n / 2 - 1].price.0 as u128 + sorted[n / 2].price.0 as u128) / 2) as u64
    };
    let min_p = sorted[0].price.0;
    let max_p = sorted[n - 1].price.0;
    let max_dev = (median.abs_diff(min_p)).max(max_p.abs_diff(median)) as u128;
    let spread_bps = ((max_dev * 10_000) / (median.max(1) as u128)).min(u16::MAX as u128) as u16;
    (MicroUsd(median), MicroUsd(min_p), MicroUsd(max_p), spread_bps)
}

/// Evaluates cross-venue fair value with staleness checks, bid-ask sanity filtering,
/// optional single-outlier trimming, and circuit breaking on persistent quorum divergence.
pub fn evaluate_fair_value(
    quotes: &[VenueQuote],
    now_unix: i64,
    policy: &FairValuePolicy,
) -> Result<FairValueVerdict, FairValueError> {
    let mut rejected = Vec::new();
    let mut fresh: Vec<&VenueQuote> = Vec::new();

    for q in quotes {
        if q.price.0 == 0 {
            rejected.push((q.venue.clone(), "zero price".to_string()));
            continue;
        }
        let age = now_unix.saturating_sub(q.observed_at_unix);
        if age > policy.max_staleness_secs || q.observed_at_unix > now_unix + 30 {
            rejected.push((q.venue.clone(), format!("stale or skewed timestamp (age={age}s)")));
            continue;
        }
        if let (Some(bid), Some(ask)) = (q.bid, q.ask) {
            if bid.0 == 0 || ask.0 < bid.0 {
                rejected.push((q.venue.clone(), "crossed or invalid bid/ask".to_string()));
                continue;
            }
            let spread_bps = (((ask.0 - bid.0) as u128 * 10_000) / (q.price.0 as u128))
                .min(u16::MAX as u128) as u16;
            if spread_bps > policy.max_quote_spread_bps.0 {
                rejected.push((
                    q.venue.clone(),
                    format!("bid-ask spread {spread_bps} bps exceeds {}", policy.max_quote_spread_bps.0),
                ));
                continue;
            }
        }
        if let Some(conf) = q.confidence_bps {
            if conf.0 > policy.max_quote_spread_bps.0 {
                rejected.push((
                    q.venue.clone(),
                    format!("confidence interval {} bps exceeds limit", conf.0),
                ));
                continue;
            }
        }
        fresh.push(q);
    }

    let quorum_needed = policy.min_quorum.max(2);
    if fresh.len() < quorum_needed {
        return Err(FairValueError::InsufficientQuorum {
            needed: quorum_needed,
            got: fresh.len(),
        });
    }

    fresh.sort_by_key(|q| q.price.0);
    let (median, min_p, max_p, spread_bps) = calc_median_and_spread(&fresh);

    if spread_bps <= policy.max_divergence_bps.0 {
        return Ok(FairValueVerdict {
            status: FairValueStatus::Healthy,
            median_price: median,
            min_price: min_p,
            max_price: max_p,
            divergence_bps: Bps(spread_bps),
            accepted_venues: fresh.iter().map(|q| q.venue.clone()).collect(),
            rejected_quotes: rejected,
        });
    }

    // If enabled and >= quorum_needed + 1 quotes remain, attempt dropping the farthest outlier once.
    if policy.allow_single_outlier_trim && fresh.len() > quorum_needed {
        let drop_idx = if median.0.abs_diff(min_p.0) > max_p.0.abs_diff(median.0) {
            0
        } else {
            fresh.len() - 1
        };
        let dropped = fresh.remove(drop_idx);
        let (t_med, t_min, t_max, t_spread) = calc_median_and_spread(&fresh);
        if t_spread <= policy.max_divergence_bps.0 {
            rejected.push((
                dropped.venue.clone(),
                format!("trimmed outlier price ${}", dropped.price.0),
            ));
            return Ok(FairValueVerdict {
                status: FairValueStatus::DegradedOutlierTrimmed {
                    dropped_venues: vec![dropped.venue.clone()],
                },
                median_price: t_med,
                min_price: t_min,
                max_price: t_max,
                divergence_bps: Bps(t_spread),
                accepted_venues: fresh.iter().map(|q| q.venue.clone()).collect(),
                rejected_quotes: rejected,
            });
        }
    }

    Err(FairValueError::CircuitBreakerTripped {
        divergence_bps: spread_bps,
        max_divergence_bps: policy.max_divergence_bps.0,
        venues: fresh.iter().map(|q| q.venue.clone()).collect(),
    })
}
