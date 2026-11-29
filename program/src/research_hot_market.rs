//! Withdrawal-only integrated-state research ELF. Never deploy.
use hybrid_state::{hot_market_probe::HotMarket, StateError};
use pinocchio::{account::AccountView,address::Address,cpi::{Seed, Signer},error::ProgramError,ProgramResult};
use pinocchio_token::instructions::TransferChecked;

fn amount(account: &AccountView, mint: &[u8], owner: &[u8]) -> Result<u64, ProgramError> {
    if !account.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let d = account.try_borrow()?;
    if d.len() != 165 || d[..32] != *mint || d[32..64] != *owner || d[108] != 1 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(u64::from_le_bytes(d[64..72].try_into().map_err(|_| ProgramError::InvalidAccountData)?))
}

pub(super) fn execute(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    if *program_id.as_array() != super::ID.to_bytes() || data.len() != 20
        || data[0] != 14 || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let [market,maker,base,quote,destination,mint,authority,token] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !maker.is_signer() { return Err(ProgramError::MissingRequiredSignature); }
    if !market.owned_by(program_id) || token.address() != &pinocchio_token::ID
        || !destination.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let asset = usize::from(data[1]);
    let vaults = [base,quote];
    let vault = vaults[asset];
    if !market.is_writable() || !vault.is_writable() || !destination.is_writable()
        || destination.address() == base.address() || destination.address() == quote.address() {
        return Err(ProgramError::InvalidAccountData);
    }
    let amount_out = u64::from_le_bytes(data[2..10].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    if amount_out == 0 { return Err(ProgramError::InvalidInstructionData); }
    let index = u16::from_le_bytes(data[10..12].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let generation = u64::from_le_bytes(data[12..20].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let (bump, decimals, floors) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut state = HotMarket::load(&mut bytes,market.address().as_array()).map_err(|_| ProgramError::InvalidAccountData)?;
        if base.address().as_array() != state.vault(0) || quote.address().as_array() != state.vault(1)
            || mint.address().as_array() != state.mint(asset)
            || authority.address().as_array() != state.authority() {
            return Err(ProgramError::InvalidAccountData);
        }
        let plan = state.plan(data[1],index,generation,maker.address().as_array(),amount_out)
            .map_err(|e| match e {
                StateError::InvalidOwner => ProgramError::InvalidSeeds,
                StateError::Unauthorized => ProgramError::InsufficientFunds,
                _ => ProgramError::InvalidAccountData,
            })?;
        {
            let d = destination.try_borrow()?;
            if d.len()!=165 || d[..32]!=*state.mint(asset) || d[32..64]!=*maker.address().as_array() || d[108]==0 {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let balances = [amount(base,state.mint(0),state.authority())?,amount(quote,state.mint(1),state.authority())?];
        let bump=state.authority_bump();
        let decimals=state.decimals(asset);
        // Stored binding is trusted only for this seeded research fixture.
        // CPI verifies signer seeds; no caller-provided bump is accepted.
        state.debit(data[1],index,generation,maker.address().as_array(),amount_out,balances)
            .map_err(|e| if e==StateError::Unauthorized { ProgramError::InsufficientFunds } else { ProgramError::InvalidAccountData })?;
        (bump,decimals,plan.floor_after)
    };
    let bump_seed=[bump];
    let seeds=[Seed::from(b"vault-authority".as_slice()),Seed::from(market.address().as_array().as_slice()),Seed::from(bump_seed.as_slice())];
    TransferChecked {from:vault,mint,to:destination,authority,amount:amount_out,decimals}
        .invoke_signed(&[Signer::from(&seeds)])?;
    // Verify real post-CPI amounts, not simply projected arithmetic.
    let mut bytes=market.try_borrow_mut()?;
    let state=HotMarket::load(&mut bytes,market.address().as_array()).map_err(|_|ProgramError::InvalidAccountData)?;
    if amount(base,state.mint(0),state.authority())?<floors[0]
        || amount(quote,state.mint(1),state.authority())?<floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}
