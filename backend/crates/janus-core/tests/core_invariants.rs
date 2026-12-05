use janus_core::{
    build_viewing_key_receipt, default_ofac_blocklist, evaluate_fair_value, screen_wallet,
    validate_bucket, validate_exit_recipient, BucketDecision, ComplianceResult, ExitPolicyError,
    FairValueError, ReceiptInput, VenuePrice,
};
use std::collections::HashSet;

#[test]
fn sanctions_screener_blocks_listed_and_invalid_wallets() {
    let mut blocklist: HashSet<String> = default_ofac_blocklist();
    let bad_wallet = "11111111111111111111111111111112";
    blocklist.insert(bad_wallet.to_string());

    assert_eq!(
        screen_wallet(bad_wallet, &blocklist),
        ComplianceResult::Blocked {
            reason: "Wallet matched sanctions screening list".to_string(),
        }
    );

    assert!(matches!(
        screen_wallet("not-a-pubkey!", &blocklist),
        ComplianceResult::InvalidAddress { .. }
    ));

    let clean_wallet = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD";
    assert_eq!(screen_wallet(clean_wallet, &blocklist), ComplianceResult::Allowed);
}

#[test]
fn bucket_validator_flags_non_standard_amounts() {
    assert_eq!(
        validate_bucket(50_000_000, false),
        BucketDecision::StandardBucket { amount_usdc_micro: 50_000_000 }
    );
    assert!(matches!(
        validate_bucket(137_420_000, false),
        BucketDecision::NonStandardWarn { .. }
    ));
    assert_eq!(
        validate_bucket(137_420_000, true),
        BucketDecision::CustomOverridden { amount_usdc_micro: 137_420_000 }
    );
}

#[test]
fn fair_value_guard_blocks_large_cross_venue_divergence() {
    let healthy = vec![
        VenuePrice { venue: "jupiter".into(), price_usd: 55.48 },
        VenuePrice { venue: "binance".into(), price_usd: 55.31 },
        VenuePrice { venue: "coinbase".into(), price_usd: 55.21 },
    ];
    let verdict = evaluate_fair_value(&healthy, 300).expect("healthy spread passes");
    assert!((verdict.median_price_usd - 55.31).abs() < 1e-6);
    assert!(verdict.spread_bps <= 300);

    let wick = vec![
        VenuePrice { venue: "jupiter".into(), price_usd: 55.30 },
        VenuePrice { venue: "binance".into(), price_usd: 55.21 },
        VenuePrice { venue: "rogue_dex".into(), price_usd: 59.80 },
    ];
    let err = evaluate_fair_value(&wick, 300).unwrap_err();
    assert!(matches!(err, FairValueError::OracleDivergenceBlocked { .. }));
}

#[test]
fn exit_policy_forbids_direct_root_wallet_withdrawal() {
    let alice = "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD";
    let fresh = "MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms";

    assert_eq!(
        validate_exit_recipient(alice, alice).unwrap_err(),
        ExitPolicyError::DirectRootExitForbidden
    );
    assert!(validate_exit_recipient(alice, fresh).is_ok());
}

#[test]
fn viewing_key_receipt_hashes_deterministically_without_secrets() {
    let input = ReceiptInput {
        root_wallet: "9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD".into(),
        session_wallet: "MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms".into(),
        exit_recipient: "SMRTzfY6DfH5ik3TKiyLFfXexV8uSG3d2UksSCYdunG".into(),
        venue: "jupiter_perps".into(),
        deposited_usdc: 50.0,
        realized_pnl_usdc: 14.25,
        fees_paid_usdc: 0.35,
        tx_signatures: vec!["5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp".into()],
        issued_at_unix: 1796436000,
    };
    let r1 = build_viewing_key_receipt(input.clone());
    let r2 = build_viewing_key_receipt(input);
    assert_eq!(r1.receipt_hash, r2.receipt_hash);
    assert_eq!(r1.receipt_hash.len(), 64);
    assert!((r1.net_exit_usdc - 63.90).abs() < 1e-6);
}
