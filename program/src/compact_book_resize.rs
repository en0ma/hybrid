//! Candidate authenticated head-page resize primitive. Not dispatched.
//! Both pages must remain logically identical; no order mutation occurs.
//! Explicit market-authority maintenance only, not a prerequisite for
//! ordinary trading. Do not expose until every book consumer is compatible.
use super::*;
use hybrid_state::compact_book_resize::{plan_rent_change, BookResizePlan, ResizePolicy};
use hybrid_state::{AskOwnerPage, AskPage, BidPage, PageLinks, ASK_OWNER_BYTES};

fn validate_head_data(
    side: u8,
    count: usize,
    page: &[u8],
    owners: &[u8],
) -> Result<usize, ProgramError> {
    let invalid = |_| ProgramError::InvalidAccountData;
    let mut owner = Box::new(AskOwnerPage::default());
    AskOwnerPage::decode_compact_into(owners, &mut owner).map_err(invalid)?;
    let links = PageLinks::new(0, None, None);
    if owner.links() != links || owner.as_slice().contains(&[0; ASK_OWNER_BYTES]) {
        return Err(ProgramError::InvalidAccountData);
    }
    let len = match side {
        0 => {
            let mut book = Box::new(AskPage::default());
            AskPage::decode_compact_into(page, &mut book).map_err(invalid)?;
            owner.validate_parallel(&book).map_err(invalid)?;
            if book.links() != links {
                return Err(ProgramError::InvalidAccountData);
            }
            book.len()
        }
        1 => {
            let mut book = Box::new(BidPage::default());
            BidPage::decode_compact_into(page, &mut book).map_err(invalid)?;
            if book.links() != links || book.len() != owner.len() {
                return Err(ProgramError::InvalidAccountData);
            }
            book.len()
        }
        _ => return Err(ProgramError::InvalidInstructionData),
    };
    if len != count {
        return Err(ProgramError::InvalidAccountData);
    }
    let capacity =
        hybrid_state::compact_book_capacity(page.len(), owners.len()).map_err(invalid)?;
    if len > capacity {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(len)
}

/// Authenticate the canonical standalone pair without any resize or CPI.
pub(super) fn authenticate_head(
    program_id: &Pubkey,
    market: &AccountInfo,
    page: &AccountInfo,
    owners: &AccountInfo,
    side: u8,
) -> Result<usize, ProgramError> {
    if side > 1
        || [market, page, owners]
            .iter()
            .any(|a| a.owner != program_id || !a.is_writable)
        || market.key == page.key
        || market.key == owners.key
        || page.key == owners.key
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !header.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let (page_seed, owner_seed, count): (&[u8], &[u8], usize) = if side == 0 {
        if header.reserved2 != owners.key.to_bytes() {
            return Err(ProgramError::InvalidSeeds);
        }
        (b"ask-page", b"ask-owner-page", header.ask_count as usize)
    } else {
        if header.bid_owner_tag() != owner_tag(owners.key) {
            return Err(ProgramError::InvalidSeeds);
        }
        (b"bid-page", b"bid-owner-page", header.bid_count() as usize)
    };
    let index = 0u32.to_le_bytes();
    let expected_page =
        Pubkey::find_program_address(&[page_seed, market.key.as_ref(), &index], program_id).0;
    let expected_owner =
        Pubkey::find_program_address(&[owner_seed, market.key.as_ref(), &index], program_id).0;
    if *page.key != expected_page || *owners.key != expected_owner {
        return Err(ProgramError::InvalidSeeds);
    }
    let live = validate_head_data(
        side,
        count,
        &page.try_borrow_data()?,
        &owners.try_borrow_data()?,
    )?;
    Ok(live)
}

fn top_up<'a>(
    payer: &AccountInfo<'a>,
    target: &AccountInfo<'a>,
    system: &AccountInfo<'a>,
    amount: u64,
) -> ProgramResult {
    if amount == 0 {
        return Ok(());
    }
    let mut data = Vec::with_capacity(12);
    data.extend_from_slice(&2u32.to_le_bytes());
    data.extend_from_slice(&amount.to_le_bytes());
    let instruction = Instruction {
        program_id: Pubkey::default(),
        accounts: vec![
            AccountMeta::new(*payer.key, true),
            AccountMeta::new(*target.key, false),
        ],
        data,
    };
    invoke(
        &instruction,
        &[payer.clone(), target.clone(), system.clone()],
    )
}

/// Resize an authenticated standalone head pair without changing any live
/// entry, owner or link. requested_live is capacity reservation only, not
/// an asserted order count. Existing rent surplus is preserved; released
/// rent goes into the signed market account, never the payer. Any CPI or
/// resize failure must propagate to the runtime for atomic rollback.
#[inline(never)]
pub(super) fn resize_signed_head<'a>(
    program_id: &Pubkey,
    accounts: &[AccountInfo<'a>],
    side: u8,
    requested_live: usize,
    policy: ResizePolicy,
) -> ProgramResult {
    resize_head(program_id, accounts, side, Some(requested_live), policy)
}

