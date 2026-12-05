use crate::types::SolanaPubkey;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const STANDARD_BUCKETS_USDC_MICRO: [u64; 4] =
    [25_000_000, 50_000_000, 100_000_000, 500_000_000];
pub const RECOMMENDED_SOL_GAS_LAMPORTS: u64 = 50_000_000; // 0.05 SOL

/// Verified US Treasury OFAC SDN Solana (`Digital Currency Address - SOL`) addresses
/// mirrored via `0xB10C/ofac-sanctioned-digital-currency-addresses` (`sanctioned_addresses_SOL.json`).
pub const EMBEDDED_OFAC_SOL_ADDRESSES: [&str; 4] = [
    "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi",
    "6wjqWWra8ombzaw6VHrG5xpQ972jCYF6bbHiFCbWmr4U",
    "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH",
    "FuCC7GoYwt5TsNTjWL23Xx9UKCvC18chjMEFPL3vJDCC",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ComplianceResult {
    Allowed { list_size: usize },
    Blocked { reason: String, matched_address: String },
    FlaggedUpstreamTaint { reason: String, tainted_counterparty: String },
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
    #[error("Withdrawal destination matches a wallet already clustered with the root wallet: {0}")]
    ClusteredExitForbidden(String),
    #[error("Invalid Solana recipient address: {0}")]
    InvalidRecipient(String),
}

/// Sanctions registry combining embedded US Treasury OFAC SDN SOL entries with dynamic updates.
#[derive(Debug, Clone, Default)]
pub struct SanctionsRegistry {
    blocked: HashSet<String>,
}

impl SanctionsRegistry {
    pub fn from_embedded_ofac() -> Self {
        let blocked = EMBEDDED_OFAC_SOL_ADDRESSES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        Self { blocked }
    }

    pub fn len(&self) -> usize {
        self.blocked.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocked.is_empty()
    }

    pub fn insert(&mut self, address: &str) -> bool {
        if let Ok(pk) = SolanaPubkey::parse(address) {
            self.blocked.insert(pk.to_string())
        } else {
            false
        }
    }

    /// Merges a JSON array of Solana addresses (matching `0xB10C/sanctioned_addresses_SOL.json`).
    pub fn merge_ofac_json(&mut self, json_str: &str) -> Result<usize, serde_json::Error> {
        let list: Vec<String> = serde_json::from_str(json_str)?;
        let mut added = 0;
        for addr in list {
            if self.insert(&addr) {
                added += 1;
            }
        }
        Ok(added)
    }

    /// Merges newline-delimited Solana addresses (matching `sanctioned_addresses_SOL.txt`).
    pub fn merge_ofac_txt(&mut self, txt: &str) -> usize {
        let mut added = 0;
        for line in txt.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if self.insert(trimmed) {
                added += 1;
            }
        }
        added
    }

    pub fn contains(&self, pubkey: &SolanaPubkey) -> bool {
        self.blocked.contains(pubkey.as_str())
    }

    pub fn screen_wallet(&self, pubkey: &str) -> ComplianceResult {
        let Ok(parsed) = SolanaPubkey::parse(pubkey) else {
            return ComplianceResult::InvalidAddress {
                reason: "Expected valid base58 32-byte Solana public key".to_string(),
            };
        };
        if self.contains(&parsed) {
            return ComplianceResult::Blocked {
                reason: "Wallet matched US Treasury OFAC SDN SOL list".to_string(),
                matched_address: parsed.to_string(),
            };
        }
        ComplianceResult::Allowed {
            list_size: self.blocked.len(),
        }
    }

    /// Screens both an SPL Associated Token Account (ATA) address AND its owning System Account,
    /// because OFAC designates root owners rather than derived ATA PDAs.
    pub fn screen_account_and_owner(
        &self,
        account: &str,
        owner: Option<&str>,
    ) -> ComplianceResult {
        let acct_res = self.screen_wallet(account);
        if !matches!(acct_res, ComplianceResult::Allowed { .. }) {
            return acct_res;
        }
        if let Some(owner_str) = owner {
            let owner_res = self.screen_wallet(owner_str);
            return match owner_res {
                ComplianceResult::Blocked { matched_address, .. } => ComplianceResult::Blocked {
                    reason: "SPL token account owner matched US Treasury OFAC SDN SOL list"
                        .to_string(),
                    matched_address,
                },
                other => other,
            };
        }
        acct_res
    }

    /// Screens both the wallet directly and its 1-hop upstream funding counterparties.
    pub fn screen_with_upstream(
        &self,
        pubkey: &str,
        upstream_counterparties: &[String],
    ) -> ComplianceResult {
        let direct = self.screen_wallet(pubkey);
        if !matches!(direct, ComplianceResult::Allowed { .. }) {
            return direct;
        }
        for cp in upstream_counterparties {
            if let Ok(parsed_cp) = SolanaPubkey::parse(cp) {
                if self.contains(&parsed_cp) {
                    return ComplianceResult::FlaggedUpstreamTaint {
                        reason: "Wallet has 1-hop interaction with OFAC-listed counterparty"
                            .to_string(),
                        tainted_counterparty: parsed_cp.to_string(),
                    };
                }
            }
        }
        direct
    }
}

pub fn is_valid_solana_pubkey(pubkey: &str) -> bool {
    SolanaPubkey::parse(pubkey).is_ok()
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
            warning: "Unique amounts weaken unlinkability; choose $25, $50, $100, or $500."
                .to_string(),
        }
    }
}

pub fn validate_exit_policy(
    root_wallet: &str,
    recipient: &str,
    known_root_cluster: &HashSet<String>,
) -> Result<(), ExitPolicyError> {
    let root = SolanaPubkey::parse(root_wallet)
        .map_err(|_| ExitPolicyError::InvalidRecipient(root_wallet.to_string()))?;
    let dest = SolanaPubkey::parse(recipient)
        .map_err(|_| ExitPolicyError::InvalidRecipient(recipient.to_string()))?;

    if root == dest {
        return Err(ExitPolicyError::DirectRootExitForbidden);
    }
    if known_root_cluster.contains(dest.as_str()) {
        return Err(ExitPolicyError::ClusteredExitForbidden(dest.to_string()));
    }
    Ok(())
}
