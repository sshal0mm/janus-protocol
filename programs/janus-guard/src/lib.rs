#![no_std]

use core::mem::MaybeUninit;
use core::ptr::copy_nonoverlapping;
use pinocchio::{
    cpi::{invoke_signed_unchecked, CpiAccount, Seed, Signer},
    entrypoint::{InstructionContext, MaybeAccount},
    error::{
        ACCOUNT_ALREADY_INITIALIZED, ACCOUNT_DATA_TOO_SMALL, ILLEGAL_OWNER, INCORRECT_PROGRAM_ID,
        INVALID_ACCOUNT_DATA, INVALID_ARGUMENT, INVALID_INSTRUCTION_DATA,
        MISSING_REQUIRED_SIGNATURES, NOT_ENOUGH_ACCOUNT_KEYS, UNSUPPORTED_SYSVAR,
    },
    instruction::{InstructionAccount, InstructionView},
    lazy_program_entrypoint,
    sysvars::{clock::CLOCK_ID, instructions::INSTRUCTIONS_ID, rent::RENT_ID},
    AccountView, Address,
};

lazy_program_entrypoint!(process_instruction);

#[cfg(any(target_os = "solana", target_arch = "bpf"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe { pinocchio::syscalls::abort() }
}

#[cfg(not(any(target_os = "solana", target_arch = "bpf")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct RawErr(pub u64);

impl From<RawErr> for u64 {
    #[inline(always)]
    fn from(e: RawErr) -> u64 {
        e.0
    }
}

pub const RECEIPT_SEED: &[u8] = b"janus_receipt";
pub const RECEIPT_MAGIC: [u8; 8] = *b"JANUSVK1";
/// 8B magic + 32B signer + 8B nonce + 32B commitment_hash + 32B asp_root + 1B venue + 8B slot + 8B ts = 129 bytes
pub const RECEIPT_ACCOUNT_SPACE: usize = 129;

/// Custom program errors matching explicit failure semantics.
pub const ERR_FORBIDDEN_ROOT_EXIT_LINK: u32 = 0x6001;
pub const ERR_INVALID_HASH_LIST: u32 = 0x6002;
pub const ERR_INVALID_PDA: u32 = 0x6003;
pub const ERR_CPI_NOT_ALLOWED: u32 = 0x6004;
pub const ERR_STALE_TIMESTAMP: u32 = 0x6005;

pub const MAX_FORBIDDEN_HASHES: usize = 4;

#[inline(never)]
unsafe fn eq32_ptr(a: *const u8, b: *const u8) -> bool {
    let a64 = a as *const u64;
    let b64 = b as *const u64;
    let d0 = a64.read_unaligned() ^ b64.read_unaligned();
    let d1 = a64.add(1).read_unaligned() ^ b64.add(1).read_unaligned();
    let d2 = a64.add(2).read_unaligned() ^ b64.add(2).read_unaligned();
    let d3 = a64.add(3).read_unaligned() ^ b64.add(3).read_unaligned();
    (d0 | d1 | d2 | d3) == 0
}

#[inline(always)]
fn eq32(a: &Address, b: &Address) -> bool {
    unsafe { eq32_ptr(a.as_ref().as_ptr(), b.as_ref().as_ptr()) }
}

#[inline(never)]
fn is_zero_address(a: &Address) -> bool {
    let p = a.as_ref().as_ptr() as *const u64;
    unsafe {
        (p.read_unaligned()
            | p.add(1).read_unaligned()
            | p.add(2).read_unaligned()
            | p.add(3).read_unaligned())
            == 0
    }
}

#[inline(always)]
fn sha256_salted(salt_ptr: *const u8, key_ptr: *const u8) -> [u8; 32] {
    #[cfg(any(target_os = "solana", target_arch = "bpf"))]
    {
        let slices: [(*const u8, usize); 2] = [(salt_ptr, 32), (key_ptr, 32)];
        let mut out = MaybeUninit::<[u8; 32]>::uninit();
        unsafe {
            pinocchio::syscalls::sol_sha256(
                slices.as_ptr() as *const u8,
                2,
                out.as_mut_ptr() as *mut u8,
            );
            out.assume_init()
        }
    }
    #[cfg(not(any(target_os = "solana", target_arch = "bpf")))]
    {
        let _ = (salt_ptr, key_ptr);
        [0u8; 32]
    }
}

