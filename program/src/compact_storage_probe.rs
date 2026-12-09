//! Isolated read-only SBF research entrypoint. Not a protocol or migration.
use hybrid_state::hot_market_probe::compact_storage::{decode, encode, MAX_FIXED_BYTES};
use solana_program::{
    account_info::AccountInfo, entrypoint::ProgramResult, program_error::ProgramError,
    pubkey::Pubkey,
};

pub fn process(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    if matches!(data.first(), Some(6..=9 | 12..=14 | 47 | 50..=52 | 59)) {
        return super::indexed_market_probe::process(program_id, accounts, data);
    }
    if matches!(data.first(), Some(1..=3)) {
        return resize_snapshot(program_id, accounts, data);
    }
    let [market] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data != [0] || market.is_writable || market.owner != &crate::ID {
        return Err(ProgramError::InvalidAccountData);
    }
    let source = market.try_borrow_data()?;
    if source.len() > MAX_FIXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let key = market.key.to_bytes();
    let mut fixed = source.to_vec();
    let mut compact = vec![0; fixed.len() + 14];
    solana_program::msg!("M87_CODEC_ENCODE");
    solana_program::log::sol_log_compute_units();
    let len =
        encode(&mut fixed, &key, &mut compact).map_err(|_| ProgramError::InvalidAccountData)?;
    solana_program::msg!("M87_CODEC_DECODE");
    solana_program::log::sol_log_compute_units();
    decode(&compact[..len], &key, &mut fixed).map_err(|_| ProgramError::InvalidAccountData)?;
    solana_program::msg!("M87_CODEC_COMPARE");
    solana_program::log::sol_log_compute_units();
    if fixed.as_slice() != &source[..] {
        return Err(ProgramError::InvalidAccountData);
    }
    solana_program::msg!(
        "M87_CODEC_BYTES {} {} {}",
        source.len(),
        len,
        fixed.capacity() + compact.capacity()
    );
    Ok(())
}

// Isolated disposable mirror, not a live market. Its persistent header
// authenticates the source and refund destination; the fixed-layout
// source remains read-only, under the original program's ownership.
const MIRROR_HEADER: usize = 72;
const MIRROR_MAGIC: &[u8; 8] = b"M87MIRR1";

fn resize_snapshot<'a>(
    program_id: &Pubkey,
    accounts: &[AccountInfo<'a>],
    data: &[u8],
) -> ProgramResult {
    use solana_program::{
        instruction::{AccountMeta, Instruction},
        program::invoke,
        rent::Rent,
        sysvar::Sysvar,
    };
    let [source, mirror, sponsor, system] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data.len() != 9
        || source.is_writable
        || source.owner != &crate::ID
        || mirror.owner != program_id
        || !mirror.is_writable
        || !sponsor.is_writable
        || sponsor.owner != &Pubkey::default()
        || !sponsor.data_is_empty()
        || system.key != &Pubkey::default()
        || !system.executable
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.key == b.key))
        || mirror.data_len() < MIRROR_HEADER
        || mirror.data_len() > MIRROR_HEADER + MAX_FIXED_BYTES + 14
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let init = data[0] == 1;
    let cap = u64::from_le_bytes(data[1..9].try_into().unwrap());
    {
        let old = mirror.try_borrow_data()?;
        if init {
            if !mirror.is_signer || !sponsor.is_signer {
                return Err(ProgramError::MissingRequiredSignature);
            }
            if old.len() != MIRROR_HEADER || old.iter().any(|x| *x != 0) {
                return Err(ProgramError::InvalidAccountData);
            }
        } else if &old[..8] != MIRROR_MAGIC
            || old[8..40] != source.key.to_bytes()
            || old[40..72] != sponsor.key.to_bytes()
        {
            return Err(ProgramError::InvalidSeeds);
        }
    }
    let original = source.try_borrow_data()?;
    if original.len() > MAX_FIXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let key = source.key.to_bytes();
    let mut fixed = original.to_vec();
    let mut compact = vec![0; fixed.len() + 14];
    // Validate the existing snapshot too, before allocating new rent.
    if !init {
        let old = mirror.try_borrow_data()?;
        decode(&old[MIRROR_HEADER..], &key, &mut fixed)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        fixed.copy_from_slice(&original);
    }
    let len =
        encode(&mut fixed, &key, &mut compact).map_err(|_| ProgramError::InvalidAccountData)?;
    let new_len = MIRROR_HEADER + len;
    let rent = Rent::get()?;
    let old_min = rent.minimum_balance(mirror.data_len());
    let new_min = rent.minimum_balance(new_len);
    let old_lamports = mirror.lamports();
    // Preserve unsolicited lamports rather than credit them to a sponsor.
    let surplus = old_lamports
        .checked_sub(old_min)
        .ok_or(ProgramError::AccountNotRentExempt)?;
    let target = new_min
        .checked_add(surplus)
        .ok_or(ProgramError::InvalidAccountData)?;
    let top_up = target.saturating_sub(old_lamports);
    let refund = old_lamports.saturating_sub(target);
    if top_up > cap {
        return Err(ProgramError::InsufficientFunds);
    }
    if top_up != 0 {
        if !sponsor.is_signer {
            return Err(ProgramError::MissingRequiredSignature);
        }
        if sponsor.lamports() < top_up {
            return Err(ProgramError::InsufficientFunds);
        }
        let mut transfer = Vec::with_capacity(12);
        transfer.extend_from_slice(&2u32.to_le_bytes());
        transfer.extend_from_slice(&top_up.to_le_bytes());
        invoke(
            &Instruction {
                program_id: *system.key,
                accounts: vec![
                    AccountMeta::new(*sponsor.key, true),
                    AccountMeta::new(*mirror.key, false),
                ],
                data: transfer,
            },
            &[sponsor.clone(), mirror.clone(), system.clone()],
        )?;
    }
    mirror.resize(new_len)?;
    {
        let mut out = mirror.try_borrow_mut_data()?;
        out[..8].copy_from_slice(MIRROR_MAGIC);
        out[8..40].copy_from_slice(&key);
        out[40..72].copy_from_slice(&sponsor.key.to_bytes());
        out[MIRROR_HEADER..].copy_from_slice(&compact[..len]);
    }
    if mirror.lamports().checked_sub(refund) != Some(target) {
        return Err(ProgramError::InvalidAccountData);
    }
    if refund != 0 {
        let recipient = sponsor
            .lamports()
            .checked_add(refund)
            .ok_or(ProgramError::InvalidAccountData)?;
        **mirror.try_borrow_mut_lamports()? = target;
        **sponsor.try_borrow_mut_lamports()? = recipient;
    }
    if !rent.is_exempt(mirror.lamports(), new_len) {
        return Err(ProgramError::AccountNotRentExempt);
    }
    decode(
        &mirror.try_borrow_data()?[MIRROR_HEADER..],
        &key,
        &mut fixed,
    )
    .map_err(|_| ProgramError::InvalidAccountData)?;
    if fixed.as_slice() != &original[..] {
        return Err(ProgramError::InvalidAccountData);
    }
    solana_program::msg!("M87_RESIZE {} {} {} {}", new_len, target, top_up, refund);
    // Deliberate failure AFTER resize, data write and lamport movement.
    // Only the research entrypoint has this diagnostic opcode.
    if data[0] == 3 {
        return Err(ProgramError::Custom(87));
    }
    Ok(())
}
