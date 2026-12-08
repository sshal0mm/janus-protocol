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

    async fn get_signatures_for_address_before(
        &self,
        address: &str,
        limit: usize,
        before: Option<&str>,
    ) -> Result<Vec<SigInfo>, RpcError> {
        let all = self.sigs.get(address).cloned().unwrap_or_default();
        let start = match before {
            Some(cursor) => match all.iter().position(|s| s.signature == cursor) {
                Some(pos) => pos + 1,
                None => return Ok(Vec::new()),
            },
            None => 0,
        };
        Ok(all.into_iter().skip(start).take(limit).collect())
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

#[test]
fn recognizes_jupiter_ultra_gasless_infra_addresses() {
    for addr in [
        "Grr9WnZdcetQywtFXog81UhqmnJyvFhb4AT3ipw44mZP",
        "gasTzr94Pmp4Gf8vknQnqxeYxdgwFjbgdJa4msYRpnB",
        "61DFfeTKM7trxYcPQCM78bJ794ddZprZpAwAnLiwTpYH",
        "EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih",
        "EMBERpYNE6ehWmXymZZS2skiFmCa9V5dp14e1iduM5qy",
        "6ur7v6AXNpnHeEb6xuk7PyezvZ1i5GrgYyWZkNCpzbRz",
        "FKcEb4TdPDTRuMnQDpSEPQBcrm15S73xiUD6Qf8ZLUkq",
        "PhUsd11YkbjSaWjFncfAAmatntsjx3MgDR9B6g1ks3A",
    ] {
        assert!(
            janus_auditor::is_public_infra(addr),
            "{addr} must be whitelisted as public infra"
        );
    }
}

#[tokio::test]
async fn shared_phoenix_and_ember_infra_does_not_create_false_links() {
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";
    let ember_vault = "FKcEb4TdPDTRuMnQDpSEPQBcrm15S73xiUD6Qf8ZLUkq";
    let phx_vault = "csZXgw2G58hbiWc9ndxaxrQVYVvqdXgQzYLuznEzHJu";

    let mut sigs = HashMap::new();
    add_sig(&mut sigs, session, "SigPhxDeposit");
    add_sig(&mut sigs, ember_vault, "SigRootDeposit");

    let mut txs = HashMap::new();
    let mut tx_s = empty_tx("SigPhxDeposit", session);
    tx_s.program_ids = vec![
        "EMBERpYNE6ehWmXymZZS2skiFmCa9V5dp14e1iduM5qy".into(),
        "EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih".into(),
    ];
    tx_s.sol_balance_deltas = vec![(session.into(), -5000), (ember_vault.into(), 5000)];
    tx_s.loaded_writable = vec![phx_vault.into()];
    txs.insert("SigPhxDeposit".into(), tx_s);

    let mut tx_r = empty_tx("SigRootDeposit", root);
    tx_r.sol_balance_deltas = vec![(root.into(), -5000), (ember_vault.into(), 5000)];
    txs.insert("SigRootDeposit".into(), tx_r);

    let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25)
        .await
        .unwrap();
    assert!(!rep.linked);
    assert!(!rep.truncated);
    assert_eq!(rep.grade, "A+");
}

#[tokio::test]
async fn truncated_unlinked_bfs_downgrades_grade_from_a_plus() {
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";
    let counterparties = [
        "6wjqWWra8ombzaw6VHrG5xpQ972jCYF6bbHiFCbWmr4U",
        "FuCC7GoYwt5TsNTjWL23Xx9UKCvC18chjMEFPL3vJDCC",
        "HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX",
    ];

    let mut sigs = HashMap::new();
    let mut txs = HashMap::new();

    for (idx, cp) in counterparties.iter().enumerate() {
        let seed_sig = format!("SigSeed_{idx}");
        add_sig(&mut sigs, session, &seed_sig);
        let mut seed_tx = empty_tx(&seed_sig, session);
        seed_tx.sol_balance_deltas = vec![(session.into(), -1_000_000), ((*cp).into(), 1_000_000)];
        txs.insert(seed_sig, seed_tx);

        // 50 txs per depth-1 counterparty (150 total > MAX_TXS_INSPECTED = 100).
        for i in 0..50 {
            let sig = format!("SigCp_{idx}_{i}");
            add_sig(&mut sigs, cp, &sig);
            txs.insert(sig.clone(), empty_tx(&sig, cp));
        }
    }

    let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 50)
        .await
        .unwrap();
    assert!(!rep.linked);
    assert!(rep.truncated);
    assert_eq!(rep.grade, "B (partial)");
}