#[inline(never)]
fn next_unique_account(ctx: &mut InstructionContext) -> Result<AccountView, RawErr> {
    if ctx.remaining() == 0 {
        return Err(RawErr(NOT_ENOUGH_ACCOUNT_KEYS));
    }
    let acc = unsafe { ctx.next_account_unchecked() };
    match acc {
        MaybeAccount::Account(a) => Ok(a),
        MaybeAccount::Duplicated(_) => Err(RawErr(INVALID_ARGUMENT)),
    }
}

#[inline(never)]
fn get_sysvar(id: &Address, dst: *mut u8, len: u64) -> Result<(), RawErr> {
    #[cfg(any(target_os = "solana", target_arch = "bpf"))]
    {
        let rc = unsafe {
            pinocchio::syscalls::sol_get_sysvar(id.as_ref().as_ptr(), dst, 0, len)
        };
        if rc != 0 {
            return Err(RawErr(UNSUPPORTED_SYSVAR));
        }
    }
    #[cfg(not(any(target_os = "solana", target_arch = "bpf")))]
    {
        let _ = (id, dst, len);
    }
    Ok(())
}

#[inline(never)]
fn invoke_sys(
    system_id: &Address,
    data: &[u8],
    accounts: &[InstructionAccount],
    views: &[&AccountView],
    signers: &[Signer],
) {
    let mut cpi = [const { MaybeUninit::<CpiAccount>::uninit() }; 2];
    let mut i = 0usize;
    while i < views.len() {
        CpiAccount::init_from_account_view(views[i], &mut cpi[i]);
        i += 1;
    }
    let ix = InstructionView {
        program_id: system_id,
        data,
        accounts,
    };
    unsafe {
        invoke_signed_unchecked(
            &ix,
            core::slice::from_raw_parts(cpi.as_ptr() as *const CpiAccount, views.len()),
            signers,
        );
    }
}

#[inline(always)]
unsafe fn read_u16_le(ptr: *const u8, off: usize) -> u16 {
    u16::from_le_bytes((ptr.add(off) as *const [u8; 2]).read_unaligned())
}

pub fn process_instruction(mut ctx: InstructionContext) -> Result<(), RawErr> {
    let program_id = *ctx.program_id();
    // SAFETY: `instruction_data` lives in the runtime input buffer past the accounts region;
    // advancing `ctx` via `next_account` never overlaps or mutates it.
    let ix_data = unsafe {
        let s = ctx.instruction_data();
        core::slice::from_raw_parts(s.as_ptr(), s.len())
    };
    let (&tag, payload) = ix_data
        .split_first()
        .ok_or(RawErr(INVALID_INSTRUCTION_DATA))?;

    match tag {
        1 => anchor_receipt(&program_id, &mut ctx, payload),
        2 => assert_exit_unlinkability(&program_id, &mut ctx, payload),
        _ => Err(RawErr(INVALID_INSTRUCTION_DATA)),
    }
}

