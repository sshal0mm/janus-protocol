#![no_std]

use pinocchio::{
    cpi::{Seed, Signer},
    error::ProgramError,
    nostd_panic_handler, program_entrypoint,
    sysvars::{
        clock::Clock,
        instructions::{Instructions, INSTRUCTIONS_ID},
        Sysvar,
    },
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::CreateAccount;

program_entrypoint!(process_instruction);
nostd_panic_handler!();

pub const RECEIPT_SEED: &[u8] = b"janus_receipt";
pub const RECEIPT_MAGIC: [u8; 8] = *b"JANUSVK1";
/// 8B magic + 32B signer + 8B nonce + 32B commitment_hash + 32B asp_root + 1B venue + 8B slot + 8B ts = 129 bytes
pub const RECEIPT_ACCOUNT_SPACE: usize = 129;

/// Custom program errors matching explicit failure semantics.
pub const ERR_FORBIDDEN_ROOT_EXIT_LINK: u32 = 0x6001;
pub const ERR_PRICE_OUT_OF_BOUNDS: u32 = 0x6002;
pub const ERR_INVALID_PDA: u32 = 0x6003;

pub fn process_instruction(
    program_id: &Address,
    accounts: &mut [AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    let (&tag, payload) = instruction_data
        .split_first()
        .ok_or(ProgramError::InvalidInstructionData)?;

    match tag {
        1 => anchor_receipt(program_id, accounts, payload),
        2 => assert_exit_unlinkability(program_id, accounts, payload),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

/// Tag 1: Zero-custody on-chain commitment anchor for an encrypted Viewing Key + Association Set root.
/// Payload (81 bytes after 1B tag):
///   [0..8]   session_nonce (u64 LE)
///   [8..40]  viewing_key_commitment_hash ([u8; 32])
///   [40..72] association_set_root ([u8; 32])
///   [72]     venue_id (u8)
///   [73..81] issued_at_unix (i64 LE)
fn anchor_receipt(program_id: &Address, accounts: &mut [AccountView], payload: &[u8]) -> ProgramResult {
    if payload.len() != 81 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if accounts.len() < 3 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }

    let [session_signer, receipt_pda, _system_program, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    if !session_signer.is_signer() || !receipt_pda.is_writable() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let nonce_bytes: [u8; 8] = payload[0..8].try_into().map_err(|_| ProgramError::InvalidInstructionData)?;
    let commitment_hash: &[u8] = &payload[8..40];
    let asp_root: &[u8] = &payload[40..72];
    let venue_id: u8 = payload[72];
    let issued_at_bytes: &[u8] = &payload[73..81];

    let seeds: [&[u8]; 3] = [RECEIPT_SEED, session_signer.address().as_ref(), &nonce_bytes];
    let (expected_pda, bump) = Address::find_program_address(&seeds, program_id);
    if receipt_pda.address() != &expected_pda {
        return Err(ProgramError::Custom(ERR_INVALID_PDA));
    }

    let bump_slice = [bump];
    let signer_seeds = [
        Seed::from(RECEIPT_SEED),
        Seed::from(session_signer.address().as_ref()),
        Seed::from(&nonce_bytes[..]),
        Seed::from(&bump_slice[..]),
    ];
    let pda_signer = Signer::from(&signer_seeds);

    if receipt_pda.data_len() == 0 {
        CreateAccount::with_minimum_balance(
            session_signer,
            receipt_pda,
            RECEIPT_ACCOUNT_SPACE as u64,
            program_id,
            None,
        )?
        .invoke_signed(&[pda_signer])?;
    } else if receipt_pda.owned_by(program_id) {
        // Receipts are immutable once anchored.
        return Err(ProgramError::AccountAlreadyInitialized);
    } else {
        return Err(ProgramError::IllegalOwner);
    }

    let slot_bytes = Clock::get()?.slot.to_le_bytes();
    let mut data = receipt_pda.try_borrow_mut()?;
    if data.len() < RECEIPT_ACCOUNT_SPACE {
        return Err(ProgramError::AccountDataTooSmall);
    }

    data[0..8].copy_from_slice(&RECEIPT_MAGIC);
    data[8..40].copy_from_slice(session_signer.address().as_ref());
    data[40..48].copy_from_slice(&nonce_bytes);
    data[48..80].copy_from_slice(commitment_hash);
    data[80..112].copy_from_slice(asp_root);
    data[112] = venue_id;
    data[113..121].copy_from_slice(&slot_bytes);
    data[121..129].copy_from_slice(issued_at_bytes);

    Ok(())
}

/// Tag 2: Atomic pre-trade / exit guard verified via Solana Instructions Sysvar.
/// Payload (58 bytes after 1B tag):
///   [0..32]  forbidden_root_pubkey ([u8; 32])
///   [32..34] max_divergence_bps (u16 LE, reserved audit metadata)
///   [34..42] min_price_micro (u64 LE)
///   [42..50] max_price_micro (u64 LE)
///   [50..58] observed_price_micro (u64 LE)
fn assert_exit_unlinkability(
    program_id: &Address,
    accounts: &[AccountView],
    payload: &[u8],
) -> ProgramResult {
    if payload.len() != 58 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if accounts.len() < 2 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }

    let session_signer = &accounts[0];
    let instructions_sysvar = &accounts[1];

    if !session_signer.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if instructions_sysvar.address() != &INSTRUCTIONS_ID {
        return Err(ProgramError::InvalidAccountData);
    }

    let forbidden_root: &[u8; 32] = payload[0..32]
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let min_price = u64::from_le_bytes(
        payload[34..42]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let max_price = u64::from_le_bytes(
        payload[42..50]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let observed_price = u64::from_le_bytes(
        payload[50..58]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );

    if observed_price < min_price || observed_price > max_price {
        return Err(ProgramError::Custom(ERR_PRICE_OUT_OF_BOUNDS));
    }

    let sysvar_data = instructions_sysvar.try_borrow()?;
    if sysvar_data.len() < 4 {
        return Err(ProgramError::InvalidAccountData);
    }
    // SAFETY: We verified `instructions_sysvar.address() == &INSTRUCTIONS_ID` and checked header length.
    let ixs = unsafe { Instructions::new_unchecked(&sysvar_data[..]) };
    let num_ixs = ixs.num_instructions();
    let current_idx = ixs.load_current_index() as usize;

    for idx in 0..num_ixs {
        if idx == current_idx {
            continue;
        }
        let sibling = ixs
            .load_instruction_at(idx)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if sibling.get_program_id() == program_id {
            continue;
        }
        let num_metas = sibling.num_account_metas();
        for meta_idx in 0..num_metas {
            let meta = sibling.get_instruction_account_at(meta_idx)?;
            if meta.key.as_ref() == forbidden_root {
                return Err(ProgramError::Custom(ERR_FORBIDDEN_ROOT_EXIT_LINK));
            }
        }
    }

    Ok(())
}
