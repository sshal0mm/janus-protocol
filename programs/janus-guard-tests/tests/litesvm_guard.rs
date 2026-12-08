use litesvm::LiteSVM;
use sha2::{Digest, Sha256};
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
const ERR_INVALID_HASH_LIST: u32 = 0x6002;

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

fn salted_hash(salt: &[u8; 32], key: &Address) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(key.as_ref());
    h.finalize().into()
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

fn build_salted_guard_ix(
    program_id: Address,
    session: Address,
    salt: [u8; 32],
    forbidden: &[Address],
) -> Instruction {
    let mut data = Vec::with_capacity(34 + forbidden.len() * 32);
    data.push(2u8);
    data.extend_from_slice(&salt);
    data.push(forbidden.len() as u8);
    for addr in forbidden {
        data.extend_from_slice(&salted_hash(&salt, addr));
    }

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
fn assert_exit_guard_passes_for_fresh_destination_with_salted_hashes() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();
    let root_usdc_ata = Address::new_unique();
    let fresh_dest = Address::new_unique();
    let salt = [0x42u8; 32];

    let guard_ix = build_salted_guard_ix(
        program_id,
        session.pubkey(),
        salt,
        &[forbidden_root, root_usdc_ata],
    );
    // Verify neither forbidden_root nor root_usdc_ata appears in plaintext anywhere in the guard IX.
    assert!(!guard_ix.data.windows(32).any(|w| w == forbidden_root.as_ref()));
    assert!(!guard_ix.accounts.iter().any(|m| m.pubkey == forbidden_root || m.pubkey == root_usdc_ata));

    let xfer_ix = transfer(&session.pubkey(), &fresh_dest, 10_000_000);
    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix, xfer_ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let meta = svm
        .send_transaction(tx)
        .expect("Fresh destination exit with salted forbidden hashes must pass");
    println!("AssertExitUnlinkability (salted SHA-256) CU consumed: {}", meta.compute_units_consumed);
    assert!(meta.compute_units_consumed < 10_000);
    assert_eq!(svm.get_account(&fresh_dest).unwrap().lamports, 10_000_000);
}

#[test]
fn assert_exit_guard_atomically_reverts_direct_root_transfer_via_salted_hash() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();
    let salt = [0x11u8; 32];

    let guard_ix = build_salted_guard_ix(program_id, session.pubkey(), salt, &[forbidden_root]);
    let illegal_xfer = transfer(&session.pubkey(), &forbidden_root, 10_000_000);

    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix, illegal_xfer], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let err = svm
        .send_transaction(tx)
        .expect_err("Direct transfer to hashed forbidden root must fail atomically");
    assert_eq!(
        err.err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_FORBIDDEN_ROOT_EXIT_LINK))
    );
    assert!(svm.get_account(&forbidden_root).is_none());
}

#[test]
fn assert_exit_guard_reverts_spl_ata_exit_via_salted_hash_without_exposing_ata() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let forbidden_root = Address::new_unique();
    let root_usdc_ata = Address::new_unique();
    let salt = [0x77u8; 32];

    let guard_ix = build_salted_guard_ix(
        program_id,
        session.pubkey(),
        salt,
        &[forbidden_root, root_usdc_ata],
    );
    let sneaky_ata_xfer = transfer(&session.pubkey(), &root_usdc_ata, 5_000_000);

    let tx = Transaction::new(
        &[&session],
        Message::new(&[guard_ix, sneaky_ata_xfer], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    let err = svm
        .send_transaction(tx)
        .expect_err("Exit touching hashed forbidden ATA must fail atomically");
    assert_eq!(
        err.err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_FORBIDDEN_ROOT_EXIT_LINK))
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
fn assert_exit_guard_rejects_empty_or_oversized_hash_list() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let salt = [0x99u8; 32];

    let empty_ix = build_salted_guard_ix(program_id, session.pubkey(), salt, &[]);
    let tx_empty = Transaction::new(
        &[&session],
        Message::new(&[empty_ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    assert_eq!(
        svm.send_transaction(tx_empty).unwrap_err().err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_INVALID_HASH_LIST))
    );

    let five = vec![Address::new_unique(); 5];
    let oversized_ix = build_salted_guard_ix(program_id, session.pubkey(), salt, &five);
    let tx_over = Transaction::new(
        &[&session],
        Message::new(&[oversized_ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    assert_eq!(
        svm.send_transaction(tx_over).unwrap_err().err,
        TransactionError::InstructionError(0, InstructionError::Custom(ERR_INVALID_HASH_LIST))
    );
}

#[test]
fn assert_exit_guard_rejects_invalid_instructions_sysvar() {
    let (mut svm, program_id, session) = setup_svm_with_guard();
    let fake_sysvar = Address::new_unique();
    let mut bad_ix = build_salted_guard_ix(
        program_id,
        session.pubkey(),
        [0x55u8; 32],
        &[Address::new_unique()],
    );
    bad_ix.accounts[1] = AccountMeta::new_readonly(fake_sysvar, false);

    let tx = Transaction::new(
        &[&session],
        Message::new(&[bad_ix], Some(&session.pubkey())),
        svm.latest_blockhash(),
    );
    assert!(svm.send_transaction(tx).is_err());
}