/// Tag 1: Zero-custody on-chain commitment anchor for an encrypted Viewing Key + Association Set root.
/// Payload (81 bytes after 1B tag):
///   [0..8]   session_nonce (u64 LE)
///   [8..40]  viewing_key_commitment_hash ([u8; 32])
///   [40..72] association_set_root ([u8; 32])
///   [72]     venue_id (u8)
///   [73..81] issued_at_unix (i64 LE)
#[inline(never)]
fn anchor_receipt(
    program_id: &Address,
    ctx: &mut InstructionContext,
    payload: &[u8],
) -> Result<(), RawErr> {
    if payload.len() != 81 {
        return Err(RawErr(INVALID_INSTRUCTION_DATA));
    }

    let session_signer = next_unique_account(ctx)?;
    let mut receipt_pda = next_unique_account(ctx)?;
    let system_program = next_unique_account(ctx)?;

    if !session_signer.is_signer() {
        return Err(RawErr(MISSING_REQUIRED_SIGNATURES));
    }
    if !receipt_pda.is_writable() {
        return Err(RawErr(INVALID_ACCOUNT_DATA));
    }
    let system_id = system_program.address();
    if !is_zero_address(system_id) {
        return Err(RawErr(INCORRECT_PROGRAM_ID));
    }

    let p = payload.as_ptr();
    let issued_at = unsafe { i64::from_le_bytes((p.add(73) as *const [u8; 8]).read_unaligned()) };

    let mut clock_buf = [0u8; 40];
    get_sysvar(&CLOCK_ID, clock_buf.as_mut_ptr(), 40)?;
    let slot = unsafe { u64::from_le_bytes((clock_buf.as_ptr() as *const [u8; 8]).read_unaligned()) };
    let unix_ts = unsafe { i64::from_le_bytes((clock_buf.as_ptr().add(32) as *const [u8; 8]).read_unaligned()) };
    let diff = if unix_ts >= issued_at {
        unix_ts.wrapping_sub(issued_at) as u64
    } else {
        issued_at.wrapping_sub(unix_ts) as u64
    };
    if unix_ts > 0 && diff > 600 {
        return Err(RawErr(ERR_STALE_TIMESTAMP as u64));
    }

    let nonce_bytes = unsafe { core::slice::from_raw_parts(p, 8) };
    let mut expected_pda = [0u8; 32];
    let mut bump = 0u8;
    #[cfg(any(target_os = "solana", target_arch = "bpf"))]
    {
        let seeds_raw: [(*const u8, usize); 3] = [
            (RECEIPT_SEED.as_ptr(), RECEIPT_SEED.len()),
            (session_signer.address().as_ref().as_ptr(), 32),
            (p, 8),
        ];
        let rc = unsafe {
            pinocchio::syscalls::sol_try_find_program_address(
                seeds_raw.as_ptr() as *const u8,
                3,
                program_id.as_ref().as_ptr(),
                expected_pda.as_mut_ptr(),
                &mut bump as *mut u8,
            )
        };
        if rc != 0 {
            return Err(RawErr(ERR_INVALID_PDA as u64));
        }
    }
    if !unsafe { eq32_ptr(receipt_pda.address().as_ref().as_ptr(), expected_pda.as_ptr()) } {
        return Err(RawErr(ERR_INVALID_PDA as u64));
    }

    let bump_slice = [bump];
    let signer_seeds = [
        Seed::from(RECEIPT_SEED),
        Seed::from(session_signer.address().as_ref()),
        Seed::from(nonce_bytes),
        Seed::from(&bump_slice[..]),
    ];

    if receipt_pda.data_len() == 0 {
        if !receipt_pda.owned_by(system_id) {
            return Err(RawErr(ILLEGAL_OWNER));
        }
        let mut rent_buf = [0u8; 8];
        get_sysvar(&RENT_ID, rent_buf.as_mut_ptr(), 8)?;
        let lamports_per_byte = u64::from_le_bytes(rent_buf);
        let min_rent = lamports_per_byte * (128 + RECEIPT_ACCOUNT_SPACE as u64);
        let shortfall = min_rent.saturating_sub(receipt_pda.lamports());
        if shortfall > 0 {
            let mut xfer_data = [0u8; 12];
            xfer_data[0] = 2; // SystemInstruction::Transfer
            unsafe {
                copy_nonoverlapping(shortfall.to_le_bytes().as_ptr(), xfer_data.as_mut_ptr().add(4), 8);
            }
            let metas = [
                InstructionAccount::writable_signer(session_signer.address()),
                InstructionAccount::writable(receipt_pda.address()),
            ];
            invoke_sys(system_id, &xfer_data, &metas, &[&session_signer, &receipt_pda], &[]);
        }

        let mut alloc_data = [0u8; 12];
        alloc_data[0] = 8; // SystemInstruction::Allocate
        alloc_data[4] = RECEIPT_ACCOUNT_SPACE as u8;
        let alloc_metas = [InstructionAccount::writable_signer(receipt_pda.address())];
        let alloc_signer = Signer::from(&signer_seeds);
        invoke_sys(system_id, &alloc_data, &alloc_metas, &[&receipt_pda], &[alloc_signer]);

        let mut assign_data = [0u8; 36];
        assign_data[0] = 1; // SystemInstruction::Assign
        unsafe {
            copy_nonoverlapping(program_id.as_ref().as_ptr(), assign_data.as_mut_ptr().add(4), 32);
        }
        let assign_signer = Signer::from(&signer_seeds);
        invoke_sys(system_id, &assign_data, &alloc_metas, &[&receipt_pda], &[assign_signer]);
    } else if receipt_pda.owned_by(program_id) {
        return Err(RawErr(ACCOUNT_ALREADY_INITIALIZED));
    } else {
        return Err(RawErr(ILLEGAL_OWNER));
    }

    if receipt_pda.data_len() < RECEIPT_ACCOUNT_SPACE {
        return Err(RawErr(ACCOUNT_DATA_TOO_SMALL));
    }

    let slot_bytes = slot.to_le_bytes();
    unsafe {
        let dst = receipt_pda.data_mut_ptr();
        copy_nonoverlapping(RECEIPT_MAGIC.as_ptr(), dst, 8);
        copy_nonoverlapping(session_signer.address().as_ref().as_ptr(), dst.add(8), 32);
        // payload[0..73] is contiguous: nonce(8) || commitment(32) || asp_root(32) || venue_id(1)
        copy_nonoverlapping(p, dst.add(40), 73);
        copy_nonoverlapping(slot_bytes.as_ptr(), dst.add(113), 8);
        copy_nonoverlapping(p.add(73), dst.add(121), 8);
    }

    Ok(())
}

