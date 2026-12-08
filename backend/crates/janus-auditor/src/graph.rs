use janus_core::SolanaPubkey;
use janus_solana::{ParsedTransactionV1, RpcError, SolanaClusterRpc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// Well-known public Solana programs, relayers, mints, and shared pools that MUST NOT
/// create transitive graph links between otherwise independent traders.
pub const PUBLIC_INFRA_ADDRESSES: &[&str] = &[
    // Core Solana & Sysvars
    "11111111111111111111111111111111",
    "ComputeBudget111111111111111111111111111111",
    "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
    "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
    "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL",
    "SysvarRent111111111111111111111111111111111",
    "SysvarC1ock11111111111111111111111111111111",
    "Sysvar1nstructions1111111111111111111111111",
    // Privacy Cash Mainnet Pool & Known Public Relayer/Fee Accounts
    "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD",
    "HEN49U2ySJ85Vc78qprSW9y6mFDhs1NczRxyppNHjofe",
    "97rSMQUukMDjA7PYErccyx7ZxbHvSDaeXp2ig5BwSrTf",
    "2vV7xhCMWRrcLiwGoTaTRgvx98ku98TRJKPXhsS8jvBV",
    "6VVKJ44WTJGCksTGJHjf1kJWZaMf9Nswgj6w7Dtrw55D",
    "EWLATxsYVfC9asoDqUPvsFTkvKyFtHKFWfJ7WGigHaxp",
    "W97m2N12NdSgWu3bppYCPHdXNwz15SDUZNoD5jNFaqH",
    // Jupiter & World Programs + Canonical Mints + Shared Custodies & Oracles
    "LanderCPY8SMqLtqft8QHJSWe1efUTo8BSsqyGM6jXA",
    "Grr9WnZdcetQywtFXog81UhqmnJyvFhb4AT3ipw44mZP",
    "gasTzr94Pmp4Gf8vknQnqxeYxdgwFjbgdJa4msYRpnB",
    "61DFfeTKM7trxYcPQCM78bJ794ddZprZpAwAnLiwTpYH",
    "D8cy77BBepLMngZx6ZukaTff5hCt1HrWyKk3Hnd9oitf",
    "J1to1yufRnoWn81KYg1XkTWzmKjnYSnmE2VY8DGUJ9Qv",
    "jitodontfront11111111111JustUseJupiterU1tra",
    "PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu",
    // Phoenix Eternal, Ember & Global Vault / phUSD Infrastructure
    "EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih",
    "GdxfTLSsdSY37G6fZoYtdGDSfgFnbT2EmRpuePZxWShS",
    "EMBERpYNE6ehWmXymZZS2skiFmCa9V5dp14e1iduM5qy",
    "6ur7v6AXNpnHeEb6xuk7PyezvZ1i5GrgYyWZkNCpzbRz",
    "FKcEb4TdPDTRuMnQDpSEPQBcrm15S73xiUD6Qf8ZLUkq",
    "2zskx2iyCvb6Stg7RBZkt1f6MrF4dpYtMG3yMvKwqtUZ",
    "PhUsd11YkbjSaWjFncfAAmatntsjx3MgDR9B6g1ks3A",
    "csZXgw2G58hbiWc9ndxaxrQVYVvqdXgQzYLuznEzHJu",
    "2nHGAaEw3D5dd4hVueaUNoygkQFmoeKqRQWnSPqSMFUC",
    "HCrPXLByGqRh2szQi3gj7oRdRVBNi1gccAyn4CQCT3HK",
    "2U32rSzzrQS3eVmGHsnbw5kcqKF3wQXpHGd3hMq5YJok",
    "3c3NTwpg7yW91FxijkHBXwVH1xUifun3Z8TC5eW5Si3K",
    "E7SiexxG58CK5YHFU1yQv9UjdEMxSoTibFJMGVfCSzXH",
    "71Si24E4uc3oCaPbPZTozC1ptSNNqygjjebxSmErSsC2",
    "EVhkquLbfm5rDRXtZu9FoyDSXX5mYq2EYU6yD8zfKEqM",
    "5BUwFW4nRbftYTDMbgxykoFWqWHPzahFSNAaaaJtVKsq",
    "37hJBDnntwqhGbK7L6M1bLyvccj4u55CCUiLPdYkiqBN",
    "7xS2gz2bTp3fwCC7knJvUWTEU9Tycczu6VhJYKgi1wdz",
    "AQCGyheWPLeo6Qp9WpYS9m3Qj479t7R636N9ey1rEjEn",
    "5Pv3gM9JrFFH883SWAhvJC9RPYmo8UNxuFtv5bMMALkm",
    "G18jKKXQwBbrHeiK3C9MRXhkHsLHf7XgCSisykV46EZa",
    "4vkNeXiYEUizLdrpdPS1eC2mccyM4NUPRtERrk6ZETkk",
    "DdwY1ELc9rRK7xNL3hTXabSFBmVrTPpfsUZSv2Y3LL1U",
    "27G8MtK7VtTcCHkpASjSDdkWWYfoqT6ggEuKidVJidD4",
    "DoVEsk76QybCEHQGzkvYPWLQu9gzNoZZZt3TPiL597e",
    "rec5EKMGg6MxZYaMdyBfgwp4d5rB9T1VQH5pJv5LtFJ",
    "pythWSnswVUd12oZpeFP8e9CVaEqJg25g1Vtc2biRsT",
    "AddressLookupTab1e1111111111111111111111111",
    "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr",
    "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo",
    "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4",
    "prediCtPZCttYMvm2W3PtxmMxLmT1dtN7riU6Cxh6tM",
    "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
    "So11111111111111111111111111111111111111112",
    "CASHx9KJUStyftLFWGvEVf59SGeG9sh5FfcnZMVPCASH",
    // Canonical DEX / AMM / Bridge Programs & Settlement Cranks
    "DF1ow4tspfHX9JwWJsAb9epbkA8hmpSEAtxXy1V27QBH",
    "99vQwtBwYtrqqD9YSXbdum3KBdxPAVxYTaQ3cfnJSrN2",
    "LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo",
    "whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc",
    "CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK",
    "DDucv2DeUsTsg1rfAcWAnUSUVpqfdHEzxX66ARB2JYVg",
    "92DdV4cchZdfdWK6rGVQgB2JMSZJUH4yjBqpQV7yKEkc",
    "F7p3dFrjRTbtRp8FRF6qHLomXbKRBzpvBLjtQcfcgmNe",
    "7uTT8Xi5RWXzy7h9XL244GRgEycDYDhLjr3ZyNdXi8pZ",
    // Jito Public Validator Tip Accounts
    "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
    "HFqU5x63VTqvQss8hp11i4wVV8bD44PvwucfZ2bU7gRe",
    "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY",
    "ADaUMid9yfUytqMBgopwjb2DTLSokTSzL1zt6iGPaS49",
    "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh",
    "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt",
    "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL",
    "3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT",
];

pub const PUBLIC_VENUE_SWAP_PROGRAMS: &[&str] = &[
    "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4",
    "DF1ow4tspfHX9JwWJsAb9epbkA8hmpSEAtxXy1V27QBH",
    "prediCtPZCttYMvm2W3PtxmMxLmT1dtN7riU6Cxh6tM",
    "EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih",
    "EMBERpYNE6ehWmXymZZS2skiFmCa9V5dp14e1iduM5qy",
    "PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu",
    "99vQwtBwYtrqqD9YSXbdum3KBdxPAVxYTaQ3cfnJSrN2",
    "LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo",
    "whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc",
    "CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK",
];

fn is_public_venue_tx(tx: &ParsedTransactionV1) -> bool {
    tx.program_ids
        .iter()
        .any(|p| PUBLIC_VENUE_SWAP_PROGRAMS.contains(&p.as_str()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForensicLeakVector {
    DirectSolTransfer,
    SharedPrivateFeePayer,
    SplTokenOwnerTransfer,
    AtaCreationRentFunding,
    CloseAccountRentSweep,
    AltLoadedAccountOverlap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkEdge {
    pub from: String,
    pub to: String,
    pub signature: String,
    pub slot: u64,
    pub vector: ForensicLeakVector,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkabilityReport {
    pub root_wallet: String,
    pub session_wallet: String,
    pub linked: bool,
    pub hop_distance: Option<u8>,
    pub link_count: usize,
    pub vectors_triggered: Vec<ForensicLeakVector>,
    pub evidence_chain: Vec<LinkEdge>,
    pub offending_signatures: Vec<String>,
    pub nodes_scanned: usize,
    pub txs_inspected: usize,
    pub truncated: bool,
    #[serde(default)]
    pub neighbor_histories_sampled: bool,
    pub grade: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuditorError {
    #[error("Invalid wallet pubkey '{0}'")]
    InvalidWallet(String),
    #[error("Underlying RPC failure during forensic scan: {0}")]
    Rpc(#[from] RpcError),
}

pub fn is_public_infra(addr: &str) -> bool {
    PUBLIC_INFRA_ADDRESSES.contains(&addr)
}

fn push_edge(
    edges: &mut Vec<LinkEdge>,
    from: &str,
    to: &str,
    tx: &ParsedTransactionV1,
    vector: ForensicLeakVector,
    detail: String,
) {
    if from == to || is_public_infra(from) || is_public_infra(to) {
        return;
    }
    edges.push(LinkEdge {
        from: from.to_string(),
        to: to.to_string(),
        signature: tx.signature.clone(),
        slot: tx.slot,
        vector,
        detail,
    });
}

/// Extracts all candidate forensic link edges touching `current_node` from a v0/v1 transaction.
pub fn extract_tx_edges(current_node: &str, tx: &ParsedTransactionV1) -> Vec<LinkEdge> {
    let mut edges = Vec::new();
    let prog_set: HashSet<&str> = tx.program_ids.iter().map(|s| s.as_str()).collect();
    let push_filtered = |edges: &mut Vec<LinkEdge>,
                         from: &str,
                         to: &str,
                         vector: ForensicLeakVector,
                         detail: String| {
        if prog_set.contains(to) {
            return;
        }
        push_edge(edges, from, to, tx, vector, detail);
    };

    let is_relayed_pool_tx = tx
        .program_ids
        .iter()
        .any(|p| p == "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD")
        && tx.fee_payer.as_deref().map(is_public_infra).unwrap_or(false);

    // 1. CloseAccount rent sweep (fatal identity link even on relayed setups if destination is Root).
    for close in &tx.closed_accounts {
        let inferred_auth = close.authority.as_deref().or_else(|| {
            tx.token_activities
                .iter()
                .find(|t| t.token_account == close.closed_account && !t.owner.is_empty())
                .map(|t| t.owner.as_str())
        });
        if let Some(auth) = inferred_auth {
            if auth == current_node {
                push_filtered(
                    &mut edges,
                    current_node,
                    &close.destination,
                    ForensicLeakVector::CloseAccountRentSweep,
                    format!("CloseAccount swept rent from {} -> {}", close.closed_account, close.destination),
                );
            } else if close.destination == current_node {
                push_filtered(
                    &mut edges,
                    current_node,
                    auth,
                    ForensicLeakVector::CloseAccountRentSweep,
                    format!("Received CloseAccount rent sweep from {} ({})", close.closed_account, auth),
                );
            }
        } else if close.destination == current_node {
            push_filtered(
                &mut edges,
                current_node,
                &close.closed_account,
                ForensicLeakVector::CloseAccountRentSweep,
                format!("Received CloseAccount rent sweep from {}", close.closed_account),
            );
        }
    }

    // 2. ATA Creation Rent Funding.
    for ata in &tx.ata_creations {
        if ata.funding_payer == current_node {
            push_filtered(
                &mut edges,
                current_node,
                &ata.owner,
                ForensicLeakVector::AtaCreationRentFunding,
                format!("Paid ATA creation rent for {}", ata.owner),
            );
        } else if ata.owner == current_node {
            push_filtered(
                &mut edges,
                current_node,
                &ata.funding_payer,
                ForensicLeakVector::AtaCreationRentFunding,
                format!("ATA rent funded by {}", ata.funding_payer),
            );
        }
    }

    // 3. SPL Token Owner collapse (same-mint preTokenBalances / postTokenBalances owners changing in same tx).
    let token_senders: Vec<(&str, &str)> = tx
        .token_activities
        .iter()
        .filter(|t| t.post_raw_amount < t.pre_raw_amount && !is_public_infra(&t.owner))
        .map(|t| (t.owner.as_str(), t.mint.as_str()))
        .collect();
    let token_receivers: Vec<(&str, &str)> = tx
        .token_activities
        .iter()
        .filter(|t| t.post_raw_amount > t.pre_raw_amount && !is_public_infra(&t.owner))
        .map(|t| (t.owner.as_str(), t.mint.as_str()))
        .collect();

    for &(s, s_mint) in &token_senders {
        for &(r, r_mint) in &token_receivers {
            if s_mint != r_mint {
                continue;
            }
            if s == current_node {
                push_filtered(
                    &mut edges,
                    current_node,
                    r,
                    ForensicLeakVector::SplTokenOwnerTransfer,
                    format!("SPL token owner transfer {s} -> {r}"),
                );
            } else if r == current_node {
                push_filtered(
                    &mut edges,
                    current_node,
                    s,
                    ForensicLeakVector::SplTokenOwnerTransfer,
                    format!("SPL token owner receipt from {s}"),
                );
            }
        }
    }

    let token_acct_set: HashSet<&str> = tx
        .token_activities
        .iter()
        .map(|t| t.token_account.as_str())
        .collect();

    // For clean Privacy Cash pool withdraw transactions where relayer is fee payer, the pool
    // withdrawal tx intentionally touches only [relayer, pool, session]; ignore spurious intra-tx noise
    // beyond CloseAccount/ATA/SPL owner checks above unless another non-infra counterparty appears.
    if !is_relayed_pool_tx {
        // 4. Shared non-public fee payer.
        if let Some(fp) = &tx.fee_payer {
            if !is_public_infra(fp) {
                if fp != current_node {
                    push_filtered(
                        &mut edges,
                        current_node,
                        fp,
                        ForensicLeakVector::SharedPrivateFeePayer,
                        format!("Transaction fee payer was private wallet {fp}"),
                    );
                } else if !is_public_venue_tx(tx) {
                    let active_counterparties: HashSet<&str> = tx
                        .sol_balance_deltas
                        .iter()
                        .map(|(a, _)| a.as_str())
                        .chain(tx.token_activities.iter().map(|t| t.owner.as_str()))
                        .chain(tx.ata_creations.iter().map(|a| a.owner.as_str()))
                        .chain(tx.closed_accounts.iter().map(|c| c.destination.as_str()))
                        .collect();
                    for acct in &tx.static_accounts {
                        if token_acct_set.contains(acct.as_str()) {
                            continue;
                        }
                        if !active_counterparties.is_empty() && !active_counterparties.contains(acct.as_str()) {
                            continue;
                        }
                        push_filtered(
                            &mut edges,
                            current_node,
                            acct,
                            ForensicLeakVector::SharedPrivateFeePayer,
                            format!("Sponsored transaction fee for {acct}"),
                        );
                    }
                }
            }
        }

        // 5. Direct SOL balance delta pairs (skip SPL token accounts handled via owners in Vectors 1-3).
        let mut negs = Vec::new();
        let mut pos = Vec::new();
        for (acct, delta) in &tx.sol_balance_deltas {
            if is_public_infra(acct) || prog_set.contains(acct.as_str()) || token_acct_set.contains(acct.as_str()) {
                continue;
            }
            if *delta < 0 {
                negs.push((acct.as_str(), *delta));
            } else if *delta > 0 {
                pos.push((acct.as_str(), *delta));
            }
        }
        for (s, _) in &negs {
            for (r, _) in &pos {
                if *s == current_node {
                    push_filtered(
                        &mut edges,
                        current_node,
                        r,
                        ForensicLeakVector::DirectSolTransfer,
                        format!("Direct SOL outflow from {s} -> {r}"),
                    );
                } else if *r == current_node {
                    push_filtered(
                        &mut edges,
                        current_node,
                        s,
                        ForensicLeakVector::DirectSolTransfer,
                        format!("Direct SOL inflow from {s} -> {r}"),
                    );
                }
            }
        }
    }

    // 6. v0/v1 ALT writable loaded addresses overlap (catches counterparties in writable ALT slots
    // while ignoring shared read-only pool/custody/oracle PDAs).
    for alt_addr in &tx.loaded_writable {
        push_filtered(
            &mut edges,
            current_node,
            alt_addr,
            ForensicLeakVector::AltLoadedAccountOverlap,
            format!("Co-appeared with {alt_addr} inside v0/v1 ALT loadedAddresses"),
        );
    }

    edges
}

/// Runs a 6-vector forensic BFS graph audit between `session_wallet` and `root_wallet`.
pub async fn audit_unlinkability(
    rpc: &dyn SolanaClusterRpc,
    root_wallet: &str,
    session_wallet: &str,
    max_hops: u8,
    max_sigs_per_node: usize,
) -> Result<LinkabilityReport, AuditorError> {
    let root = SolanaPubkey::parse(root_wallet)
        .map_err(|_| AuditorError::InvalidWallet(root_wallet.to_string()))?
        .to_string();
    let session = SolanaPubkey::parse(session_wallet)
        .map_err(|_| AuditorError::InvalidWallet(session_wallet.to_string()))?
        .to_string();

    if root == session {
        return Ok(LinkabilityReport {
            root_wallet: root,
            session_wallet: session,
            linked: true,
            hop_distance: Some(0),
            link_count: 1,
            vectors_triggered: vec![],
            evidence_chain: vec![],
            offending_signatures: vec![],
            nodes_scanned: 1,
            txs_inspected: 0,
            truncated: false,
            neighbor_histories_sampled: false,
            grade: "F".to_string(),
        });
    }

    let max_hops = max_hops.clamp(1, 4);
    let sig_limit = max_sigs_per_node.clamp(1, 50);
    let max_nodes: usize = 150;
    const MAX_TXS_INSPECTED: usize = 100;

    let mut queue: VecDeque<(String, u8)> = VecDeque::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut parent_edge: HashMap<String, LinkEdge> = HashMap::new();
    let mut tx_cache: HashMap<String, ParsedTransactionV1> = HashMap::new();

    queue.push_back((session.clone(), 0));
    visited.insert(session.clone());

    let mut nodes_scanned: usize = 0;
    let mut truncated = false;
    let mut neighbor_histories_sampled = false;

    'bfs: while let Some((current, depth)) = queue.pop_front() {
        if depth >= max_hops {
            continue;
        }
        if depth > 0 && tx_cache.len() >= MAX_TXS_INSPECTED {
            truncated = true;
            break 'bfs;
        }
        nodes_scanned += 1;

        let mut sigs = rpc.get_signatures_for_address(&current, sig_limit).await?;
        if depth == 0 && sigs.len() == sig_limit {
            let mut before = sigs.last().map(|s| s.signature.clone());
            let mut hit_cap = true;
            for _page in 0..3 {
                let Some(cursor) = before.as_deref() else {
                    hit_cap = false;
                    break;
                };
                let more = rpc
                    .get_signatures_for_address_before(&current, sig_limit, Some(cursor))
                    .await?;
                if more.is_empty() {
                    hit_cap = false;
                    break;
                }
                let got = more.len();
                before = more.last().map(|s| s.signature.clone());
                sigs.extend(more);
                if got < sig_limit {
                    hit_cap = false;
                    break;
                }
            }
            if hit_cap {
                truncated = true;
            }
        } else if depth > 0 && sigs.len() == sig_limit {
            neighbor_histories_sampled = true;
        }

        for s in sigs {
            if !tx_cache.contains_key(&s.signature) {
                if depth > 0 && tx_cache.len() >= MAX_TXS_INSPECTED {
                    truncated = true;
                    break 'bfs;
                }
                if depth > 0 && tx_cache.len() >= 8 {
                    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                }
                match rpc.get_transaction_v1(&s.signature).await {
                    Ok(parsed) => {
                        tx_cache.insert(s.signature.clone(), parsed);
                    }
                    Err(RpcError::ParseError(_)) => continue,
                    Err(e) => return Err(e.into()),
                }
            }
            let tx = &tx_cache[&s.signature];
            let edges = extract_tx_edges(&current, tx);
            if let Some(root_edge) = edges.iter().find(|e| e.to == root) {
                let all_direct_vectors: Vec<ForensicLeakVector> = edges
                    .iter()
                    .filter(|e| e.to == root)
                    .map(|e| e.vector)
                    .collect();
                parent_edge.insert(root.clone(), root_edge.clone());
                // Reconstruct shortest evidence chain from `session` -> `root`.
                let mut chain = Vec::new();
                let mut cursor = root.clone();
                while let Some(e) = parent_edge.get(&cursor) {
                    chain.push(e.clone());
                    cursor = e.from.clone();
                    if cursor == session {
                        break;
                    }
                }
                chain.reverse();

                let mut vectors_set = Vec::new();
                let mut off_sigs = Vec::new();
                for e in &chain {
                    if !vectors_set.contains(&e.vector) {
                        vectors_set.push(e.vector);
                    }
                    if !off_sigs.contains(&e.signature) {
                        off_sigs.push(e.signature.clone());
                    }
                }
                for v in all_direct_vectors {
                    if !vectors_set.contains(&v) {
                        vectors_set.push(v);
                    }
                }

                let hop_distance = chain.len() as u8;
                let link_count = chain.len();
                return Ok(LinkabilityReport {
                    root_wallet: root,
                    session_wallet: session,
                    linked: true,
                    hop_distance: Some(hop_distance),
                    link_count,
                    vectors_triggered: vectors_set,
                    evidence_chain: chain,
                    offending_signatures: off_sigs,
                    nodes_scanned,
                    txs_inspected: tx_cache.len(),
                    truncated,
                    neighbor_histories_sampled,
                    grade: "F".to_string(),
                });
            }

            let venue_tx = is_public_venue_tx(tx);
            for edge in edges {
                if venue_tx
                    && !matches!(
                        edge.vector,
                        ForensicLeakVector::SharedPrivateFeePayer
                            | ForensicLeakVector::AtaCreationRentFunding
                    )
                {
                    continue;
                }
                let next_node = edge.to.clone();
                if visited.contains(&next_node) {
                    continue;
                }
                if visited.len() >= max_nodes {
                    truncated = true;
                    continue;
                }
                if visited.insert(next_node.clone()) {
                    parent_edge.insert(next_node.clone(), edge);
                    queue.push_back((next_node, depth + 1));
                }
            }
        }
    }

    Ok(LinkabilityReport {
        root_wallet: root,
        session_wallet: session,
        linked: false,
        hop_distance: None,
        link_count: 0,
        vectors_triggered: vec![],
        evidence_chain: vec![],
        offending_signatures: vec![],
        nodes_scanned,
        txs_inspected: tx_cache.len(),
        truncated,
        neighbor_histories_sampled,
        grade: if truncated {
            "B (partial)".to_string()
        } else {
            "A+".to_string()
        },
    })
}
