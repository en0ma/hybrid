//! Research-only classic SPL transfer candidate. Keep the original checked
//! path for all cases that do not satisfy the conservative equivalence gate.
//! No new ABI, no Token-2022, no unchecked account casts, no new authority.
use super::*;

fn ordinary_account(data: &[u8], mint: &Pubkey) -> bool {
    data.len() == 165
        && &data[..32] == mint.as_ref()
        && data[108] == 1 // initialized, not frozen
        && data[72..76] == [0; 4] // no delegate
        && data[109..113] == [0; 4] // not native/wrapped SOL
        && data[129..133] == [0; 4] // no close authority
}

fn valid_mint(data: &[u8], decimals: u8) -> bool {
    data.len() == 82
        && data[44] == decimals
        && data[45] == 1
        && matches!(&data[0..4], [0, 0, 0, 0] | [1, 0, 0, 0])
        && matches!(&data[46..50], [0, 0, 0, 0] | [1, 0, 0, 0])
}

/// Account address, custody binding, destination owner, signer and amount
/// checks performed by the calling settlement/withdrawal are unchanged.
/// SPL Transfer still enforces token account authority and checked debit.
/// Explicit mint type/decimals checks reproduce TransferChecked semantics
/// for this conservative subset; every other case retains checked CPI.
#[inline(never)]
pub(super) fn transfer<'a>(
    source: &AccountInfo<'a>,
    mint: &AccountInfo<'a>,
    destination: &AccountInfo<'a>,
    authority: &AccountInfo<'a>,
    token_program: &AccountInfo<'a>,
    amount_and_decimals: (u64, u8),
    signer_seeds: Option<&[&[u8]]>,
) -> ProgramResult {
    let (amount, decimals) = amount_and_decimals;
    let eligible = if amount == 0
        || source.key == destination.key
        || *token_program.key != TOKEN_PROGRAM_ID
        || *source.owner != TOKEN_PROGRAM_ID
        || *destination.owner != TOKEN_PROGRAM_ID
        || *mint.owner != TOKEN_PROGRAM_ID
    {
        false
    } else {
        let src = source.try_borrow_data()?;
        let dst = destination.try_borrow_data()?;
        let mint_data = mint.try_borrow_data()?;
        ordinary_account(&src, mint.key)
            && ordinary_account(&dst, mint.key)
            && &src[32..64] == authority.key.as_ref()
            && valid_mint(&mint_data, decimals)
    };
    if eligible {
        transfer_tokens(
            source,
            destination,
            authority,
            token_program,
            amount,
            signer_seeds,
        )
    } else {
        transfer_checked(
            source,
            mint,
            destination,
            authority,
            token_program,
            amount_and_decimals,
            signer_seeds,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eligibility_is_exact_and_conservative() {
        let mint = Pubkey::new_unique();
        let mut token = [0u8; 165];
        token[..32].copy_from_slice(mint.as_ref());
        token[108] = 1;
        assert!(ordinary_account(&token, &mint));
        assert!(!ordinary_account(&token, &Pubkey::new_unique()));
        assert!(!ordinary_account(&token[..164], &mint));
        for (offset, value) in [(72, 1), (108, 2), (109, 1), (129, 1)] {
            let mut changed = token;
            changed[offset] = value;
            assert!(!ordinary_account(&changed, &mint));
        }
        let mut mint_data = [0u8; 82];
        mint_data[44] = 6;
        mint_data[45] = 1;
        assert!(valid_mint(&mint_data, 6));
        assert!(!valid_mint(&mint_data, 5));
        assert!(!valid_mint(&mint_data[..81], 6));
        for (offset, value) in [(0, 2), (45, 0), (46, 2)] {
            let mut changed = mint_data;
            changed[offset] = value;
            assert!(!valid_mint(&changed, 6));
        }
    }
}