/// Tag 2: Atomic zero-plaintext-leak exit guard verified via Solana Instructions Sysvar.
///
/// Payload after 1B tag (`33 + 32 * hash_count` bytes):
///   [0..32]  salt ([u8; 32])
///   [32]     hash_count (u8, 1..=4)
///   [33..]   concatenated 32-byte salted SHA-256 digests (`SHA256(salt || pubkey)`)
#[inline(never)]
fn assert_exit_unlinkability(
    program_id: &Address,
    ctx: &mut InstructionContext,
    payload: &[u8],
) -> Result<(), RawErr> {
    if payload.len() < 33 {
        return Err(RawErr(INVALID_INSTRUCTION_DATA));
    }
    let p = payload.as_ptr();
    let hash_count = unsafe { *p.add(32) } as usize;
    if hash_count == 0
        || hash_count > MAX_FORBIDDEN_HASHES
        || payload.len() != 33 + hash_count * 32
    {
        return Err(RawErr(ERR_INVALID_HASH_LIST as u64));
    }

    let session_signer = next_unique_account(ctx)?;
    let instructions_sysvar = next_unique_account(ctx)?;

    if !session_signer.is_signer() {
        return Err(RawErr(MISSING_REQUIRED_SIGNATURES));
    }
    if !eq32(instructions_sysvar.address(), &INSTRUCTIONS_ID) {
        return Err(RawErr(INVALID_ACCOUNT_DATA));
    }

    let sysvar = unsafe { instructions_sysvar.borrow_unchecked() };
    let len = sysvar.len();
    if len < 4 {
        return Err(RawErr(INVALID_ACCOUNT_DATA));
    }
    let sp = sysvar.as_ptr();
    let data_end = len - 2;

    // num_ixs and current_idx are u16 (<= 65535), so `* 2 + 2` cannot overflow 64-bit usize.
    let num_ixs = unsafe { read_u16_le(sp, 0) } as usize;
    let current_idx = unsafe { read_u16_le(sp, data_end) } as usize;
    if 2 + num_ixs * 2 > data_end || current_idx >= num_ixs {
        return Err(RawErr(INVALID_ACCOUNT_DATA));
    }

    // Reject CPI calls into janus-guard itself.
    let cur_off = unsafe { read_u16_le(sp, 2 + current_idx * 2) } as usize;
    if cur_off + 2 > data_end {
        return Err(RawErr(INVALID_ACCOUNT_DATA));
    }
    let cur_accts = unsafe { read_u16_le(sp, cur_off) } as usize;
    // cur_accts <= 65535 so cur_accts * 33 + 34 cannot overflow 64-bit usize.
    let cur_pid_off = cur_off + 2 + cur_accts * 33;
    if cur_pid_off + 32 > data_end {
        return Err(RawErr(INVALID_ACCOUNT_DATA));
    }
    if !unsafe { eq32_ptr(sp.add(cur_pid_off), program_id.as_ref().as_ptr()) } {
        return Err(RawErr(ERR_CPI_NOT_ALLOWED as u64));
    }

    let forbidden_ptr = unsafe { p.add(33) };
    let mut idx = 0usize;
    while idx < num_ixs {
        if idx != current_idx {
            let off = unsafe { read_u16_le(sp, 2 + idx * 2) } as usize;
            if off + 2 > data_end {
                return Err(RawErr(INVALID_ACCOUNT_DATA));
            }
            let num_metas = unsafe { read_u16_le(sp, off) } as usize;
            let metas_start = off + 2;
            let pid_off = metas_start + num_metas * 33;
            if pid_off + 32 > data_end {
                return Err(RawErr(INVALID_ACCOUNT_DATA));
            }
            if !unsafe { eq32_ptr(sp.add(pid_off), program_id.as_ref().as_ptr()) } {
                let mut m = 0usize;
                while m < num_metas {
                    let key_ptr = unsafe { sp.add(metas_start + m * 33 + 1) };
                    let digest = sha256_salted(p, key_ptr);
                    let mut h_idx = 0usize;
                    while h_idx < hash_count {
                        if unsafe { eq32_ptr(digest.as_ptr(), forbidden_ptr.add(h_idx * 32)) } {
                            return Err(RawErr(ERR_FORBIDDEN_ROOT_EXIT_LINK as u64));
                        }
                        h_idx += 1;
                    }
                    m += 1;
                }
            }
        }
        idx += 1;
    }

    Ok(())
}
