use super::legacy_native_custody::create_pda;
use super::legacy_native_readonly::{
    load_active_ask_page, load_active_bid_page, load_owner_page_box, owner_tag,
};
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::pubkey::Pubkey;

fn page_seed(side: u8) -> &'static [u8] {
    if side == 0 {
        b"ask-page"
    } else {
        b"bid-page"
    }
}
fn sidecar_seed(side: u8) -> &'static [u8] {
    if side == 0 {
        b"ask-owner-page"
    } else {
        b"bid-owner-page"
    }
}
fn canonical(
    program_id: &Pubkey,
    market: &Pubkey,
    side: u8,
    index: u32,
) -> ((Pubkey, u8), (Pubkey, u8)) {
    let n = index.to_le_bytes();
    (
        Pubkey::find_program_address(&[page_seed(side), market.as_ref(), &n], program_id),
        Pubkey::find_program_address(&[sidecar_seed(side), market.as_ref(), &n], program_id),
    )
}
#[inline(never)]
pub(super) fn recreate_tail(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 2 || data[1] > 1 || accounts.len() != 7 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let side = data[1];
    let market = &accounts[0];
    let head = &accounts[1];
    let head_owner = &accounts[2];
    let tail = &accounts[3];
    let tail_owner = &accounts[4];
    let payer = &accounts[5];
    let system = &accounts[6];
    if !market.owned_by(program_id)
        || !head.owned_by(program_id)
        || !head_owner.owned_by(program_id)
        || !market.is_writable()
        || !payer.is_writable()
        || !payer.is_signer()
        || !tail.is_writable()
        || !tail_owner.is_writable()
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
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !header.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let ((expected_head, _), _) = canonical(
        &Pubkey::new_from_array(*program_id.as_array()),
        &Pubkey::new_from_array(*market.address().as_array()),
        side,
        0,
    );
    let ((expected_tail, page_bump), (expected_owner, owner_bump)) = canonical(
        &Pubkey::new_from_array(*program_id.as_array()),
        &Pubkey::new_from_array(*market.address().as_array()),
        side,
        1,
    );
    if head.address().as_array() != &expected_head.to_bytes()
        || tail.address().as_array() != &expected_tail.to_bytes()
        || tail_owner.address().as_array() != &expected_owner.to_bytes()
    {
        return Err(ProgramError::InvalidSeeds);
    }
    // Only detached canonical page PDAs can be recreated. Do not link the
    // empty page into the head: legacy maker cancellation requires next=None.
    if side == 0 {
        if header.reserved2 != *head_owner.address().as_array() {
            return Err(ProgramError::InvalidSeeds);
        }
        let page = load_active_ask_page(head)?;
        let owner = load_owner_page_box(head_owner)?;
        owner
            .validate_parallel(&page)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if page.links() != hybrid_state::PageLinks::new(0, None, None)
            || header.ask_count as usize != page.len()
        {
            return Err(ProgramError::InvalidAccountData);
        }
    } else {
        if header.bid_owner_tag() != owner_tag(head_owner.address()) {
            return Err(ProgramError::InvalidSeeds);
        }
        let page = load_active_bid_page(head)?;
        let mut owner = Box::new(hybrid_state::BidOwnerPage::default());
        hybrid_state::BidOwnerPage::decode_into(&head_owner.try_borrow()?, &mut owner)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if page.links() != hybrid_state::PageLinks::new(0, None, None)
            || owner.links() != page.links()
            || owner.len() != page.len()
            || header.bid_count() as usize != page.len()
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    let index = 1u32.to_le_bytes();
    let (page_space, owner_space) = if side == 0 {
        (
            hybrid_state::ASK_PAGE_BYTES,
            hybrid_state::ASK_OWNER_PAGE_BYTES,
        )
    } else {
        (
            hybrid_state::BID_PAGE_BYTES,
            hybrid_state::BID_OWNER_PAGE_BYTES,
        )
    };
    create_pda(
        program_id,
        payer,
        tail,
        system,
        &[page_seed(side), market.address().as_array(), &index],
        page_bump,
        page_space,
    )?;
    create_pda(
        program_id,
        payer,
        tail_owner,
        system,
        &[sidecar_seed(side), market.address().as_array(), &index],
        owner_bump,
        owner_space,
    )?;
    let links = hybrid_state::PageLinks::new(1, None, None);
    if side == 0 {
        let mut page = Box::new(hybrid_state::AskPage::default());
        let mut owner = Box::new(hybrid_state::AskOwnerPage::default());
        page.set_links(links);
        owner.set_links(links);
        page.encode_into(&mut tail.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        owner
            .encode_into(&mut tail_owner.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    } else {
        let mut page = Box::new(hybrid_state::BidPage::default());
        let mut owner = Box::new(hybrid_state::BidOwnerPage::default());
        page.set_links(links);
        owner.set_links(links);
        page.encode_into(&mut tail.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        owner
            .encode_into(&mut tail_owner.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    Ok(())
}

fn validate_empty_detached(
    side: u8,
    index: u32,
    page: &AccountView,
    owner: &AccountView,
) -> ProgramResult {
    let detached = hybrid_state::PageLinks::new(index, None, None);
    if side == 0 {
        let p = load_active_ask_page(page)?;
        let o = load_owner_page_box(owner)?;
        if !p.is_empty() || !o.is_empty() || p.links() != detached || o.links() != detached {
            return Err(ProgramError::InvalidAccountData);
        }
    } else {
        let p = load_active_bid_page(page)?;
        let mut o = Box::new(hybrid_state::BidOwnerPage::default());
        hybrid_state::BidOwnerPage::decode_into(&owner.try_borrow()?, &mut o)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if !p.is_empty() || !o.is_empty() || p.links() != detached || o.links() != detached {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    Ok(())
}

pub(super) fn close_detached(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 6 || data[1] > 1 || accounts.len() != 3 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let side = data[1];
    let index = u32::from_le_bytes(
        data[2..6]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if index == 0 || index > 7 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let page = &accounts[1];
    let owners = &accounts[2];
    if !market.owned_by(program_id)
        || !page.owned_by(program_id)
        || !owners.owned_by(program_id)
        || !market.is_writable()
        || !page.is_writable()
        || !owners.is_writable()
        || market.address() == page.address()
        || market.address() == owners.address()
        || page.address() == owners.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !header.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let ((expected_page, _), (expected_owner, _)) = canonical(
        &Pubkey::new_from_array(*program_id.as_array()),
        &Pubkey::new_from_array(*market.address().as_array()),
        side,
        index,
    );
    if page.address().as_array() != &expected_page.to_bytes()
        || owners.address().as_array() != &expected_owner.to_bytes()
    {
        return Err(ProgramError::InvalidSeeds);
    }
    validate_empty_detached(side, index, page, owners)?;
    // Neither account may be trusted merely because it is empty: require
    // its canonical PDA and a detached, canonical page index.
    let credit = page
        .lamports()
        .checked_add(owners.lamports())
        .ok_or(ProgramError::InvalidAccountData)?;
    let next = market
        .lamports()
        .checked_add(credit)
        .ok_or(ProgramError::InvalidAccountData)?;
    market.set_lamports(next);
    page.close()?;
    owners.close()?;
    Ok(())
}
