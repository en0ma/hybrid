use super::*;

const MULTIPAGE_SELL_FIXED: usize = 9;

#[derive(Default)]
pub(super) struct SellScratch {
    pages: Vec<hybrid_state::BidPage>,
    sidecars: Vec<hybrid_state::AskOwnerPage>,
    flat: Vec<hybrid_engine::LimitAsk>,
    owners_flat: Vec<[u8; 32]>,
    entries: Vec<(hybrid_state::BidEntry, [u8; 32])>,
    makers: Vec<hybrid_state::MakerBalance>,
}

/// Opcodes 25 and 26: bounded linked-book exact-in and exact-out sells.
/// ABI: [opcode, page_count, amount:u64 LE, limit:u64 LE].
/// Accounts: market, custody, taker, taker-base, taker-quote,
/// base-vault, quote-vault, vault-authority, token-program,
/// (bid-page, owner-sidecar) * page_count, then maker-balance PDAs.
#[inline(never)]
pub(super) fn process_multipage_sell(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    process_multipage_sell_bounded(
        program_id,
        accounts,
        data,
        None,
        &mut SellScratch::default(),
    )
    .map(|_| ())
}

#[inline(never)]
pub(super) fn process_multipage_sell_bounded(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
    tick: Option<u128>,
    scratch: &mut SellScratch,
) -> Result<usize, ProgramError> {
    if data.len() != 18 || (data[0] != 25 && data[0] != 26) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let count = usize::from(data[1]);
    if !(1..=8).contains(&count) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let maker_start = MULTIPAGE_SELL_FIXED + 2 * count;
    if accounts.len() <= maker_start || accounts.len() > maker_start + MAX_SWAP_MAKER_ACCOUNTS {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let amount = u64::from_le_bytes(
        data[2..10]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let limit = u64::from_le_bytes(
        data[10..18]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if amount == 0 || limit == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market_account = &accounts[0];
    let custody_account = &accounts[1];
    let taker = &accounts[2];
    let taker_base = &accounts[3];
    let taker_quote = &accounts[4];
    let base_vault = &accounts[5];
    let quote_vault = &accounts[6];
    let vault_authority = &accounts[7];
    let token_program = &accounts[8];
    let maker_accounts = &accounts[maker_start..];
    if !taker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if accounts[..maker_start]
        .iter()
        .enumerate()
        .any(|(i, a)| i != 2 && i != 7 && i != 8 && !a.is_writable)
        || maker_accounts.iter().any(|a| !a.is_writable)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if *market_account.owner != *program_id || *token_program.key != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    // Reject aliases across all state and token accounts.
    for (i, a) in accounts.iter().enumerate() {
        if accounts[i + 1..].iter().any(|b| a.key == b.key) {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    let mut market = hybrid_state::MarketHeader::decode_from(&market_account.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let SellScratch {
        pages,
        sidecars,
        flat,
        owners_flat,
        entries,
        makers,
    } = scratch;
    pages.clear();
    sidecars.clear();
    flat.clear();
    owners_flat.clear();
    makers.clear();
    resize_scratch_pages(pages, sidecars, count);
    let order_count = market.bid_count() as usize;
    if order_count > count * hybrid_state::BIDS_PER_PAGE {
        return Err(ProgramError::InvalidAccountData);
    }
    flat.reserve_exact(order_count);
    owners_flat.reserve_exact(order_count);
    makers.reserve_exact(maker_accounts.len());
    for index in 0..count {
        let page_account = &accounts[MULTIPAGE_SELL_FIXED + 2 * index];
        let owner_account = &accounts[MULTIPAGE_SELL_FIXED + 2 * index + 1];
        if page_account.owner != program_id || owner_account.owner != program_id {
            return Err(ProgramError::IncorrectProgramId);
        }
        let index_bytes = (index as u32).to_le_bytes();
        let (expected_page, _) = Pubkey::find_program_address(
            &[b"bid-page", market_account.key.as_ref(), &index_bytes],
            program_id,
        );
        // Head sidecar is authenticated by the market header. Every later
        // sidecar must be a canonical market/index PDA, never an arbitrary
        // program-owned sidecar with compatible link metadata.
        let valid_owner = if index == 0 {
            market.bid_owner_tag() == owner_tag(owner_account.key)
        } else {
            let (expected_owner, _) = Pubkey::find_program_address(
                &[b"bid-owner-page", market_account.key.as_ref(), &index_bytes],
                program_id,
            );
            *owner_account.key == expected_owner
        };
        if *page_account.key != expected_page || !valid_owner {
            return Err(ProgramError::InvalidSeeds);
        }
        let page = &mut pages[index];
        let owner = &mut sidecars[index];
        hybrid_state::BidPage::decode_into(&page_account.try_borrow_data()?, page)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        hybrid_state::AskOwnerPage::decode_into(&owner_account.try_borrow_data()?, owner)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if owner.len() != page.len()
            || owner.links() != page.links()
            || owner.as_slice().contains(&[0; 32])
        {
            return Err(ProgramError::InvalidAccountData);
        }
        flat.extend(
            page.as_slice()
                .iter()
                .copied()
                .map(hybrid_state::BidEntry::as_limit_ask),
        );
        owners_flat.extend(owner.as_slice().iter().copied());
    }
    hybrid_state::validate_bid_chain(pages).map_err(|_| ProgramError::InvalidAccountData)?;
    if flat.len() != market.bid_count() as usize {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut custody = load_custody(program_id, market_account, custody_account)?;
    let (expected_authority, authority_bump) = Pubkey::find_program_address(
        &[b"vault-authority", market_account.key.as_ref()],
        program_id,
    );
    if *vault_authority.key != expected_authority
        || quote_vault.key.to_bytes() != custody.quote_vault
        || base_vault.key.to_bytes() != custody.base_vault
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let (qm, qo) = token_account_fields(taker_quote)?;
    let (bm, bo) = token_account_fields(taker_base)?;
    let (vqm, vqo) = token_account_fields(quote_vault)?;
    let (vbm, vbo) = token_account_fields(base_vault)?;
    if qm != custody.quote_mint
        || bm != custody.base_mint
        || vqm != custody.quote_mint
        || vbm != custody.base_mint
        || qo != taker.key.to_bytes()
        || bo != taker.key.to_bytes()
        || vqo != expected_authority.to_bytes()
        || vbo != expected_authority.to_bytes()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let (plan_tick, eligible) = if let Some(tick) = tick {
        if flat
            .first()
            .is_none_or(|entry| entry.sqrt_price_x64 != tick)
        {
            return Err(ProgramError::InvalidInstructionData);
        }
        let end = flat.partition_point(|entry| entry.sqrt_price_x64 == tick);
        (tick, &flat[..end])
    } else {
        (market.sqrt_price_x64, flat.as_slice())
    };
    let plan = plan_active_sell(
        if data[0] == 25 { 17 } else { 18 },
        plan_tick,
        eligible,
        amount,
        limit,
    )?;
    let fills = &plan.fills[..usize::from(plan.fill_count)];
    for account in maker_accounts {
        makers.push(load_maker_balance_checked(
            program_id,
            market_account,
            account,
        )?);
    }
    for fill in fills {
        let owner = owners_flat[usize::from(fill.bid_index)];
        let maker_index = makers
            .iter()
            .position(|state| state.owner == owner)
            .ok_or(ProgramError::NotEnoughAccountKeys)?;
        let entry = flat[usize::from(fill.bid_index)];
        let original = pages
            .iter()
            .flat_map(|p| p.as_slice())
            .nth(usize::from(fill.bid_index))
            .ok_or(ProgramError::InvalidAccountData)?
            .base_qty;
        let remaining = original
            .checked_sub(fill.base_qty)
            .ok_or(ProgramError::InvalidAccountData)?;
        makers[maker_index]
            .settle_bid_fill(
                original,
                remaining,
                entry.price_x64,
                fill.base_qty,
                fill.quote_qty,
            )
            .map_err(|_| ProgramError::InsufficientFunds)?;
    }
    let removed =
        hybrid_state::multipage_bid::compact_linked_bid_fills(pages, sidecars, fills, entries)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    let next_count = market
        .bid_count()
        .checked_sub(u32::try_from(removed).map_err(|_| ProgramError::InvalidAccountData)?)
        .ok_or(ProgramError::InvalidAccountData)?;
    market.set_bid_count(next_count);
    custody.total_base = custody
        .total_base
        .checked_add(plan.amount_in)
        .ok_or(ProgramError::InvalidAccountData)?;
    custody.total_quote = custody
        .total_quote
        .checked_sub(plan.amount_out)
        .ok_or(ProgramError::InsufficientFunds)?;
    transfer_tokens(
        taker_base,
        base_vault,
        taker,
        token_program,
        plan.amount_in,
        None,
    )?;
    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[b"vault-authority", market_account.key.as_ref(), &bump];
    transfer_tokens(
        quote_vault,
        taker_quote,
        vault_authority,
        token_program,
        plan.amount_out,
        Some(seeds),
    )?;
    market
        .encode_into(&mut market_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    store_bid_page_updates(accounts, count, pages, sidecars)?;
    for (account, state) in maker_accounts.iter().zip(makers.iter()) {
        store_maker_balance(account, state)?;
    }
    store_custody(custody_account, &custody)?;
    Ok(pages.len())
}

// Keep large initialization temporaries in a separate SBF stack frame.
#[inline(never)]
fn resize_scratch_pages(
    pages: &mut Vec<hybrid_state::BidPage>,
    sidecars: &mut Vec<hybrid_state::AskOwnerPage>,
    count: usize,
) {
    pages.resize_with(count, hybrid_state::BidPage::default);
    sidecars.resize_with(count, hybrid_state::AskOwnerPage::default);
}

/// Isolate large page/owner-page encode temporaries from the settlement
/// function's SBF stack frame; write both only after settlement validation.
#[inline(never)]
fn store_bid_page_updates(
    accounts: &[AccountInfo],
    count: usize,
    next_pages: &[hybrid_state::BidPage],
    next_sidecars: &[hybrid_state::BidOwnerPage],
) -> ProgramResult {
    for index in 0..count {
        store_bid_data_page(
            &accounts[MULTIPAGE_SELL_FIXED + 2 * index],
            index,
            next_pages.get(index),
        )?;
        store_bid_owner_page(
            &accounts[MULTIPAGE_SELL_FIXED + 2 * index + 1],
            index,
            next_sidecars.get(index),
        )?;
    }
    Ok(())
}

#[inline(never)]
pub(super) fn store_bid_data_page(
    account: &AccountInfo,
    index: usize,
    next: Option<&hybrid_state::BidPage>,
) -> ProgramResult {
    if let Some(page) = next {
        return page
            .encode_into(&mut account.try_borrow_mut_data()?)
            .map_err(|_| ProgramError::InvalidAccountData);
    }
    let mut page = hybrid_state::BidPage::default();
    page.set_links(hybrid_state::PageLinks::new(index as u32, None, None));
    page.encode_into(&mut account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

#[inline(never)]
pub(super) fn store_bid_owner_page(
    account: &AccountInfo,
    index: usize,
    next: Option<&hybrid_state::BidOwnerPage>,
) -> ProgramResult {
    if let Some(owner) = next {
        return owner
            .encode_into(&mut account.try_borrow_mut_data()?)
            .map_err(|_| ProgramError::InvalidAccountData);
    }
    let mut owner = hybrid_state::BidOwnerPage::default();
    owner.set_links(hybrid_state::PageLinks::new(index as u32, None, None));
    owner
        .encode_into(&mut account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}