#[tokio::test]
async fn dex_swap_amm_pools_do_not_truncate_while_private_fee_payer_still_caught() {
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";
    let unknown_amm_pool_owner = "8oB8cJ2Y3yL9U6M7q8pR4vN2zT5wX1kD3hF9gS7mQ6aB";
    let private_sponsor = "FuCC7GoYwt5TsNTjWL23Xx9UKCvC18chjMEFPL3vJDCC";

    // Sub-case A: swap via JUP6 with an unknown AMM pool owner holding 120 unrelated txs
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();

        add_sig(&mut sigs, session, "SigJupSwap");
        let mut swap_tx = empty_tx("SigJupSwap", session);
        swap_tx.program_ids = vec!["JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4".into()];
        swap_tx.static_accounts.push(unknown_amm_pool_owner.into());
        swap_tx.token_activities = vec![
            TokenAccountActivity {
                token_account: "AtaSess11111111111111111111111111111111111".into(),
                owner: session.into(),
                mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
                pre_raw_amount: 1_000_000,
                post_raw_amount: 0,
            },
            TokenAccountActivity {
                token_account: "AtaPool11111111111111111111111111111111111".into(),
                owner: unknown_amm_pool_owner.into(),
                mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
                pre_raw_amount: 0,
                post_raw_amount: 1_000_000,
            },
        ];
        txs.insert("SigJupSwap".into(), swap_tx);

        for i in 0..120 {
            let sig = format!("SigPoolNoise_{i}");
            add_sig(&mut sigs, unknown_amm_pool_owner, &sig);
            txs.insert(sig.clone(), empty_tx(&sig, unknown_amm_pool_owner));
        }

        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 50)
            .await
            .unwrap();
        assert!(!rep.linked);
        assert!(!rep.truncated);
        assert_eq!(rep.grade, "A+");
    }

    // Sub-case B: swap via JUP6 with a private fee-payer funded by root -> still caught
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();

        add_sig(&mut sigs, session, "SigSponsoredSwap");
        let mut swap_tx = empty_tx("SigSponsoredSwap", private_sponsor);
        swap_tx.program_ids = vec!["JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4".into()];
        swap_tx.static_accounts = vec![private_sponsor.into(), session.into()];
        txs.insert("SigSponsoredSwap".into(), swap_tx);

        add_sig(&mut sigs, private_sponsor, "SigFundSponsor");
        let mut fund_tx = empty_tx("SigFundSponsor", root);
        fund_tx.static_accounts = vec![root.into(), private_sponsor.into()];
        fund_tx.sol_balance_deltas = vec![(root.into(), -1000), (private_sponsor.into(), 1000)];
        txs.insert("SigFundSponsor".into(), fund_tx);

        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 50)
            .await
            .unwrap();
        assert!(rep.linked);
        assert_eq!(rep.hop_distance, Some(2));
        assert_eq!(rep.grade, "F");
        assert!(rep.vectors_triggered.contains(&ForensicLeakVector::SharedPrivateFeePayer));
    }
}

#[tokio::test]
async fn busy_shield_exceeding_page_cap_sets_truncated_and_downgrades_from_a_plus() {
    let root = "42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi";
    let session = "Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH";

    // Sub-case A: busy Shield exceeding the 4-page cap (>100 txs) downgrades to B (partial)
    {
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();
        for i in 0..105 {
            let sig = format!("BusySig{i:03}");
            add_sig(&mut sigs, session, &sig);
            txs.insert(sig.clone(), empty_tx(&sig, session));
        }

        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25)
            .await
            .unwrap();
        assert!(!rep.linked);
        assert!(rep.truncated);
        assert!(!rep.neighbor_histories_sampled);
        assert_eq!(rep.grade, "B (partial)");
    }

    // Sub-case B: complete Shield + sampled depth-1 neighbor (== sig_limit, < 100 total txs) keeps A+
    {
        let neighbor = "FuCC7GoYwt5TsNTjWL23Xx9UKCvC18chjMEFPL3vJDCC";
        let mut sigs = HashMap::new();
        let mut txs = HashMap::new();

        add_sig(&mut sigs, session, "SigSeedNeighbor");
        let mut seed_tx = empty_tx("SigSeedNeighbor", session);
        seed_tx.sol_balance_deltas = vec![(session.into(), -1_000_000), (neighbor.into(), 1_000_000)];
        txs.insert("SigSeedNeighbor".into(), seed_tx);

        for i in 0..25 {
            let sig = format!("SigNeighbor_{i:02}");
            add_sig(&mut sigs, neighbor, &sig);
            txs.insert(sig.clone(), empty_tx(&sig, neighbor));
        }

        let rep = audit_unlinkability(&MockClusterRpc { sigs, txs }, root, session, 3, 25)
            .await
            .unwrap();
        assert!(!rep.linked);
        assert!(!rep.truncated);
        assert!(rep.neighbor_histories_sampled);
        assert_eq!(rep.grade, "A+");
    }
}
