use super::legacy_native_custody::{create_pda, initialize_custody};
use super::legacy_native_readonly::owner_tag;
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::{pubkey::Pubkey, rent::Rent, sysvar::Sysvar};

/// Opcode 47: initialize a newly allocated, signed, zero-filled market and
/// its canonical empty head pages, activating custody in the same instruction.
/// Data: [47, base decimals, quote decimals]. Initial active-only defaults:
/// Q64 sqrt price, zero passive liquidity, unit lots and sequence 1.
/// Accounts: identical first nine accounts to opcode 11, then writable
/// canonical ASK page, ASK owners, BID page and BID owners at index zero.
#[inline(never)]
pub(super) fn initialize_active_market(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 3 || data[0] != 47 || accounts.len() != 13 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let payer = &accounts[2];
    let system = &accounts[7];
    if !market.is_signer() || !payer.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id)
        || !market.is_writable()
        || !payer.is_writable()
        || system.address().as_array() != &[0; 32]
        || market.data_len() != hybrid_state::MARKET_HEADER_BYTES
        || !Rent::get()?.is_exempt(market.lamports(), market.data_len())
        || market.try_borrow()?.iter().any(|byte| *byte != 0)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    for (i, account) in accounts.iter().enumerate() {
        if accounts[i + 1..]
            .iter()
            .any(|other| account.address() == other.address())
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    // A new market must not inherit inventory or third-party token authority.
    validate_empty_vault(&accounts[5])?;
    validate_empty_vault(&accounts[6])?;
    let index = 0u32.to_le_bytes();
    let specs: [(&[u8], usize); 4] = [
        (b"ask-page", hybrid_state::ASK_PAGE_BYTES),
        (b"ask-owner-page", hybrid_state::ASK_OWNER_PAGE_BYTES),
        (b"bid-page", hybrid_state::BID_PAGE_BYTES),
        (b"bid-owner-page", hybrid_state::BID_OWNER_PAGE_BYTES),
    ];
    let mut bumps = [0u8; 4];
    for (i, (seed, _)) in specs.iter().enumerate() {
        let target = &accounts[9 + i];
        let (expected, bump) = Pubkey::find_program_address(
            &[seed, market.address().as_array(), &index],
            &Pubkey::new_from_array(*program_id.as_array()),
        );
        if target.address().as_array() != &expected.to_bytes() {
            return Err(ProgramError::InvalidSeeds);
        }
        if !target.owned_by(&Address::new_from_array([0; 32]))
            || target.data_len() != 0
            || !target.is_writable()
        {
            return Err(ProgramError::InvalidAccountData);
        }
        bumps[i] = bump;
    }

    let mut header = hybrid_state::MarketHeader::new(1, hybrid_engine::Q64, 0, 1, 1);
    header.reserved2 = *accounts[10].address().as_array();
    header.set_bid_owner_tag(owner_tag(accounts[12].address()));
    header
        .encode_into(&mut market.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    // Reuse the existing custody validation and activation path. Any
    // subsequent page creation error rolls back custody and header writes.
    initialize_custody(program_id, &accounts[..9], &[11, data[1], data[2]])?;
    for (i, (seed, space)) in specs.iter().enumerate() {
        let target = &accounts[9 + i];
        create_pda(
            program_id,
            payer,
            target,
            system,
            &[seed, market.address().as_array(), &index],
            bumps[i],
            *space,
        )?;
        encode_empty_head(target, i)?;
    }
    Ok(())
}

// Classic SPL accounts only. Reject frozen, delegated, native and externally
// closeable vaults before binding them; opcode 11 separately verifies mint
// and canonical vault authority. No changes to the legacy activation path.
fn validate_empty_vault(vault: &AccountView) -> ProgramResult {
    if !vault.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let bytes = vault.try_borrow()?;
    if bytes.len() != 165
        || bytes[64..72] != [0; 8]
        || bytes[72..76] != [0; 4]
        || bytes[108] != 1
        || bytes[109..113] != [0; 4]
        || bytes[121..129] != [0; 8]
        || bytes[129..133] != [0; 4]
    {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

#[inline(never)]
fn encode_empty_head(target: &AccountView, index: usize) -> ProgramResult {
    let links = hybrid_state::PageLinks::new(0, None, None);
    let mut bytes = target.try_borrow_mut()?;
    let result = match index {
        0 => {
            let mut page = Box::new(hybrid_state::AskPage::default());
            page.set_links(links);
            page.encode_into(&mut bytes)
        }
        2 => {
            let mut page = Box::new(hybrid_state::BidPage::default());
            page.set_links(links);
            page.encode_into(&mut bytes)
        }
        1 | 3 => {
            let mut page = Box::new(hybrid_state::AskOwnerPage::default());
            page.set_links(links);
            page.encode_into(&mut bytes)
        }
        _ => return Err(ProgramError::InvalidInstructionData),
    };
    result.map_err(|_| ProgramError::InvalidAccountData)
}
