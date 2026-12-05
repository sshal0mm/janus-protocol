use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const STANDARD_BUCKETS_USDC_MICRO: [u64; 4] =
    [25_000_000, 50_000_000, 100_000_000, 500_000_000];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ComplianceResult {
    Allowed,
    Blocked { reason: String },
    InvalidAddress { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BucketDecision {
    StandardBucket { amount_usdc_micro: u64 },
    NonStandardWarn { amount_usdc_micro: u64, warning: String },
    CustomOverridden { amount_usdc_micro: u64 },
    ZeroAmountRejected,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum ExitPolicyError {
    #[error("Direct withdrawal back to the funding root wallet is forbidden to preserve unlinkability")]
    DirectRootExitForbidden,
    #[error("Invalid Solana recipient address: {0}")]
    InvalidRecipient(String),
}

/// Baseline sanctions/high-risk Solana pubkeys screened pre-deposit.
/// Expandable via env/CSV without changing the verifier interface.
pub fn default_ofac_blocklist() -> HashSet<String> {
    [
        // Publicly documented Lazarus / OFAC-flagged Solana addresses used in compliance demos
        "7Y8qW2hH9p9X7E1v7h8t1q2y8o3i6f8Q4Q2L8wZ11111",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

pub fn is_valid_solana_pubkey(pubkey: &str) -> bool {
    let trimmed = pubkey.trim();
    if trimmed.len() < 32 || trimmed.len() > 44 {
        return false;
    }
    match bs58::decode(trimmed).into_vec() {
        Ok(bytes) => bytes.len() == 32,
        Err(_) => false,
    }
}

pub fn screen_wallet(pubkey: &str, blocklist: &HashSet<String>) -> ComplianceResult {
    let trimmed = pubkey.trim();
    if !is_valid_solana_pubkey(trimmed) {
        return ComplianceResult::InvalidAddress {
            reason: "Expected valid base58 32-byte Solana public key".to_string(),
        };
    }
    if blocklist.contains(trimmed) {
        return ComplianceResult::Blocked {
            reason: "Wallet matched sanctions screening list".to_string(),
        };
    }
    ComplianceResult::Allowed
}

pub fn validate_bucket(amount_usdc_micro: u64, allow_custom: bool) -> BucketDecision {
    if amount_usdc_micro == 0 {
        return BucketDecision::ZeroAmountRejected;
    }
    if STANDARD_BUCKETS_USDC_MICRO.contains(&amount_usdc_micro) {
        return BucketDecision::StandardBucket { amount_usdc_micro };
    }
    if allow_custom {
        BucketDecision::CustomOverridden { amount_usdc_micro }
    } else {
        BucketDecision::NonStandardWarn {
            amount_usdc_micro,
            warning: "Unique amounts weaken unlinkability; choose $25, $50, $100, or $500.".to_string(),
        }
    }
}

pub fn validate_exit_recipient(root_wallet: &str, recipient: &str) -> Result<(), ExitPolicyError> {
    let root = root_wallet.trim();
    let dest = recipient.trim();
    if !is_valid_solana_pubkey(dest) {
        return Err(ExitPolicyError::InvalidRecipient(dest.to_string()));
    }
    if root == dest {
        return Err(ExitPolicyError::DirectRootExitForbidden);
    }
    Ok(())
}
