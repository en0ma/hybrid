//! Select the additive integrated ABI before the legacy aggregate guard.
//! No raw-pointer deserialization, unsafe casts, fallback after execution,
//! or interpretation of a legacy market as an integrated ledger.
use solana_program::{
    account_info::AccountInfo, program_error::ProgramError, pubkey::Pubkey,
};
use std::cell::{Ref, RefMut};

const MAGIC: [u8; 8] = hybrid_state::hot_market_probe::MAGIC;

fn new_market_request(data: &[u8]) -> bool {
    data.len() == 19 && data[..2] == [47, 6]
}

fn integrated_header(bytes: &[u8]) -> Result<bool, ProgramError> {
    if !bytes.starts_with(&MAGIC) {
        return Ok(false);
    }
    // Only the reviewed layout-6 candidate is reachable from the default
    // entrypoint. Research layouts 0–5 are not implicitly migrated.
    if bytes.len() < hybrid_state::hot_market_probe::HEADER || bytes[296] != 6 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(true)
}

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
    integrated_header(&market.try_borrow_data()?)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializer_abi_is_disjoint() {
        assert!(!new_market_request(&[47, 6, 6]));
        assert!(!new_market_request(&[47, 6]));
        let mut data = [0; 19];
        data[..3].copy_from_slice(&[47, 6, 8]);
        assert!(new_market_request(&data));
        data[1] = 5;
        assert!(!new_market_request(&data));
    }

    #[test]
    fn malformed_integrated_headers_do_not_fall_through() {
        assert_eq!(integrated_header(&[0; 320]), Ok(false));
        assert_eq!(
            integrated_header(&MAGIC),
            Err(ProgramError::InvalidAccountData)
        );
        let mut data = [0; 320];
        data[..8].copy_from_slice(&MAGIC);
        for layout in 0..=7 {
            data[296] = layout;
            assert_eq!(
                integrated_header(&data),
                if layout == 6 {
                    Ok(true)
                } else {
                    Err(ProgramError::InvalidAccountData)
                }
            );
        }
    }
}
