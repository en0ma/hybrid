//! Select the additive integrated ABI before the legacy aggregate guard.
//! No raw-pointer deserialization, unsafe casts, fallback after execution,
//! or interpretation of a legacy market as an integrated ledger.
use solana_program::{account_info::AccountInfo, program_error::ProgramError, pubkey::Pubkey};
use std::cell::{Ref, RefMut};

use super::integrated_abi::{integrated_header, new_market_request, MAGIC};

pub(super) fn is_integrated(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> Result<bool, ProgramError> {
    if new_market_request(data) {
        // Existing legacy initialization is exactly three bytes and
        // thirteen accounts. No reinterpretation of old requests.
        return Ok(true);
    }
    let Some(market) = accounts.first() else {
        return Ok(false);
    };
    if market.owner != program_id || market.data_len() < MAGIC.len() {
        return Ok(false);
    }
    integrated_header(&market.try_borrow_data()?).map_err(|_| ProgramError::InvalidAccountData)
}

// AccountInfo's runtime-provided borrow guards are retained. The shared
// processor authenticates addresses, ownership, data shape and token
// balances exactly as in the isolated research backend.
pub(super) trait AccountAccess {
    fn address(&self) -> &Pubkey;
    fn owned_by(&self, owner: &Pubkey) -> bool;
    fn is_signer(&self) -> bool;
    fn is_writable(&self) -> bool;
    fn try_borrow(&self) -> Result<Ref<'_, [u8]>, ProgramError>;
    fn try_borrow_mut(&self) -> Result<RefMut<'_, [u8]>, ProgramError>;
}

impl AccountAccess for AccountInfo<'_> {
    fn address(&self) -> &Pubkey {
        self.key
    }
    fn owned_by(&self, owner: &Pubkey) -> bool {
        self.owner == owner
    }
    fn is_signer(&self) -> bool {
        self.is_signer
    }
    fn is_writable(&self) -> bool {
        self.is_writable
    }
    fn try_borrow(&self) -> Result<Ref<'_, [u8]>, ProgramError> {
        self.try_borrow_data().map(|r| Ref::map(r, |d| &**d))
    }
    fn try_borrow_mut(&self) -> Result<RefMut<'_, [u8]>, ProgramError> {
        self.try_borrow_mut_data()
            .map(|r| RefMut::map(r, |d| &mut **d))
    }
}
