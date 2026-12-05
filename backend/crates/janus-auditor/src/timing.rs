use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolAsset {
    Sol,
    Usdc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimingShieldAssessment {
    pub asset: PoolAsset,
    pub total_pool_notes: u64,
    pub post_deposit_new_notes: u64,
    pub seconds_waited: u64,
    pub bucket_standard: bool,
    pub tier: String,
    pub score_0_to_100: u8,
    pub warnings: Vec<String>,
}

/// Evaluates protection against timing and exact-amount correlation on the specific
/// per-asset Privacy Cash Merkle tree (`Sol` ~917k notes vs `Usdc` ~109k notes).
/// Emphasizes **post-deposit anonymity set growth (`delta_n`)** and wait window (`seconds_waited`).
pub fn compute_timing_shield(
    asset: PoolAsset,
    deposit_next_index: u64,
    current_next_index: u64,
    seconds_waited: u64,
    bucket_standard: bool,
) -> TimingShieldAssessment {
    let post_deposit_new_notes = current_next_index.saturating_sub(deposit_next_index);
    let mut score: u16 = 0;
    let mut warnings = Vec::new();

    // Base pool depth (up to 15 pts)
    score += match current_next_index {
        n if n >= 500_000 => 15,
        n if n >= 50_000 => 12,
        n if n >= 5_000 => 8,
        _ => 3,
    };

    // Post-deposit Delta-N growth (up to 40 pts — hardest real forensic defense!)
    score += match post_deposit_new_notes {
        d if d >= 50 => 40,
        d if d >= 20 => 32,
        d if d >= 10 => 24,
        d if d >= 5 => 15,
        d if d >= 1 => 6,
        _ => 0,
    };
    if post_deposit_new_notes < 5 {
        warnings.push(format!(
            "Only {post_deposit_new_notes} new {asset:?} notes entered after your deposit; wait for >=5 deposits."
        ));
    }

    // Time separation (up to 25 pts)
    score += match seconds_waited {
        s if s >= 600 => 25,
        s if s >= 180 => 18,
        s if s >= 60 => 10,
        s if s >= 15 => 4,
        _ => 0,
    };
    if seconds_waited < 60 {
        warnings.push(format!(
            "Withdrawal within {seconds_waited}s weakens time-window decorrelation; wait >=60s."
        ));
    }

    // Fixed bucket discipline (up to 20 pts)
    if bucket_standard {
        score += 20;
    } else {
        warnings.push("Non-standard amount breaks bucket blending; use $25, $50, $100, or $500.".into());
    }

    let capped = score.min(100) as u8;
    let tier = match capped {
        80..=100 => "Strong",
        55..=79 => "Moderate",
        _ => "Weak",
    }
    .to_string();

    TimingShieldAssessment {
        asset,
        total_pool_notes: current_next_index,
        post_deposit_new_notes,
        seconds_waited,
        bucket_standard,
        tier,
        score_0_to_100: capped,
        warnings,
    }
}
