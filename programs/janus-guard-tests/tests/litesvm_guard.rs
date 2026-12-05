use litesvm::LiteSVM;
use solana_address::Address;
use solana_instruction::{account_meta::AccountMeta, Instruction};
use solana_instruction_error::InstructionError;
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_system_interface::instruction::transfer;
use solana_system_interface::program::ID as SYSTEM_PROGRAM_ID;
use solana_transaction::Transaction;
use solana_transaction_error::TransactionError;
use std::path::PathBuf;

const RECEIPT_SEED: &[u8] = b"janus_receipt";
const ERR_FORBIDDEN_ROOT_EXIT_LINK: u32 = 0x6001;
const ERR_PRICE_OUT_OF_BOUNDS: u32 = 0x6002;

fn guard_so_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../janus-guard/target/deploy/janus_guard.so")
}

fn setup_svm_with_guard() -> (LiteSVM, Address, Keypair) {
    let mut svm = LiteSVM::new();
    let program_id = Address::new_unique();
    svm.add_program_from_file(program_id, guard_so_path())
        .expect("janus_guard.so must be compiled before running LiteSVM tests");

    let session = Keypair::new();
    svm.airdrop(&session.pubkey(), 2_000_000_000).unwrap();
    (svm, program_id, session)
}

fn build_anchor_receipt_ix(
    program_id: Address,
    session: Address,
    receipt_pda: Address,
    nonce: u64,
    commitment_hash: [u8; 32],
    asp_root: [u8; 32],
    venue_id: u8,
    issued_at: i64,
) -> Instruction {
    let mut data = Vec::with_capacity(82);
    data.push(1u8);
    data.extend_from_slice(&nonce.to_le_bytes());
    data.extend_from_slice(&commitment_hash);
    data.extend_from_slice(&asp_root);
    data.push(venue_id);
    data.extend_from_slice(&issued_at.to_le_bytes());

    Instruction {
        program_id,
        accounts: vec![
            AccountMeta::new(session, true),
            AccountMeta::new(receipt_pda, false),
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),
        ],
        data,
    }
}

fn build_assert_guard_ix(
    program_id: Address,
    session: Address,
    forbidden_root: Address,
    max_div_bps: u16,
    min_price_micro: u64,
    max_price_micro: u64,
    observed_price_micro: u64,
) -> Instruction {
    let mut data = Vec::with_capacity(59);
    data.push(2u8);
    data.extend_from_slice(forbidden_root.as_ref());
    data.extend_from_slice(&max_div_bps.to_le_bytes());
    data.extend_from_slice(&min_price_micro.to_le_bytes());
    data.extend_from_slice(&max_price_micro.to_le_bytes());
    data.extend_from_slice(&observed_price_micro.to_le_bytes());

    Instruction {
        program_id,
        accounts: vec![
            AccountMeta::new_readonly(session, true),
            AccountMeta::new_readonly(solana_instructions_sysvar::ID, false),
        ],
        data,
    }
}

#[test]
fn anchor_receipt_writes_immutable_commitment_pda_under_15k_cu() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let nonce: u64 = 7;
    let (receipt_pda, _) = Address::find_program_address(
        &[RECEIPT_SEED, session.pubkey().as_ref(), &nonce.to_le_bytes()],
        &program_id,
    );
    let commitment = [0xAA; 32];
    let asp_root = [0x55; 32];
    let ix = build_anchor_receipt_ix(
        program_id,
        session.pubkey(),
        receipt_pda,
        nonce,
        commitment,
        asp_root,
        2,
        1_796_500_000,
    );

    let tx = Transaction::new(
        &[&session],
        Message::new(&[ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let meta = svm.send_transaction(tx).expect("AnchorReceipt should succeed");
    println!("AnchorReceipt CU consumed: {}", meta.compute_units_consumed);
    assert!(meta.compute_units_consumed < 15_000);

    let acct = svm.get_account(&receipt_pda).expect("receipt PDA exists");
    assert_eq!(acct.owner, program_id);
    assert_eq!(&acct.data[0..8], b"JANUSVK1");
    assert_eq!(&acct.data[8..40], session.pubkey().as_ref());
    assert_eq!(&acct.data[40..48], &nonce.to_le_bytes());
    assert_eq!(&acct.data[48..80], &commitment);
    assert_eq!(&acct.data[80..112], &asp_root);
    assert_eq!(acct.data[112], 2);
}

#[test]
fn assert_exit_guard_passes_for_fresh_destination_and_valid_price() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();
    let fresh_dest = Address::new_unique();

    let guard_ix = build_assert_guard_ix(
        program_id,
        session.pubkey(),
        forbidden_root,
        300,
        54_000_000,
        57_000_000,
        55_500_000,
    );
    let xfer_ix = transfer(&session.pubkey(), &fresh_dest, 10_000_000);

    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix, xfer_ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let meta = svm
        .send_transaction(tx)
        .expect("Fresh destination exit with bounded price must pass");
    println!("AssertExitUnlinkability CU consumed: {}", meta.compute_units_consumed);
    assert!(meta.compute_units_consumed < 10_000);
    assert_eq!(svm.get_account(&fresh_dest).unwrap().lamports, 10_000_000);
}

#[test]
fn assert_exit_guard_atomically_reverts_direct_root_transfer() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();

    let guard_ix = build_assert_guard_ix(
        program_id,
        session.pubkey(),
        forbidden_root,
        300,
        54_000_000,
        57_000_000,
        55_500_000,
    );
    let illegal_xfer = transfer(&session.pubkey(), &forbidden_root, 10_000_000);

    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix, illegal_xfer], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let err = svm
        .send_transaction(tx)
        .expect_err("Direct transfer to forbidden_root must fail atomically");
    assert_eq!(
        err.err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_FORBIDDEN_ROOT_EXIT_LINK))
    );
    assert!(svm.get_account(&forbidden_root).is_none());
}

