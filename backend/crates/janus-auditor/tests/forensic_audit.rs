use async_trait::async_trait;
use janus_auditor::{
    audit_unlinkability, compute_timing_shield, ForensicLeakVector, PoolAsset,
};
use janus_solana::{
    AtaCreationEvent, CloseAccountEvent, ParsedTransactionV1, RpcError, SigInfo,
    SimulateTxResult, SolanaClusterRpc, TokenAccountActivity,
};
use std::collections::HashMap;

struct MockClusterRpc {
    sigs: HashMap<String, Vec<SigInfo>>,
    txs: HashMap<String, ParsedTransactionV1>,
}

#[async_trait]
impl SolanaClusterRpc for MockClusterRpc {
    async fn get_signatures_for_address(
        &self,
        address: &str,
        limit: usize,
    ) -> Result<Vec<SigInfo>, RpcError> {
        Ok(self
            .sigs
            .get(address)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(limit)
            .collect())
    }

    async fn get_transaction_v1(&self, signature: &str) -> Result<ParsedTransactionV1, RpcError> {
        self.txs
            .get(signature)
            .cloned()
            .ok_or_else(|| RpcError::ParseError(format!("missing mock tx {signature}")))
    }

    async fn get_account_info_base64(&self, _address: &str) -> Result<Option<Vec<u8>>, RpcError> {
        Ok(None)
    }

    async fn simulate_transaction_base64(&self, _tx_base64: &str) -> Result<SimulateTxResult, RpcError> {
        Ok(SimulateTxResult {
            err: None,
            units_consumed: Some(10_000),
            logs: vec![],
        })
    }

    async fn get_latest_blockhash(&self) -> Result<(String, u64), RpcError> {
        Ok(("11111111111111111111111111111111".into(), 100))
    }
}

fn empty_tx(sig: &str, fee_payer: &str) -> ParsedTransactionV1 {
    ParsedTransactionV1 {
        signature: sig.into(),
        slot: 380_000_000,
        block_time: Some(1_796_500_000),
        version: "0".into(),
        succeeded: true,
        fee_lamports: 5000,
        compute_units_consumed: Some(25_000),
        fee_payer: Some(fee_payer.into()),
        static_accounts: vec![fee_payer.into()],
        loaded_writable: vec![],
        loaded_readonly: vec![],
        program_ids: vec![],
        sol_balance_deltas: vec![],
        token_activities: vec![],
        ata_creations: vec![],
        closed_accounts: vec![],
    }
}

fn add_sig(sigs: &mut HashMap<String, Vec<SigInfo>>, addr: &str, sig: &str) {
    sigs.entry(addr.into()).or_default().push(SigInfo {
        signature: sig.into(),
        slot: 380_000_000,
        block_time: Some(1_796_500_000),
        err: None,
    });
}

#[tokio::test]
async fn detects_all_six_real_solana_forensic_leak_vectors() {
    let alice = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD"; // wait: avoid public infra! Use normal pubkey:
    let _ = alice;
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";

    // 1. Direct SOL transfer
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        add_sig(&mut sigs, session, "SigDirect");
        let mut tx = empty_tx("SigDirect", root);
        tx.sol_balance_deltas = vec![(root.into(), -50_000_000), (session.into(), 50_000_000)];
        txs.insert("SigDirect".into(), tx);
        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
        assert!(rep.linked);
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::DirectSolTransfer));
    }

    // 2. Shared Private Fee Payer (0 SOL sent to session!)
    {
        let sponsor = "FuCC7GoYwt5TsNTjWL23Xx9UKCvC18chjMEFPL3vJDCC";
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        add_sig(&mut sigs, session, "SigSponsor1");
        add_sig(&mut sigs, sponsor, "SigSponsor1");
        add_sig(&mut sigs, sponsor, "SigSponsor2");
        let tx1 = empty_tx("SigSponsor1", sponsor);
        let mut tx2 = empty_tx("SigSponsor2", root);
        tx2.static_accounts.push(sponsor.into());
        tx2.sol_balance_deltas = vec![(root.into(), -100), (sponsor.into(), 100)];
        txs.insert("SigSponsor1".into(), tx1);
        txs.insert("SigSponsor2".into(), tx2);
        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
        assert!(rep.linked);
        assert_eq!(rep.hop_distance, Some(2));
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::SharedPrivateFeePayer));
    }

    // 3. SPL Token Owner transfer (0 SOL delta between wallets!)
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        add_sig(&mut sigs, session, "SigSpl");
        let mut tx = empty_tx("SigSpl", "6wjqWWra8ombzaw6VHrG5xpQ972jCYF6bbHiFCbWmr4U");
        tx.token_activities = vec![
            TokenAccountActivity {
                token_account: "AtaRoot11111111111111111111111111111111111".into(),
                owner: root.into(),
                mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
                pre_raw_amount: 100_000_000,
                post_raw_amount: 50_000_000,
            },
            TokenAccountActivity {
                token_account: "AtaSess11111111111111111111111111111111111".into(),
                owner: session.into(),
                mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
                pre_raw_amount: 0,
                post_raw_amount: 50_000_000,
            },
        ];
        txs.insert("SigSpl".into(), tx);
        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
        assert!(rep.linked);
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::SplTokenOwnerTransfer));
    }

    // 4. ATA Creation Rent Funding
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        add_sig(&mut sigs, session, "SigAtaFund");
        let mut tx = empty_tx("SigAtaFund", "97rSMQUukMDjA7PYErccyx7ZxbHvSDaeXp2ig5BwSrTf");
        tx.ata_creations = vec![AtaCreationEvent {
            funding_payer: root.into(),
            new_ata: "AtaSess11111111111111111111111111111111111".into(),
            owner: session.into(),
            mint: None,
        }];
        txs.insert("SigAtaFund".into(), tx);
        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
        assert!(rep.linked);
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::AtaCreationRentFunding));
    }

    // 5. CloseAccount Rent Sweep
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        add_sig(&mut sigs, session, "SigCloseSweep");
        let mut tx = empty_tx("SigCloseSweep", session);
        tx.closed_accounts = vec![CloseAccountEvent {
            closed_account: "TempAta1111111111111111111111111111111111111".into(),
            destination: root.into(),
            authority: Some(session.into()),
        }];
        txs.insert("SigCloseSweep".into(), tx);
        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
        assert!(rep.linked);
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::CloseAccountRentSweep));
    }

    // 6. ALT loadedAddresses overlap
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        add_sig(&mut sigs, session, "SigAltOverlap");
        let mut tx = empty_tx("SigAltOverlap", session);
        tx.loaded_writable = vec![root.into()];
        txs.insert("SigAltOverlap".into(), tx);
        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
        assert!(rep.linked);
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::AltLoadedAccountOverlap));
    }
}

