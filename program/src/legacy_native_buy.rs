use super::legacy_native_ask::store_maker_balance;
use super::legacy_native_custody::{
    load_custody, store_custody, token_account_fields, verify_aggregate_coverage,
};
use super::MAX_SWAP_MAKER_ACCOUNTS;
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::pubkey::Pubkey;

const MULTIPAGE_BUY_FIXED: usize = 9;

#[derive(Default)]
pub(super) struct BuyScratch {
    pages: Vec<hybrid_state::AskPage>,
    sidecars: Vec<hybrid_state::AskOwnerPage>,
    flat: Vec<hybrid_engine::LimitAsk>,
    owners_flat: Vec<[u8; 32]>,
    entries: Vec<(hybrid_state::AskEntry, [u8; 32])>,
    makers: Vec<hybrid_state::MakerBalance>,
}

/// Opcodes 23 and 24: bounded linked-book exact-in and exact-out buys.
/// ABI: [opcode, page_count, amount:u64 LE, limit:u64 LE].
/// Accounts: market, custody, taker, taker-quote, taker-base,
/// quote-vault, base-vault, vault-authority, token-program,
/// (ask-page, owner-sidecar) * page_count, then maker-balance PDAs.
#[inline(never)]
pub(super) fn process_multipage_buy(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    process_multipage_buy_bounded(program_id, accounts, data, None, &mut BuyScratch::default())
        .map(|_| ())
}

