//! Dedicated withdrawal-only runtime research ELF. Not a market program,
//! not a replacement for legacy, lazy, passive or aggregate-guard paths.
//! Uses the same canonical searches, strict state codecs and checked CPI
//! as the existing unguarded withdrawal; excludes all other opcodes.
use hybrid_state::{CustodyState, MakerBalance, MarketHeader};
use pinocchio::{
    account::AccountView,
    address::Address,
    cpi::{Seed, Signer},
    error::ProgramError,
    ProgramResult,
};
use pinocchio_token::instructions::TransferChecked;
use solana_program::pubkey::Pubkey;

#[inline(always)]
fn key(account: &AccountView) -> Pubkey {
    Pubkey::new_from_array(*account.address().as_array())
}

pub(super) fn execute(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if *program_id.as_array() != super::ID.to_bytes()
        || data.len() != 10
        || data[0] != 14
        || data[1] > 1
    {
        return Err(ProgramError::InvalidInstructionData);
    }
    let [market, custody_account, balance_account, maker, vault, destination, mint, authority, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    // Fail closed for every market configuration except the narrowly
    // scoped legacy collateralized fixture. Aggregate guard not ported.
    if !market.owned_by(program_id)
        || !custody_account.owned_by(program_id)
        || !balance_account.owned_by(program_id)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    let header = MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if header.flags != hybrid_state::MARKET_FLAG_COLLATERALIZED_ACTIVE {
        return Err(ProgramError::InvalidAccountData);
    }
    let amount = u64::from_le_bytes(
        data[2..10]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if amount == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !custody_account.is_writable()
        || !balance_account.is_writable()
        || !vault.is_writable()
        || !destination.is_writable()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let pid = Pubkey::new_from_array(*program_id.as_array());
    let mk = key(market);
    let owner = key(maker);
    #[cfg(not(feature = "cu-pinocchio-cached"))]
    let expected_custody = Pubkey::find_program_address(&[b"custody", mk.as_ref()], &pid).0;
    #[cfg(not(feature = "cu-pinocchio-cached"))]
    if key(custody_account) != expected_custody {
        return Err(ProgramError::InvalidSeeds);
    }
    let mut custody = CustodyState::decode_from(&custody_account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    // Research on canonical initialization only; provenance is not yet
    // independently established for all production/migrated state.
    #[cfg(feature = "cu-pinocchio-cached")]
    if key(custody_account)
        != Pubkey::create_program_address(&[b"custody", mk.as_ref(), &[custody.bump]], &pid)
            .map_err(|_| ProgramError::InvalidSeeds)?
    {
        return Err(ProgramError::InvalidSeeds);
    }
    if custody.market != mk.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    #[cfg(not(feature = "cu-pinocchio-cached"))]
    let expected_balance =
        Pubkey::find_program_address(&[b"maker-balance", mk.as_ref(), owner.as_ref()], &pid).0;
    #[cfg(not(feature = "cu-pinocchio-cached"))]
    if key(balance_account) != expected_balance {
        return Err(ProgramError::InvalidSeeds);
    }
    let mut balance = MakerBalance::decode_from(&balance_account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    #[cfg(feature = "cu-pinocchio-cached")]
    if key(balance_account)
        != Pubkey::create_program_address(
            &[
                b"maker-balance",
                mk.as_ref(),
                owner.as_ref(),
                &[balance.bump],
            ],
            &pid,
        )
        .map_err(|_| ProgramError::InvalidSeeds)?
    {
        return Err(ProgramError::InvalidSeeds);
    }
    if balance.market != mk.to_bytes() || balance.owner != owner.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    if token_program.address() != &pinocchio_token::ID
        || !destination.owned_by(&pinocchio_token::ID)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    let destination_mint: [u8; 32] = {
        let data = destination.try_borrow()?;
        if data.len() < 165 || data[108] == 0 || data[32..64] != owner.to_bytes() {
            return Err(ProgramError::InvalidAccountData);
        }
        data[..32]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?
    };
    let (expected_authority, bump) =
        Pubkey::find_program_address(&[b"vault-authority", mk.as_ref()], &pid);
    if key(authority) != expected_authority {
        return Err(ProgramError::InvalidSeeds);
    }
    let (expected_mint, expected_vault, decimals) = if data[1] == 0 {
        (custody.base_mint, custody.base_vault, custody.base_decimals)
    } else {
        (
            custody.quote_mint,
            custody.quote_vault,
            custody.quote_decimals,
        )
    };
    if key(mint).to_bytes() != expected_mint
        || key(vault).to_bytes() != expected_vault
        || destination_mint != expected_mint
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if data[1] == 0 {
        balance.free_base = balance
            .free_base
            .checked_sub(amount)
            .ok_or(ProgramError::InsufficientFunds)?;
        custody.total_base = custody
            .total_base
            .checked_sub(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
    } else {
        balance.free_quote = balance
            .free_quote
            .checked_sub(amount)
            .ok_or(ProgramError::InsufficientFunds)?;
        custody.total_quote = custody
            .total_quote
            .checked_sub(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
    }
    let bump_seed = [bump];
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(mk.as_ref()),
        Seed::from(bump_seed.as_slice()),
    ];
    TransferChecked {
        from: vault,
        mint,
        to: destination,
        authority,
        amount,
        decimals,
    }
    .invoke_signed(&[Signer::from(&seeds)])?;
    #[cfg(not(feature = "cu-pinocchio-fields"))]
    {
        balance
            .encode_into(&mut balance_account.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        custody
            .encode_into(&mut custody_account.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    #[cfg(feature = "cu-pinocchio-fields")]
    {
        let (free, total) = if data[1] == 0 {
            (balance.free_base, custody.total_base)
        } else {
            (balance.free_quote, custody.total_quote)
        };
        let mut maker_data = balance_account.try_borrow_mut()?;
        let mut custody_data = custody_account.try_borrow_mut()?;
        hybrid_state::withdrawal_fields::store_withdrawal_fields(
            &mut maker_data,
            &mut custody_data,
            data[1],
            free,
            total,
        )
        .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    Ok(())
}