#[tokio::test]
async fn clean_privacy_cash_relayed_session_returns_grade_a_plus_and_timing_shield_checks_delta_n() {
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";
    let pool = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD";
    let relayer = "97rSMQUukMDjA7PYErccyx7ZxbHvSDaeXp2ig5BwSrTf";
    let jup_perps = "PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu";

    let mut sigs = HashMap::new();
    add_sig(&mut sigs, session, "SigPcWithdraw");
    add_sig(&mut sigs, session, "SigPerpsTrade");

    let mut txs = HashMap::new();
    let mut tx_wd = empty_tx("SigPcWithdraw", relayer);
    tx_wd.program_ids = vec![pool.into()];
    tx_wd.static_accounts = vec![relayer.into(), pool.into(), session.into()];
    tx_wd.sol_balance_deltas = vec![(relayer.into(), -50_000_000), (session.into(), 50_000_000)];
    txs.insert("SigPcWithdraw".into(), tx_wd);

    let mut tx_perp = empty_tx("SigPerpsTrade", session);
    tx_perp.program_ids = vec![jup_perps.into()];
    tx_perp.static_accounts = vec![session.into(), jup_perps.into()];
    txs.insert("SigPerpsTrade".into(), tx_perp);

    let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25).await.unwrap();
    assert!(!rep.linked);
    assert_eq!(rep.hop_distance, None);
    assert_eq!(rep.link_count, 0);
    assert_eq!(rep.grade, "A+");

    // Timing shield strictly checks post-deposit Delta-N on the specific token tree (USDC 109k vs SOL 917k).
    let instant_weak = compute_timing_shield(PoolAsset::Usdc, 109_758, 109_758, 2, false);
    assert_eq!(instant_weak.tier, "Weak");
    assert!(!instant_weak.warnings.is_empty());

    let matured_strong = compute_timing_shield(PoolAsset::Usdc, 109_700, 109_758, 600, true);
    assert_eq!(matured_strong.tier, "Strong");
    assert!(matured_strong.score_0_to_100 >= 80);
    assert!(matured_strong.warnings.is_empty());
}

#[tokio::test]
async fn ignores_jupiter_custodies_in_alts_cross_mint_spl_and_pruned_txs() {
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";
    let other_trader = "FuCC7GoYwt5TsNTjWL23Xx9UKCvC18chjMEFPL3vJDCC";

    let mut sigs = HashMap::new();
    add_sig(&mut sigs, session, "SigJupTrade");
    add_sig(&mut sigs, session, "SigPruned"); // missing from txs map -> must not abort scan

    let mut txs = HashMap::new();
    let mut tx = empty_tx("SigJupTrade", session);
    tx.program_ids = vec![
        "PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu".into(),
        "DoVEsk76QybCEHQGzkvYPWLQu9gzNoZZZt3TPiL597e".into(),
    ];
    tx.loaded_readonly = vec![
        "7xS2gz2bTp3fwCC7knJvUWTEU9Tycczu6VhJYKgi1wdz".into(), // SOL custody
        root.into(),                                            // even if readonly ALT has unrelated keys
    ];
    // Cross-mint activity (session spent SOL, unrelated other_trader gained USDC in same swap/AMM)
    tx.token_activities = vec![
        TokenAccountActivity {
            token_account: "AtaSessWsol11111111111111111111111111111111".into(),
            owner: session.into(),
            mint: "So11111111111111111111111111111111111111112".into(),
            pre_raw_amount: 1_000_000_000,
            post_raw_amount: 0,
        },
        TokenAccountActivity {
            token_account: "AtaOtherUsdc1111111111111111111111111111111".into(),
            owner: other_trader.into(),
            mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
            pre_raw_amount: 0,
            post_raw_amount: 50_000_000,
        },
    ];
    txs.insert("SigJupTrade".into(), tx);

    let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25)
        .await
        .expect("pruned single tx must be skipped cleanly");
    assert!(!rep.linked);
    assert_eq!(rep.grade, "A+");
}