#[inline(never)]
pub(super) fn process_multipage_buy_bounded(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
    tick: Option<u128>,
    scratch: &mut BuyScratch,
) -> Result<usize, ProgramError> {
    if data.len() != 18 || (data[0] != 23 && data[0] != 24) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let count = usize::from(data[1]);
    if !(1..=8).contains(&count) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let maker_start = MULTIPAGE_BUY_FIXED + 2 * count;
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
    let taker_quote = &accounts[3];
    let taker_base = &accounts[4];
    let quote_vault = &accounts[5];
    let base_vault = &accounts[6];
    let vault_authority = &accounts[7];
    let token_program = &accounts[8];
    let maker_accounts = &accounts[maker_start..];
    if !taker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if accounts[..maker_start]
        .iter()
        .enumerate()
        .any(|(i, a)| i != 2 && i != 7 && i != 8 && !a.is_writable())
        || maker_accounts.iter().any(|a| !a.is_writable())
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if !market_account.owned_by(program_id) || token_program.address() != &pinocchio_token::ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    // Reject aliases across all state and token accounts.
    for (i, a) in accounts.iter().enumerate() {
        if accounts[i + 1..].iter().any(|b| a.address() == b.address()) {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    let mut market = hybrid_state::MarketHeader::decode_from(&market_account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let BuyScratch {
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
    let order_count = market.ask_count as usize;
    if order_count > count * hybrid_state::ASKS_PER_PAGE {
        return Err(ProgramError::InvalidAccountData);
    }
    flat.reserve_exact(order_count);
    owners_flat.reserve_exact(order_count);
    makers.reserve_exact(maker_accounts.len());
    for index in 0..count {
        let page_account = &accounts[MULTIPAGE_BUY_FIXED + 2 * index];
        let owner_account = &accounts[MULTIPAGE_BUY_FIXED + 2 * index + 1];
        if !page_account.owned_by(program_id) || !owner_account.owned_by(program_id) {
            return Err(ProgramError::IncorrectProgramId);
        }
        let index_bytes = (index as u32).to_le_bytes();
        let (expected_page, _) = Pubkey::find_program_address(
            &[
                b"ask-page",
                market_account.address().as_array(),
                &index_bytes,
            ],
            &Pubkey::new_from_array(*program_id.as_array()),
        );
        // Head sidecar is authenticated by the market header. Every later
        // sidecar must be a canonical market/index PDA, never an arbitrary
        // program-owned sidecar with compatible link metadata.
        let valid_owner = if index == 0 {
            market.reserved2 == *owner_account.address().as_array()
        } else {
            let (expected_owner, _) = Pubkey::find_program_address(
                &[
                    b"ask-owner-page",
                    market_account.address().as_array(),
                    &index_bytes,
                ],
                &Pubkey::new_from_array(*program_id.as_array()),
            );
            owner_account.address().as_array() == &expected_owner.to_bytes()
        };
        if page_account.address().as_array() != &expected_page.to_bytes() || !valid_owner {
            return Err(ProgramError::InvalidSeeds);
        }
        let page = &mut pages[index];
        let owner = &mut sidecars[index];
        hybrid_state::AskPage::decode_into(&page_account.try_borrow()?, page)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        hybrid_state::AskOwnerPage::decode_into(&owner_account.try_borrow()?, owner)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        owner
            .validate_parallel(page)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        flat.extend(
            page.as_slice()
                .iter()
                .copied()
                .map(hybrid_state::AskEntry::as_limit_ask),
        );
        owners_flat.extend(owner.as_slice().iter().copied());
    }
    hybrid_state::validate_ask_chain(pages).map_err(|_| ProgramError::InvalidAccountData)?;
    if flat.len() != market.ask_count as usize {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut custody = load_custody(program_id, market_account, custody_account)?;
    let (expected_authority, authority_bump) = Pubkey::find_program_address(
        &[b"vault-authority", market_account.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if vault_authority.address().as_array() != &expected_authority.to_bytes()
        || *quote_vault.address().as_array() != custody.quote_vault
        || *base_vault.address().as_array() != custody.base_vault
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
        || qo != *taker.address().as_array()
        || bo != *taker.address().as_array()
        || vqo != expected_authority.to_bytes()
        || vbo != expected_authority.to_bytes()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // The cached ask tick is the canonical floor root. Use the upper
    // edge only for eligibility, restrict fills to this tick, and settle
    // at the original exact order price (never the synthetic spot price).
    let (plan_tick, eligible) = if let Some(tick) = tick {
        if flat
            .first()
            .is_none_or(|entry| entry.sqrt_price_x64 != tick)
        {
            return Err(ProgramError::InvalidInstructionData);
        }
        let end = flat.partition_point(|entry| entry.sqrt_price_x64 == tick);
        (
            tick.checked_add(1)
                .ok_or(ProgramError::InvalidInstructionData)?,
            &flat[..end],
        )
    } else {
        (market.sqrt_price_x64, flat.as_slice())
    };
    let plan = plan_active_buy(
        if data[0] == 23 { 15 } else { 16 },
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
        let owner = owners_flat[usize::from(fill.ask_index)];
        let maker_index = makers
            .iter()
            .position(|state| state.owner == owner)
            .ok_or(ProgramError::NotEnoughAccountKeys)?;
        makers[maker_index]
            .settle_ask(fill.base_qty, fill.quote_qty)
            .map_err(|_| ProgramError::InsufficientFunds)?;
    }
    let removed =
        hybrid_state::multipage_ask::compact_linked_ask_fills(pages, sidecars, fills, entries)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    market.ask_count = market
        .ask_count
        .checked_sub(u32::try_from(removed).map_err(|_| ProgramError::InvalidAccountData)?)
        .ok_or(ProgramError::InvalidAccountData)?;
    custody.total_quote = custody
        .total_quote
        .checked_add(plan.amount_in)
        .ok_or(ProgramError::InvalidAccountData)?;
    custody.total_base = custody
        .total_base
        .checked_sub(plan.amount_out)
        .ok_or(ProgramError::InsufficientFunds)?;
    transfer_tokens(
        taker_quote,
        quote_vault,
        taker,
        token_program,
        plan.amount_in,
        None,
    )?;
    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[
        b"vault-authority",
        market_account.address().as_array(),
        &bump,
    ];
    transfer_tokens(
        base_vault,
        taker_base,
        vault_authority,
        token_program,
        plan.amount_out,
        Some(seeds),
    )?;
    market
        .encode_into(&mut market_account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    store_ask_page_updates(accounts, count, pages, sidecars)?;
    for (account, state) in maker_accounts.iter().zip(makers.iter()) {
        store_maker_balance(account, state)?;
    }
    store_custody(custody_account, &custody)?;
    Ok(pages.len())
}

// Keep large initialization temporaries in a separate SBF stack frame.
#[inline(never)]
fn resize_scratch_pages(
    pages: &mut Vec<hybrid_state::AskPage>,
    sidecars: &mut Vec<hybrid_state::AskOwnerPage>,
    count: usize,
) {
    pages.resize_with(count, hybrid_state::AskPage::default);
    sidecars.resize_with(count, hybrid_state::AskOwnerPage::default);
}

/// Isolate large page/owner-page encode temporaries from the settlement
/// function's SBF stack frame; write both only after settlement validation.
#[inline(never)]
fn store_ask_page_updates(
    accounts: &[AccountView],
    count: usize,
    next_pages: &[hybrid_state::AskPage],
    next_sidecars: &[hybrid_state::AskOwnerPage],
) -> ProgramResult {
    for index in 0..count {
        store_ask_data_page(
            &accounts[MULTIPAGE_BUY_FIXED + 2 * index],
            index,
            next_pages.get(index),
        )?;
        store_ask_owner_page(
            &accounts[MULTIPAGE_BUY_FIXED + 2 * index + 1],
            index,
            next_sidecars.get(index),
        )?;
    }
    Ok(())
}

#[inline(never)]
pub(super) fn store_ask_data_page(
    account: &AccountView,
    index: usize,
    next: Option<&hybrid_state::AskPage>,
) -> ProgramResult {
    if let Some(page) = next {
        return page
            .encode_into(&mut account.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData);
    }
    let mut page = hybrid_state::AskPage::default();
    page.set_links(hybrid_state::PageLinks::new(index as u32, None, None));
    page.encode_into(&mut account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

#[inline(never)]
pub(super) fn store_ask_owner_page(
    account: &AccountView,
    index: usize,
    next: Option<&hybrid_state::AskOwnerPage>,
) -> ProgramResult {
    if let Some(owner) = next {
        return owner
            .encode_into(&mut account.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData);
    }
    let mut owner = hybrid_state::AskOwnerPage::default();
    owner.set_links(hybrid_state::PageLinks::new(index as u32, None, None));
    owner
        .encode_into(&mut account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

pub(super) fn load_maker_balance_checked(
    program_id: &Address,
    market: &AccountView,
    balance: &AccountView,
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if !balance.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = balance.try_borrow()?;
    let state = hybrid_state::MakerBalance::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != *market.address().as_array() {
        return Err(ProgramError::InvalidAccountData);
    }
    let owner_key = Pubkey::new_from_array(state.owner);
    let (expected, _) = Pubkey::find_program_address(
        &[
            b"maker-balance",
            market.address().as_array(),
            owner_key.as_ref(),
        ],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if balance.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    Ok(state)
}

fn plan_active_buy(
    opcode: u8,
    sqrt_price_x64: u128,
    asks: &[hybrid_engine::LimitAsk],
    amount: u64,
    limit: u64,
) -> Result<Box<hybrid_engine::ActiveOnlyBuyPlan>, ProgramError> {
    let plan = if opcode == 15 {
        let plan = hybrid_engine::plan_buy_active_exact_in(sqrt_price_x64, asks, amount)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        if plan.amount_in != amount || plan.amount_out < limit {
            return Err(ProgramError::InsufficientFunds);
        }
        plan
    } else {
        let plan = hybrid_engine::plan_buy_active_exact_out(sqrt_price_x64, asks, amount)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        if plan.amount_out != amount || plan.amount_in > limit {
            return Err(ProgramError::InsufficientFunds);
        }
        plan
    };
    if plan.fill_count == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    Ok(Box::new(plan))
}

pub(super) fn transfer_tokens(
    source: &AccountView,
    destination: &AccountView,
    authority: &AccountView,
    token_program: &AccountView,
    amount: u64,
    seeds: Option<&[&[u8]]>,
) -> ProgramResult {
    use pinocchio::cpi::{Seed, Signer};
    if token_program.address() != &pinocchio_token::ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let transfer = pinocchio_token::instructions::Transfer {
        from: source,
        to: destination,
        authority,
        amount,
    };
    if let Some(seeds) = seeds {
        let seeds: Vec<Seed> = seeds.iter().map(|seed| Seed::from(*seed)).collect();
        transfer.invoke_signed(&[Signer::from(seeds.as_slice())])
    } else {
        transfer.invoke()
    }
}

pub(super) fn execute(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    let market = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if !market.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let dispatch = |inner: &[AccountView]| {
        if matches!(data.first(), Some(15 | 16)) {
            if data.len() != 17 || inner.len() < 12 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let mut mapped = Vec::with_capacity(inner.len());
            mapped.extend(
                [0, 1, 4, 5, 6, 7, 8, 9, 10, 2, 3]
                    .iter()
                    .map(|&i| inner[i].clone()),
            );
            mapped.extend(inner[11..].iter().cloned());
            let mut instruction = [0u8; 18];
            instruction[0] = data[0] + 8;
            instruction[1] = 1;
            instruction[2..].copy_from_slice(&data[1..]);
            process_multipage_buy(program_id, &mapped, &instruction)
        } else {
            process_multipage_buy(program_id, inner, data)
        }
    };
    if header.flags & super::MARKET_FLAG_AGGREGATE_GUARD == 0 {
        return dispatch(accounts);
    }
    let split = accounts
        .len()
        .checked_sub(4)
        .ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (inner, tail) = accounts.split_at(split);
    let custody = inner.get(1).ok_or(ProgramError::NotEnoughAccountKeys)?;
    let guard = [&tail[0], &tail[1], &tail[2], &tail[3]];
    verify_aggregate_coverage(program_id, market, custody, guard)?;
    dispatch(inner)?;
    verify_aggregate_coverage(program_id, market, custody, guard)
}
