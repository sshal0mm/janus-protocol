#![no_std]

use pinocchio::{
    cpi::{Seed, Signer},
    error::ProgramError,
    nostd_panic_handler, program_entrypoint,
    sysvars::{
        clock::Clock,
        instructions::{Instructions, INSTRUCTIONS_ID},
        rent::Rent,
        Sysvar,
    },
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::{Allocate, Assign, CreateAccount, Transfer};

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
pub const ERR_CPI_NOT_ALLOWED: u32 = 0x6004;
pub const ERR_STALE_TIMESTAMP: u32 = 0x6005;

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

    let [session_signer, receipt_pda, system_program, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    if !session_signer.is_signer() || !receipt_pda.is_writable() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if system_program.address() != &pinocchio_system::ID {
        return Err(ProgramError::IncorrectProgramId);
    }

    let nonce_bytes: [u8; 8] = payload[0..8].try_into().map_err(|_| ProgramError::InvalidInstructionData)?;
    let commitment_hash: &[u8] = &payload[8..40];
    let asp_root: &[u8] = &payload[40..72];
    let venue_id: u8 = payload[72];
    let issued_at_bytes: [u8; 8] = payload[73..81].try_into().map_err(|_| ProgramError::InvalidInstructionData)?;
    let issued_at = i64::from_le_bytes(issued_at_bytes);

    let clock = Clock::get()?;
    if clock.unix_timestamp > 0 && (issued_at - clock.unix_timestamp).abs() > 600 {
        return Err(ProgramError::Custom(ERR_STALE_TIMESTAMP));
    }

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

    if receipt_pda.data_len() == 0 {
        if receipt_pda.lamports() == 0 {
            let pda_signer = Signer::from(&signer_seeds);
            CreateAccount::with_minimum_balance(
                session_signer,
                receipt_pda,
                RECEIPT_ACCOUNT_SPACE as u64,
                program_id,
                None,
            )?
            .invoke_signed(&[pda_signer])?;
        } else {
            // Defend against 1-lamport prefund DoS by topping up rent + Allocate + Assign.
            if !receipt_pda.owned_by(&pinocchio_system::ID) {
                return Err(ProgramError::IllegalOwner);
            }
            let min_rent = Rent::get()?.try_minimum_balance(RECEIPT_ACCOUNT_SPACE)?;
            let shortfall = min_rent.saturating_sub(receipt_pda.lamports());
            if shortfall > 0 {
                Transfer {
                    from: session_signer,
                    to: receipt_pda,
                    lamports: shortfall,
                }
                .invoke()?;
            }
            let alloc_signer = Signer::from(&signer_seeds);
            Allocate {
                account: receipt_pda,
                space: RECEIPT_ACCOUNT_SPACE as u64,
            }
            .invoke_signed(&[alloc_signer])?;
            let assign_signer = Signer::from(&signer_seeds);
            Assign {
                account: receipt_pda,
                owner: program_id,
            }
            .invoke_signed(&[assign_signer])?;
        }
    } else if receipt_pda.owned_by(program_id) {
        // Receipts are immutable once anchored.
        return Err(ProgramError::AccountAlreadyInitialized);
    } else {
        return Err(ProgramError::IllegalOwner);
    }

    let slot_bytes = clock.slot.to_le_bytes();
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
    data[121..129].copy_from_slice(&issued_at_bytes);

    Ok(())
}

/// Tag 2: Atomic pre-trade / exit guard verified via Solana Instructions Sysvar.
/// Any accounts provided at `accounts[2..]` are treated as additional forbidden exit addresses
/// (e.g., `root_usdc_ata`, `root_wsol_ata`) so SPL token transfers cannot bypass the guard.
/// Payload (58 bytes after 1B tag):
///   [0..32]  forbidden_root_pubkey ([u8; 32])
///   [32..34] max_divergence_bps (u16 LE)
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
    let extra_forbidden = &accounts[2..];

    if !session_signer.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if instructions_sysvar.address() != &INSTRUCTIONS_ID {
        return Err(ProgramError::InvalidAccountData);
    }

    let forbidden_root: &[u8; 32] = payload[0..32]
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let max_divergence_bps = u16::from_le_bytes(
        payload[32..34]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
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

    if min_price == 0
        || min_price > max_price
        || observed_price < min_price
        || observed_price > max_price
    {
        return Err(ProgramError::Custom(ERR_PRICE_OUT_OF_BOUNDS));
    }
    if max_divergence_bps > 0 {
        let band_bps = ((max_price - min_price) as u128).saturating_mul(10_000) / (observed_price as u128);
        if band_bps > (max_divergence_bps as u128).saturating_mul(2) {
            return Err(ProgramError::Custom(ERR_PRICE_OUT_OF_BOUNDS));
        }
    }

    let sysvar_data = instructions_sysvar.try_borrow()?;
    if sysvar_data.len() < 4 {
        return Err(ProgramError::InvalidAccountData);
    }
    // SAFETY: We verified `instructions_sysvar.address() == &INSTRUCTIONS_ID` and checked header length.
    let ixs = unsafe { Instructions::new_unchecked(&sysvar_data[..]) };
    let num_ixs = ixs.num_instructions();
    let current_idx = ixs.load_current_index() as usize;
    let current_ix = ixs
        .load_instruction_at(current_idx)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if current_ix.get_program_id() != program_id {
        return Err(ProgramError::Custom(ERR_CPI_NOT_ALLOWED));
    }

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
            if meta.key.as_ref() == forbidden_root
                || extra_forbidden
                    .iter()
                    .any(|acc| acc.address().as_ref() == meta.key.as_ref())
            {
                return Err(ProgramError::Custom(ERR_FORBIDDEN_ROOT_EXIT_LINK));
            }
        }
    }

    Ok(())
}
