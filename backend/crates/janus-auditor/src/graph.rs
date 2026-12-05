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
    // Jupiter & World Programs + Canonical Mints
    "PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu",
    "5BUwFW4nRbftYTDMbgxykoFWqWHPzahFSNAaaaJtVKsq",
    "37hJBDnntwqhGbK7L6M1bLyvccj4u55CCUiLPdYkiqBN",
    "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4",
    "prediCtPZCttYMvm2W3PtxmMxLmT1dtN7riU6Cxh6tM",
    "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
    "So11111111111111111111111111111111111111112",
    "CASHx9KJUStyftLFWGvEVf59SGeG9sh5FfcnZMVPCASH",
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
    let is_relayed_pool_tx = tx
        .program_ids
        .iter()
        .any(|p| p == "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD")
        && tx.fee_payer.as_deref().map(is_public_infra).unwrap_or(false);

    // 1. CloseAccount rent sweep (fatal identity link even on relayed setups if destination is Root).
    for close in &tx.closed_accounts {
        if let Some(auth) = &close.authority {
            if auth == current_node {
                push_edge(
                    &mut edges,
                    current_node,
                    &close.destination,
                    tx,
                    ForensicLeakVector::CloseAccountRentSweep,
                    format!("CloseAccount swept rent from {} -> {}", close.closed_account, close.destination),
                );
            } else if close.destination == current_node {
                push_edge(
                    &mut edges,
                    current_node,
                    auth,
                    tx,
                    ForensicLeakVector::CloseAccountRentSweep,
                    format!("Received CloseAccount rent sweep from {} ({})", close.closed_account, auth),
                );
            }
        } else if close.destination == current_node {
            push_edge(
                &mut edges,
                current_node,
                &close.closed_account,
                tx,
                ForensicLeakVector::CloseAccountRentSweep,
                format!("Received CloseAccount rent sweep from {}", close.closed_account),
            );
        }
    }

    // 2. ATA Creation Rent Funding.
    for ata in &tx.ata_creations {
        if ata.funding_payer == current_node {
            push_edge(
                &mut edges,
                current_node,
                &ata.owner,
                tx,
                ForensicLeakVector::AtaCreationRentFunding,
                format!("Paid ATA creation rent for {}", ata.owner),
            );
        } else if ata.owner == current_node {
            push_edge(
                &mut edges,
                current_node,
                &ata.funding_payer,
                tx,
                ForensicLeakVector::AtaCreationRentFunding,
                format!("ATA rent funded by {}", ata.funding_payer),
            );
        }
    }

    // 3. SPL Token Owner collapse (preTokenBalances / postTokenBalances owners changing in same tx).
    let token_senders: Vec<&str> = tx
        .token_activities
        .iter()
        .filter(|t| t.post_raw_amount < t.pre_raw_amount && !is_public_infra(&t.owner))
        .map(|t| t.owner.as_str())
        .collect();
    let token_receivers: Vec<&str> = tx
        .token_activities
        .iter()
        .filter(|t| t.post_raw_amount > t.pre_raw_amount && !is_public_infra(&t.owner))
        .map(|t| t.owner.as_str())
        .collect();

    for &s in &token_senders {
        for &r in &token_receivers {
            if s == current_node {
                push_edge(
                    &mut edges,
                    current_node,
                    r,
                    tx,
                    ForensicLeakVector::SplTokenOwnerTransfer,
                    format!("SPL token owner transfer {s} -> {r}"),
                );
            } else if r == current_node {
                push_edge(
                    &mut edges,
                    current_node,
                    s,
                    tx,
                    ForensicLeakVector::SplTokenOwnerTransfer,
                    format!("SPL token owner receipt from {s}"),
                );
            }
        }
    }

    // For clean Privacy Cash pool withdraw transactions where relayer is fee payer, the pool
    // withdrawal tx intentionally touches only [relayer, pool, session]; ignore spurious intra-tx noise
    // beyond CloseAccount/ATA/SPL owner checks above unless another non-infra counterparty appears.
    if !is_relayed_pool_tx {
        // 4. Shared non-public fee payer.
        if let Some(fp) = &tx.fee_payer {
            if !is_public_infra(fp) {
                if fp != current_node {
                    push_edge(
                        &mut edges,
                        current_node,
                        fp,
                        tx,
                        ForensicLeakVector::SharedPrivateFeePayer,
                        format!("Transaction fee payer was private wallet {fp}"),
                    );
                } else {
                    for acct in &tx.static_accounts {
                        push_edge(
                            &mut edges,
                            current_node,
                            acct,
                            tx,
                            ForensicLeakVector::SharedPrivateFeePayer,
                            format!("Sponsored transaction fee for {acct}"),
                        );
                    }
                }
            }
        }

        // 5. Direct SOL balance delta pairs.
        let mut negs = Vec::new();
        let mut pos = Vec::new();
        for (acct, delta) in &tx.sol_balance_deltas {
            if is_public_infra(acct) {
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
                    push_edge(
                        &mut edges,
                        current_node,
                        r,
                        tx,
                        ForensicLeakVector::DirectSolTransfer,
                        format!("Direct SOL outflow from {s} -> {r}"),
                    );
                } else if *r == current_node {
                    push_edge(
                        &mut edges,
                        current_node,
                        s,
                        tx,
                        ForensicLeakVector::DirectSolTransfer,
                        format!("Direct SOL inflow from {s} -> {r}"),
                    );
                }
            }
        }
    }

    // 6. v0/v1 ALT loaded addresses overlap (catches counterparties hidden inside Address Lookup Tables).
    for alt_addr in tx.loaded_writable.iter().chain(tx.loaded_readonly.iter()) {
        push_edge(
            &mut edges,
            current_node,
            alt_addr,
            tx,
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
            grade: "F".to_string(),
        });
    }

    let max_hops = max_hops.clamp(1, 4);
    let sig_limit = max_sigs_per_node.clamp(1, 50);
    let max_nodes: usize = 150;

    let mut queue: VecDeque<(String, u8)> = VecDeque::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut parent_edge: HashMap<String, LinkEdge> = HashMap::new();
    let mut tx_cache: HashMap<String, ParsedTransactionV1> = HashMap::new();

    queue.push_back((session.clone(), 0));
    visited.insert(session.clone());

    let mut nodes_scanned: usize = 0;

    while let Some((current, depth)) = queue.pop_front() {
        if depth >= max_hops || visited.len() >= max_nodes {
            continue;
        }
        nodes_scanned += 1;

        let sigs = rpc.get_signatures_for_address(&current, sig_limit).await?;
        for s in sigs {
            if !tx_cache.contains_key(&s.signature) {
                let parsed = rpc.get_transaction_v1(&s.signature).await?;
                tx_cache.insert(s.signature.clone(), parsed);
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
                    grade: "F".to_string(),
                });
            }

            for edge in edges {
                let next_node = edge.to.clone();
                if visited.len() < max_nodes && visited.insert(next_node.clone()) {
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
        grade: "A+".to_string(),
    })
}