/// Placement-only capacity growth. Called after maker collateral lock
/// validation and before insertion; there is no independent public growth
/// instruction. A maker can be the consenting rent payer.
#[inline(never)]
pub(super) fn grow_for_insert(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    side: u8,
) -> ProgramResult {
    resize_head(program_id, accounts, side, None, ResizePolicy::GrowOnly)
}

#[inline(never)]
fn resize_head(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    side: u8,
    requested_live: Option<usize>,
    policy: ResizePolicy,
) -> ProgramResult {
    let (market, page, owners, payer, system) = match accounts {
        [market, page, owners, payer, system] if requested_live.is_some() => {
            if !market.is_signer {
                return Err(ProgramError::MissingRequiredSignature);
            }
            (market, page, owners, payer, system)
        }
        [market, page, owners, balance, maker, payer, system] if requested_live.is_none() => {
            if !maker.is_signer || !balance.is_writable {
                return Err(ProgramError::MissingRequiredSignature);
            }
            for (i, account) in accounts[..5].iter().enumerate() {
                if accounts[i + 1..5]
                    .iter()
                    .any(|other| account.key == other.key)
                {
                    return Err(ProgramError::InvalidAccountData);
                }
            }
            if accounts[..4].iter().any(|a| a.key == payer.key)
                || accounts[..6].iter().any(|a| a.key == system.key)
            {
                return Err(ProgramError::InvalidAccountData);
            }
            load_maker_balance(program_id, market, balance, maker)?;
            (market, page, owners, payer, system)
        }
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if !payer.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if side > 1
        || market.owner != program_id
        || page.owner != program_id
        || owners.owner != program_id
        || !market.is_writable
        || !page.is_writable
        || !owners.is_writable
        || !payer.is_writable
        || payer.owner != &Pubkey::default()
        || !payer.data_is_empty()
        || system.key != &Pubkey::default()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let distinct = [market, page, owners, payer, system];
    for (i, account) in distinct.iter().enumerate() {
        if distinct[i + 1..]
            .iter()
            .any(|other| account.key == other.key)
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    let live = authenticate_head(program_id, market, page, owners, side)?;
    let requested_live = match requested_live {
        Some(requested) => requested,
        None => live.checked_add(1).ok_or(ProgramError::InvalidAccountData)?,
    };
    if requested_live < live {
        return Err(ProgramError::InvalidArgument);
    }
    let plan = BookResizePlan::new(
        page.data_len(),
        owners.data_len(),
        live,
        requested_live,
        policy,
    )
    .map_err(|_| ProgramError::InvalidAccountData)?;
    let rent = Rent::get()?;
    let targets = [(page, plan.order_bytes), (owners, plan.owner_bytes)];
    let mut changes = Vec::with_capacity(2);
    let mut total_top_up = 0u64;
    let mut total_credit = 0u64;
    for (account, size) in targets {
        let change = plan_rent_change(
            account.data_len(),
            size,
            account.lamports(),
            rent.minimum_balance(account.data_len()),
            rent.minimum_balance(size),
        )
        .map_err(|_| ProgramError::InvalidAccountData)?;
        total_top_up = total_top_up
            .checked_add(change.top_up)
            .ok_or(ProgramError::InvalidAccountData)?;
        total_credit = total_credit
            .checked_add(change.market_credit)
            .ok_or(ProgramError::InvalidAccountData)?;
        changes.push(change);
    }
    if payer.lamports() < total_top_up {
        return Err(ProgramError::InsufficientFunds);
    }
    let market_after = market
        .lamports()
        .checked_add(total_credit)
        .ok_or(ProgramError::InvalidAccountData)?;
    for ((account, size), change) in targets.into_iter().zip(changes) {
        top_up(payer, account, system, change.top_up)?;
        let old_len = account.data_len();
        if old_len != size {
            account.resize(size)?;
            if size > old_len {
                account.try_borrow_mut_data()?[old_len..].fill(0);
            }
        }
        // CPI may only credit the exact required top-up; do not silently
        // overwrite unexpected balances before moving released rent.
        if account.lamports().checked_sub(change.market_credit) != Some(change.remaining_lamports) {
            return Err(ProgramError::InvalidAccountData);
        }
        **account.try_borrow_mut_lamports()? = change.remaining_lamports;
        if !rent.is_exempt(account.lamports(), account.data_len()) {
            return Err(ProgramError::AccountNotRentExempt);
        }
    }
    **market.try_borrow_mut_lamports()? = market_after;
    validate_head_data(
        side,
        live,
        &page.try_borrow_data()?,
        &owners.try_borrow_data()?,
    )?;
    Ok(())
}

/// Grow both authenticated page pairs to fit a precomputed compaction.
/// The caller must have authenticated the full linked chain, all maker
/// rows and the fill plan before invoking. Never shrink or release rent.
/// All four top-ups are calculated and checked before any CPI.
#[inline(never)]
pub(super) fn grow_for_compaction<'a>(
    program_id: &Pubkey,
    pairs: [(&AccountInfo<'a>, &AccountInfo<'a>); 2],
    next_counts: [usize; 2],
    payer: &AccountInfo<'a>,
    system: &AccountInfo<'a>,
) -> ProgramResult {
    if !payer.is_signer || !payer.is_writable {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if payer.owner != &Pubkey::default()
        || !payer.data_is_empty()
        || system.key != &Pubkey::default()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let distinct = [
        pairs[0].0, pairs[0].1, pairs[1].0, pairs[1].1, payer, system,
    ];
    for (i, account) in distinct.iter().enumerate() {
        if distinct[i + 1..]
            .iter()
            .any(|other| account.key == other.key)
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    let rent = Rent::get()?;
    let mut growth = Vec::with_capacity(4);
    let mut total = 0u64;
    for ((page, owner), next_live) in pairs.into_iter().zip(next_counts) {
        if [page, owner]
            .iter()
            .any(|account| account.owner != program_id || !account.is_writable)
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let capacity = hybrid_state::compact_book_capacity(page.data_len(), owner.data_len())
            .map_err(|_| ProgramError::InvalidAccountData)?;
        let current_live = {
            let bytes = page.try_borrow_data()?;
            usize::from(u16::from_le_bytes([bytes[0], bytes[1]]))
        };
        let owner_live = {
            let bytes = owner.try_borrow_data()?;
            usize::from(u16::from_le_bytes([bytes[0], bytes[1]]))
        };
        if current_live != owner_live || current_live > capacity {
            return Err(ProgramError::InvalidAccountData);
        }
        let plan = BookResizePlan::new(
            page.data_len(),
            owner.data_len(),
            current_live,
            next_live,
            ResizePolicy::GrowOnly,
        )
        .map_err(|_| ProgramError::InvalidAccountData)?;
        for (account, size) in [(page, plan.order_bytes), (owner, plan.owner_bytes)] {
            let change = plan_rent_change(
                account.data_len(),
                size,
                account.lamports(),
                rent.minimum_balance(account.data_len()),
                rent.minimum_balance(size),
            )
            .map_err(|_| ProgramError::InvalidAccountData)?;
            if change.market_credit != 0 {
                return Err(ProgramError::InvalidAccountData);
            }
            total = total
                .checked_add(change.top_up)
                .ok_or(ProgramError::InvalidAccountData)?;
            growth.push((account, size, change));
        }
    }
    if payer.lamports() < total {
        return Err(ProgramError::InsufficientFunds);
    }
    for (account, size, change) in growth {
        let old_len = account.data_len();
        top_up(payer, account, system, change.top_up)?;
        if size < old_len {
            return Err(ProgramError::InvalidAccountData);
        }
        if size > old_len {
            account.resize(size)?;
            account.try_borrow_mut_data()?[old_len..].fill(0);
        }
        if account.lamports() != change.remaining_lamports
            || !rent.is_exempt(account.lamports(), account.data_len())
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nonstandalone_and_wrong_count_before_resize() {
        let mut book = AskPage::default();
        let mut owners = AskOwnerPage::default();
        book.set_links(PageLinks::new(0, None, None));
        owners.set_links(PageLinks::new(0, None, None));
        let mut p = [0u8; 16];
        let mut o = [0u8; 16];
        book.encode_compact_into(&mut p).unwrap();
        owners.encode_compact_into(&mut o).unwrap();
        assert_eq!(validate_head_data(0, 0, &p, &o), Ok(0));
        assert_eq!(validate_head_data(1, 0, &p, &o), Ok(0));
        assert!(validate_head_data(0, 1, &p, &o).is_err());
        assert!(validate_head_data(2, 0, &p, &o).is_err());
        book.set_links(PageLinks::new(0, None, Some(1)));
        book.encode_compact_into(&mut p).unwrap();
        assert!(validate_head_data(0, 0, &p, &o).is_err());
    }

    #[test]
    fn rejects_mismatched_physical_capacity_before_resize() {
        let mut book = AskPage::default();
        let mut owners = AskOwnerPage::default();
        book.set_links(PageLinks::new(0, None, None));
        owners.set_links(PageLinks::new(0, None, None));
        let mut p = [0u8; 64];
        let mut o = [0u8; 16];
        book.encode_compact_into(&mut p).unwrap();
        owners.encode_compact_into(&mut o).unwrap();
        assert!(validate_head_data(0, 0, &p, &o).is_err());
    }
}
