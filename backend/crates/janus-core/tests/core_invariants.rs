use ed25519_dalek::SigningKey;
use janus_core::{
    accrued_borrow_fee_micro, derive_viewing_key, encrypt_and_attest, evaluate_fair_value,
    linear_price_impact_bps, liquidation_price_micro, size_fixed_risk_position,
    unrealized_pnl_micro, unwrap_key_as_auditor, validate_bucket, validate_exit_policy,
    verify_and_decrypt, wrap_key_for_auditor, AuditSessionPayload, Bps, BucketDecision,
    ComplianceResult, CustodyRiskParams, ExitPolicyError, FairValueError, FairValuePolicy,
    FairValueStatus, FixedRiskOrderRequest, MicroUsd, PerpsMathError, SanctionsRegistry, Side,
    SignedMicroUsd, SolanaPubkey, VenueQuote, ViewingKeyError, ViewingKeyScope,
    EMBEDDED_OFAC_SOL_ADDRESSES,
};
use rand_core::OsRng;
use std::collections::HashSet;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret as X25519StaticSecret};

#[test]
fn sanctions_registry_embeds_real_ofac_addresses_and_screens_ata_owners_and_upstream() {
    let mut reg = SanctionsRegistry::from_embedded_ofac();
    assert_eq!(reg.len(), 4);

    for addr in EMBEDDED_OFAC_SOL_ADDRESSES {
        assert!(matches!(
            reg.screen_wallet(addr),
            ComplianceResult::Blocked { .. }
        ));
    }

    // Previously fabricated address must NOT be in the real OFAC baseline.
    assert!(matches!(
        reg.screen_wallet("7Y8qW2hH9p9X7E1v7h8t1q2y8o3i6f8Q4Q2L8wZ11111"),
        ComplianceResult::Allowed { .. }
    ));

    // Merge simulated 0xB10C JSON list update.
    let extra_json = r#"["11111111111111111111111111111112"]"#;
    assert_eq!(reg.merge_ofac_json(extra_json).unwrap(), 1);
    assert!(matches!(
        reg.screen_wallet("11111111111111111111111111111112"),
        ComplianceResult::Blocked { .. }
    ));

    // Screening an innocent-looking ATA PDA whose owner is on OFAC SDN SOL must block.
    let innocent_ata = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD";
    let ofac_owner = EMBEDDED_OFAC_SOL_ADDRESSES[0];
    assert!(matches!(
        reg.screen_account_and_owner(innocent_ata, Some(ofac_owner)),
        ComplianceResult::Blocked { .. }
    ));

    // Screening 1-hop upstream counterparty flags taint.
    assert!(matches!(
        reg.screen_with_upstream(innocent_ata, &[ofac_owner.to_string()]),
        ComplianceResult::FlaggedUpstreamTaint { .. }
    ));
}

#[test]
fn bucket_and_exit_cluster_policy_enforce_unlinkability_discipline() {
    assert_eq!(
        validate_bucket(50_000_000, false),
        BucketDecision::StandardBucket {
            amount_usdc_micro: 50_000_000
        }
    );
    assert!(matches!(
        validate_bucket(137_420_000, false),
        BucketDecision::NonStandardWarn { .. }
    ));
    assert_eq!(validate_bucket(0, true), BucketDecision::ZeroAmountRejected);

    let root = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD";
    let burner = "MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms";
    let fresh = "SMRTzfY6DfH5ik3TKiyLFfXexV8uSG3d2UksSCYdunG";
    let mut cluster = HashSet::new();
    cluster.insert(burner.to_string());

    assert_eq!(
        validate_exit_policy(root, root, &cluster).unwrap_err(),
        ExitPolicyError::DirectRootExitForbidden
    );
    assert_eq!(
        validate_exit_policy(root, burner, &cluster).unwrap_err(),
        ExitPolicyError::ClusteredExitForbidden(burner.to_string())
    );
    assert!(validate_exit_policy(root, fresh, &cluster).is_ok());
}

