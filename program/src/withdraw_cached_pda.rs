//! Experimental withdrawal-only cached canonical PDA validation.
//! The stored bump is written during trusted canonical initialization,
//! not supplied by an instruction or wallet. For this research build,
//! test the same authenticated account identities via one derivation.
//! No production activation until creation/history/migration invariants
//! and adversarial SBF tests have been independently reviewed.
use super::*;

fn verify_address(
    program_id: &Pubkey,
    address: &Pubkey,
    seeds: &[&[u8]],
) -> ProgramResult {
    let derived = Pubkey::create_program_address(seeds, program_id)
        .map_err(|_| ProgramError::InvalidSeeds)?;
    if derived != *address {
        return Err(ProgramError::InvalidSeeds);
    }
    Ok(())
}

pub(super) fn load_custody(
    program_id: &Pubkey,
    market: &AccountInfo,
    custody: &AccountInfo,
) -> Result<hybrid_state::CustodyState, ProgramError> {
    if market.owner != program_id || custody.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let state = hybrid_state::CustodyState::decode_from(&custody.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != market.key.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    verify_address(
        program_id,
        custody.key,
        &[b"custody", market.key.as_ref(), &[state.bump]],
    )?;
    Ok(state)
}

pub(super) fn load_maker(
    program_id: &Pubkey,
    market: &AccountInfo,
    balance: &AccountInfo,
    maker: &AccountInfo,
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if balance.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let state = hybrid_state::MakerBalance::decode_from(&balance.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != market.key.to_bytes() || state.owner != maker.key.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    verify_address(
        program_id,
        balance.key,
        &[
            b"maker-balance",
            market.key.as_ref(),
            maker.key.as_ref(),
            &[state.bump],
        ],
    )?;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_bump_reproduces_canonical_address_and_rejects_substitution() {
        for _ in 0..128 {
            let market = Pubkey::new_unique();
            let maker = Pubkey::new_unique();
            let seeds = [b"maker-balance".as_slice(), market.as_ref(), maker.as_ref()];
            let (key, bump) = Pubkey::find_program_address(&seeds, &ID);
            assert!(verify_address(
                &ID,
                &key,
                &[seeds[0], seeds[1], seeds[2], &[bump]],
            )
            .is_ok());
            assert!(verify_address(
                &ID,
                &Pubkey::new_unique(),
                &[seeds[0], seeds[1], seeds[2], &[bump]],
            )
            .is_err());
            assert!(verify_address(
                &ID,
                &key,
                &[seeds[0], seeds[1], seeds[2], &[bump.wrapping_sub(1)]],
            )
            .is_err());
        }
    }
}
