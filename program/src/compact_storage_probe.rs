//! Isolated read-only SBF research entrypoint. Not a protocol or migration.
use hybrid_state::hot_market_probe::compact_storage::{decode, encode, MAX_FIXED_BYTES};
use solana_program::{account_info::AccountInfo, entrypoint::ProgramResult, program_error::ProgramError, pubkey::Pubkey};

pub fn process(_program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let [market] = accounts else { return Err(ProgramError::NotEnoughAccountKeys); };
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
    let len = encode(&mut fixed, &key, &mut compact).map_err(|_| ProgramError::InvalidAccountData)?;
    solana_program::msg!("M87_CODEC_DECODE");
    solana_program::log::sol_log_compute_units();
    decode(&compact[..len], &key, &mut fixed).map_err(|_| ProgramError::InvalidAccountData)?;
    solana_program::msg!("M87_CODEC_COMPARE");
    solana_program::log::sol_log_compute_units();
    if fixed.as_slice() != &source[..] {
        return Err(ProgramError::InvalidAccountData);
    }
    solana_program::msg!("M87_CODEC_BYTES {} {} {}", source.len(), len, fixed.capacity() + compact.capacity());
    Ok(())
}