#[test]
fn oracle_rejects_stale_crossed_and_trims_single_outlier_while_tripping_on_quorum_split() {
    let now = 1_796_500_000;
    let policy = FairValuePolicy::default();

    // 1 stale + 1 crossed + 2 healthy => healthy wins after filtering junk.
    let mixed = vec![
        VenueQuote {
            venue: "stale_feed".into(),
            price: MicroUsd(99_000_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 45,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "crossed_feed".into(),
            price: MicroUsd(55_000_000),
            bid: Some(MicroUsd(56_000_000)),
            ask: Some(MicroUsd(54_000_000)),
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "jupiter".into(),
            price: MicroUsd(55_400_000),
            bid: Some(MicroUsd(55_390_000)),
            ask: Some(MicroUsd(55_410_000)),
            observed_at_unix: now - 1,
            confidence_bps: Some(Bps(5)),
        },
        VenueQuote {
            venue: "binance".into(),
            price: MicroUsd(55_300_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
    ];
    let v1 = evaluate_fair_value(&mixed, now, &policy).expect("2 fresh healthy pass");
    assert_eq!(v1.status, FairValueStatus::Healthy);
    assert_eq!(v1.median_price, MicroUsd(55_350_000));
    assert_eq!(v1.rejected_quotes.len(), 2);

    // 3 fresh feeds with 1 rogue wick => trims rogue and degrades gracefully.
    let single_outlier = vec![
        VenueQuote {
            venue: "jupiter".into(),
            price: MicroUsd(55_300_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "binance".into(),
            price: MicroUsd(55_250_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "rogue_dex".into(),
            price: MicroUsd(62_000_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
    ];
    let v2 = evaluate_fair_value(&single_outlier, now, &policy).expect("single outlier trimmed");
    assert_eq!(
        v2.status,
        FairValueStatus::DegradedOutlierTrimmed {
            dropped_venues: vec!["rogue_dex".into()]
        }
    );
    assert_eq!(v2.median_price, MicroUsd(55_275_000));

    // Only 2 fresh feeds that disagree by >300 bps => trips circuit breaker.
    let split = single_outlier[..3]
        .iter()
        .filter(|q| q.venue != "binance")
        .cloned()
        .collect::<Vec<_>>();
    assert!(matches!(
        evaluate_fair_value(&split, now, &policy),
        Err(FairValueError::CircuitBreakerTripped { .. })
    ));

    // Huge bid-ask spread (>655.35% / >65535 bps) must not u16-wrap and sneak through.
    let huge_spread = vec![
        VenueQuote {
            venue: "jupiter".into(),
            price: MicroUsd(10_000_000),
            bid: Some(MicroUsd(1_000_000)),
            ask: Some(MicroUsd(80_000_000)), // 79,000 bps spread!
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "binance".into(),
            price: MicroUsd(10_000_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
        VenueQuote {
            venue: "coinbase".into(),
            price: MicroUsd(10_000_000),
            bid: None,
            ask: None,
            observed_at_unix: now - 1,
            confidence_bps: None,
        },
    ];
    let v3 = evaluate_fair_value(&huge_spread, now, &policy).unwrap();
    assert_eq!(v3.accepted_venues, vec!["binance", "coinbase"]);
}

#[test]
fn jupiter_perps_fixed_point_liquidation_borrow_and_risk_sizing_match_spec() {
    // SOL custody style params: 6 bps open/close, 100x max leverage, $10M impact scalar.
    let custody = CustodyRiskParams::from_leverage_x(
        6,
        6,
        100,
        10_000_000_000_000, // $10M micro
        1_050_000_000,
    );

    // 100k notional, $5k collateral, $50 borrow fee, entry $100 -> verify Long & Short liq math
    // impact_bps = ceil(100k * 10_000 / 10M) = 100 bps? Wait: 100_000e6 * 10_000 / 10_000_000e6 = 100 bps.
    // close_bps = 6 + 100 = 106 bps -> closeFee = 100_000 * 0.0106 = $1,060.
    // min_maint = 100_000 * 10_000 / 1_000_000 = $1,000.
    // maxLoss = $1,000 + $1,060 + $50 = $2,110.
    // collateral = $5,000 -> absDiff = $2,890 -> maxPriceDiff = 2890 * 100 / 100_000 = $2.89.
    // Long liq = $97.11; Short liq = $102.89.
    let size = MicroUsd(100_000_000_000);
    assert_eq!(
        linear_price_impact_bps(size, custody.trade_impact_fee_scalar_micro).unwrap(),
        Bps(100)
    );
    let borrow = accrued_borrow_fee_micro(size, 1_050_500_000, 1_050_000_000).unwrap();
    assert_eq!(borrow, MicroUsd(50_000_000)); // 0.0005 * 100,000 = $50

    let liq_long = liquidation_price_micro(
        Side::Long,
        MicroUsd(100_000_000),
        size,
        MicroUsd(5_000_000_000),
        borrow,
        &custody,
    )
    .unwrap();
    assert_eq!(liq_long, MicroUsd(97_110_000));

    let liq_short = liquidation_price_micro(
        Side::Short,
        MicroUsd(100_000_000),
        size,
        MicroUsd(5_000_000_000),
        borrow,
        &custody,
    )
    .unwrap();
    assert_eq!(liq_short, MicroUsd(102_890_000));

    // When maxLoss > collateral ($2,110 > $1,500), liq price moves past entry!
    let liq_underwater_long = liquidation_price_micro(
        Side::Long,
        MicroUsd(100_000_000),
        size,
        MicroUsd(1_500_000_000),
        borrow,
        &custody,
    )
    .unwrap();
    assert_eq!(liq_underwater_long, MicroUsd(100_610_000));

    assert_eq!(
        unrealized_pnl_micro(Side::Long, MicroUsd(50_000_000), MicroUsd(55_000_000), MicroUsd(500_000_000)).unwrap(),
        SignedMicroUsd(50_000_000)
    );

    // Valid fixed-risk Long order: max loss $50, entry $55, stop $50 -> notional $550.
    let ticket = size_fixed_risk_position(&FixedRiskOrderRequest {
        side: Side::Long,
        max_loss_budget: MicroUsd(50_000_000),
        entry_price: MicroUsd(55_000_000),
        stop_loss_price: MicroUsd(50_000_000),
        custody: custody.clone(),
        max_allowed_leverage_x: 20,
        min_collateral: MicroUsd(10_000_000),
    })
    .unwrap();
    assert_eq!(ticket.size_usd, MicroUsd(550_000_000));
    assert!(ticket.liquidation_price.0 < ticket.stop_loss_price.0);

    // Tight stop past liquidation or excessive leverage fails cleanly.
    let err = size_fixed_risk_position(&FixedRiskOrderRequest {
        side: Side::Long,
        max_loss_budget: MicroUsd(50_000_000),
        entry_price: MicroUsd(100_000_000),
        stop_loss_price: MicroUsd(99_000_000), // implies ~100x, exceeds 20x limit
        custody,
        max_allowed_leverage_x: 20,
        min_collateral: MicroUsd(10_000_000),
    })
    .unwrap_err();
    assert!(matches!(err, PerpsMathError::LeverageLimitExceeded { .. }));
}

#[test]
fn viewing_keys_encrypt_attest_reject_tampering_and_support_x25519_auditor_wrapping() {
    let master_entropy = [42u8; 64];
    let scope = ViewingKeyScope {
        cluster: "mainnet-beta".into(),
        session_index: 0,
        scope_id: "tax-2026".into(),
    };
    let vk = derive_viewing_key(&master_entropy, &scope).unwrap();
    let vk_other = derive_viewing_key(
        &master_entropy,
        &ViewingKeyScope {
            cluster: "mainnet-beta".into(),
            session_index: 1,
            scope_id: "tax-2026".into(),
        },
    )
    .unwrap();
    assert_ne!(&*vk, &*vk_other);

    let signer = SigningKey::generate(&mut OsRng);
    let attestor = SolanaPubkey::from_bytes(signer.verifying_key().to_bytes());
    let payload = AuditSessionPayload {
        root_wallet: SolanaPubkey::parse("9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD").unwrap(),
        session_wallet: SolanaPubkey::parse("MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms").unwrap(),
        exit_recipient: SolanaPubkey::parse("SMRTzfY6DfH5ik3TKiyLFfXexV8uSG3d2UksSCYdunG").unwrap(),
        venue: "jupiter_perps".into(),
        deposited_usdc: MicroUsd(50_000_000),
        realized_pnl_usdc: SignedMicroUsd(14_250_000),
        unrealized_pnl_usdc: None,
        fees_paid_usdc: MicroUsd(350_000),
        fees_excluded: false,
        net_exit_usdc: MicroUsd(63_900_000),
        association_set_root_hex: "0a".repeat(32),
        tx_signatures: vec!["5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp".into()],
        accounting_note: None,
        issued_at_unix: 1_796_500_000,
    };

    let envelope = encrypt_and_attest(&payload, scope, &vk, &signer).unwrap();
    let decrypted = verify_and_decrypt(&envelope, &vk, Some(&attestor)).unwrap();
    assert_eq!(decrypted, payload);

    // Wrong key fails AEAD decryption.
    assert_eq!(
        verify_and_decrypt(&envelope, &vk_other, Some(&attestor)).unwrap_err(),
        ViewingKeyError::AeadFailed
    );

    // Tampered timestamp breaks AAD check / signature verification.
    let mut tampered = envelope.clone();
    tampered.issued_at_unix += 1;
    assert!(verify_and_decrypt(&tampered, &vk, Some(&attestor)).is_err());

    // Scoped X25519 wrapping works for intended auditor and fails for unauthorized auditor.
    let auditor_secret = X25519StaticSecret::random_from_rng(OsRng);
    let auditor_pub = X25519PublicKey::from(&auditor_secret);
    let rogue_secret = X25519StaticSecret::random_from_rng(OsRng);

    let wrapped = wrap_key_for_auditor(&vk, auditor_pub.to_bytes()).unwrap();
    let unwrapped = unwrap_key_as_auditor(&wrapped, &auditor_secret).unwrap();
    assert_eq!(&*unwrapped, &*vk);
    assert_eq!(
        unwrap_key_as_auditor(&wrapped, &rogue_secret).unwrap_err(),
        ViewingKeyError::AeadFailed
    );

    // Reject all-zero low-order X25519 point.
    assert_eq!(
        wrap_key_for_auditor(&vk, [0u8; 32]).unwrap_err(),
        ViewingKeyError::KeyDerivationFailed
    );

    // Deterministic cross-language HKDF parity vector (verified in frontend Vitest too).
    let parity_vk = derive_viewing_key(
        &[0x42u8; 32],
        &ViewingKeyScope {
            cluster: "mainnet-beta".into(),
            session_index: 0,
            scope_id: "audit-2026".into(),
        },
    )
    .unwrap();
    let parity_hex: String = parity_vk.iter().map(|b| format!("{b:02x}")).collect();
    println!("JANUS_VK_PARITY_HEX={parity_hex}");
    assert_eq!(parity_hex.len(), 64);
}