#[test]
fn assert_exit_guard_atomically_reverts_price_out_of_bounds() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();

    let guard_ix = build_assert_guard_ix(
        program_id,
        session.pubkey(),
        forbidden_root,
        300,
        54_000_000,
        57_000_000,
        62_000_000, // spike above upper bound!
    );

    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let err = svm
        .send_transaction(tx)
        .expect_err("Price spike must abort guard instruction");
    assert_eq!(
        err.err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_PRICE_OUT_OF_BOUNDS))
    );
}

#[test]
fn anchor_receipt_survives_1_lamport_prefund_dos() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let nonce: u64 = 99;
    let (receipt_pda, _) = Address::find_program_address(
        &[RECEIPT_SEED, session.pubkey().as_ref(), &nonce.to_le_bytes()],
        &program_id,
    );

    // Attacker prefunds the receipt PDA with 1,000,000 lamports (rent-exempt for 0 bytes) to break naive CreateAccount!
    svm.airdrop(&receipt_pda, 1_000_000).unwrap();

    let ix = build_anchor_receipt_ix(
        program_id,
        session.pubkey(),
        receipt_pda,
        nonce,
        [0xBB; 32],
        [0x66; 32],
        1,
        1_796_500_000,
    );

    let tx = Transaction::new(
        &[&session],
        Message::new(&[ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let meta = svm
        .send_transaction(tx)
        .expect("Prefunded receipt PDA must still initialize via Transfer+Allocate+Assign");
    println!("Prefund-resilient AnchorReceipt CU consumed: {}", meta.compute_units_consumed);
    let acct = svm.get_account(&receipt_pda).expect("receipt PDA exists");
    assert_eq!(acct.owner, program_id);
    assert_eq!(&acct.data[0..8], b"JANUSVK1");
}

#[test]
fn assert_exit_guard_reverts_spl_ata_exit_via_extra_forbidden_account() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();
    let root_usdc_ata = Address::new_unique();

    let mut guard_ix = build_assert_guard_ix(
        program_id,
        session.pubkey(),
        forbidden_root,
        300,
        54_000_000,
        57_000_000,
        55_500_000,
    );
    // Trailing accounts act as additional forbidden exit addresses (e.g. derived ATAs).
    guard_ix.accounts.push(AccountMeta::new_readonly(root_usdc_ata, false));

    let sneaky_ata_xfer = transfer(&session.pubkey(), &root_usdc_ata, 5_000_000);
    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix, sneaky_ata_xfer], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let err = svm
        .send_transaction(tx)
        .expect_err("Exit touching forbidden derived ATA must fail atomically");
    assert_eq!(
        err.err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_FORBIDDEN_ROOT_EXIT_LINK))
    );
}

#[test]
fn assert_exit_guard_reverts_inverted_price_band_or_wide_divergence() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();

    // Band width exceeds 2x max_divergence_bps (300 bps => max 600 bps width, here ~1800 bps).
    let wide_guard = build_assert_guard_ix(
        program_id,
        session.pubkey(),
        forbidden_root,
        300,
        45_000_000,
        65_000_000,
        55_000_000,
    );
    let tx = Transaction::new(
        &[&session],
        Message::new(&[wide_guard], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let err = svm
        .send_transaction(tx)
        .expect_err("Overly wide divergence band must revert");
    assert_eq!(
        err.err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_PRICE_OUT_OF_BOUNDS))
    );
}
