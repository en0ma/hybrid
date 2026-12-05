use super::legacy_native_ask::store_maker_balance;
use super::legacy_native_ask_seal::{
    shared_claim_root, shared_epoch_commitment, token_amount, validate_bid_custody_token_accounts,
};
use super::legacy_native_custody::{
    create_pda, load_custody, load_lazy_reserve, store_custody, transfer_checked,
    verify_aggregate_coverage,
};
use super::legacy_native_readonly::{load_active_bid_page, load_owner_page_box, owner_tag};
use super::PASSIVE_FEE_BPS;
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::pubkey::Pubkey;
const MAX_LAZY_SEATS: usize = 16;
pub(super) fn load_maker_balance_for_owner(
    program_id: &Address,
    market: &AccountView,
    balance: &AccountView,
    owner: [u8; 32],
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if !balance.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let owner_key = Pubkey::new_from_array(owner);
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
    let data = balance.try_borrow()?;
    let state = hybrid_state::MakerBalance::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != *market.address().as_array() || state.owner != owner {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

/// Update a verified maker PDA using the same collateral rounding rules
/// for both one-page and linked-page BID settlement. Quote debits remain
/// locked until the separately authenticated maker claim.
#[inline(never)]
pub(super) fn update_lazy_bid_maker_balance(
    program_id: &Address,
    market: &AccountView,
    account: &AccountView,
    owner: [u8; 32],
    original: u64,
    price_x64: u128,
    allocation: &hybrid_state::lazy_pro_rata::MakerBidAllocation,
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    let mut balance = load_maker_balance_for_owner(program_id, market, account, owner)?;
    let filled = allocation
        .base_proceeds
        .checked_add(allocation.base_fee)
        .ok_or(ProgramError::InvalidAccountData)?;
    let remaining = original
        .checked_sub(filled)
        .ok_or(ProgramError::InvalidAccountData)?;
    let old_lock = hybrid_engine::quote_for_base_at_price(original, price_x64)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let new_lock = if remaining == 0 {
        0
    } else {
        hybrid_engine::quote_for_base_at_price(remaining, price_x64)
            .map_err(|_| ProgramError::InvalidAccountData)?
    };
    let released = old_lock
        .checked_sub(new_lock)
        .ok_or(ProgramError::InvalidAccountData)?;
    let surplus = released
        .checked_sub(allocation.quote_spent)
        .ok_or(ProgramError::InsufficientFunds)?;
    balance
        .unlock_quote(surplus)
        .map_err(|_| ProgramError::InsufficientFunds)?;
    if balance.locked_quote < allocation.quote_spent {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(balance)
}

/// Derive the same immutable V1 BID epoch commitment and claim root from
/// program-owned resting rows in both execution ABIs.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn build_bid_epoch_header(
    program_id: &Pubkey,
    market: &Pubkey,
    epoch_key: &Pubkey,
    custody: &hybrid_state::CustodyState,
    genesis: [u8; 32],
    epoch_id: u64,
    tick_sqrt_price_x64: u128,
    owners: &[[u8; 32]],
    weights: &[u64],
    allocations: &[hybrid_state::lazy_pro_rata::MakerBidAllocation],
    totals: [u64; 6],
) -> Result<hybrid_state::frozen_epoch::FrozenEpochHeader, ProgramError> {
    let digest = epoch_commitment(
        market,
        program_id,
        &genesis,
        (epoch_id, tick_sqrt_price_x64),
        owners,
        weights,
        totals,
    )?;
    let root = sealed_claim_root(&digest, owners, weights, allocations)?;
    let id_bytes = epoch_id.to_le_bytes();
    let (expected_epoch, bump) =
        Pubkey::find_program_address(&[b"frozen-epoch", market.as_ref(), &id_bytes], program_id);
    if *epoch_key != expected_epoch {
        return Err(ProgramError::InvalidSeeds);
    }
    let header = hybrid_state::frozen_epoch::FrozenEpochHeader {
        bump,
        side: 1,
        market: market.to_bytes(),
        authority: market.to_bytes(),
        program: program_id.to_bytes(),
        genesis,
        epoch_id,
        tick_sqrt_price_x64,
        commitment: digest,
        claim_root: root,
        maker_count: owners.len() as u32,
        totals,
        base_vault: custody.base_vault,
        quote_vault: custody.quote_vault,
    };
    header
        .validate()
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(header)
}

// Use the same canonical floor-sqrt interval accepted by order placement.
fn validate_resting_bid_price(price_x64: u128, sqrt_price_x64: u128) -> ProgramResult {
    hybrid_engine::validate_limit_ask(hybrid_engine::LimitAsk {
        price_x64,
        sqrt_price_x64,
        base_qty: 1,
    })
    .map_err(|_| ProgramError::InvalidAccountData)
}

pub(super) fn epoch_commitment(
    market: &Pubkey,
    program: &Pubkey,
    genesis: &[u8; 32],
    epoch: (u64, u128),
    owners: &[[u8; 32]],
    weights: &[u64],
    totals: [u64; 6],
) -> Result<[u8; 32], ProgramError> {
    shared_epoch_commitment(market, program, genesis, epoch, owners, weights, totals, 1)
}

pub(super) fn sealed_claim_root(
    epoch_commitment: &[u8; 32],
    owners: &[[u8; 32]],
    weights: &[u64],
    allocations: &[hybrid_state::lazy_pro_rata::MakerBidAllocation],
) -> Result<[u8; 32], ProgramError> {
    let claims: Vec<_> = allocations
        .iter()
        .map(|a| [0, a.base_proceeds, a.quote_spent, 0, a.base_fee, 0])
        .collect();
    shared_claim_root(epoch_commitment, owners, weights, &claims)
}

#[inline(never)]
pub(super) fn execute_and_seal_bid(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    execute_and_seal_bid_impl(program_id, accounts, data)
}

#[inline(never)]
fn execute_and_seal_bid_impl(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 17 || data[0] != 42 || accounts.len() < 18 || accounts.len() > 33 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let (fixed_accounts, maker_balance_accounts) = accounts.split_at(17);
    let [market_account, custody_account, reserve_account, epoch_account, bid_account, owner_account, taker, taker_quote, taker_base, quote_vault, base_vault, quote_mint, base_mint, vault_authority, token_program, payer, system_program] =
        fixed_accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let base_fill = u64::from_le_bytes(
        data[1..9]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let min_quote_out = u64::from_le_bytes(
        data[9..17]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if base_fill == 0 || min_quote_out == 0 || !taker.is_signer() || !payer.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market_account.owned_by(program_id)
        || !bid_account.owned_by(program_id)
        || !owner_account.owned_by(program_id)
        || token_program.address() != &pinocchio_token::ID
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    if !market_account.is_writable()
        || !custody_account.is_writable()
        || !reserve_account.is_writable()
        || !epoch_account.is_writable()
        || !bid_account.is_writable()
        || !owner_account.is_writable()
        || !taker_quote.is_writable()
        || !taker_base.is_writable()
        || !quote_vault.is_writable()
        || !base_vault.is_writable()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let mut market = hybrid_state::MarketHeader::decode_from(&market_account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.collateralized_active() || market.bid_count() == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    let page_id = 0u32.to_le_bytes();
    let (expected_page, _) = Pubkey::find_program_address(
        &[b"bid-page", market_account.address().as_array(), &page_id],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if bid_account.address().as_array() != &expected_page.to_bytes()
        || market.bid_owner_tag() != owner_tag(owner_account.address())
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let mut bids = load_active_bid_page(bid_account)?;
    let mut owner_page = load_owner_page_box(owner_account)?;
    if owner_page.len() != bids.len()
        || owner_page.links() != bids.links()
        || owner_page.as_slice().contains(&[0; 32])
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let links = bids.links();
    if links.page_index != 0
        || links.prev_page.is_some()
        || links.next_page.is_some()
        || bids.len() != market.bid_count() as usize
        || bids.is_empty()
        || bids.len() > MAX_LAZY_SEATS
    {
        return Err(ProgramError::InvalidAccountData);
    }
    bids.validate_order()
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let resting_tick = bids.as_slice()[0].sqrt_price_x64;
    let resting_price = bids.as_slice()[0].price_x64;
    if resting_tick == 0 || resting_price == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    let weights: Vec<u64> = bids.as_slice().iter().map(|entry| entry.base_qty).collect();
    let owners: Vec<[u8; 32]> = owner_page.as_slice().to_vec();
    if maker_balance_accounts.len() != weights.len() {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    for (index, entry) in bids.as_slice().iter().enumerate() {
        if entry.sqrt_price_x64 != resting_tick
            || entry.price_x64 != resting_price
            || owners[..index].contains(&owners[index])
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    // Resting orders are admitted using the canonical floor-sqrt interval,
    // not exact equality with the truncated Q64 square. Keep settlement
    // consistent with the limit-ask placement and engine validation rules.
    validate_resting_bid_price(resting_price, resting_tick)?;

    let quote_paid = hybrid_engine::quote_for_base_at_price(base_fill, resting_price)
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    if quote_paid < min_quote_out {
        return Err(ProgramError::InsufficientFunds);
    }
    let base_fee = ((u128::from(base_fill) * u128::from(PASSIVE_FEE_BPS)) / 10_000u128) as u64;
    let allocations = hybrid_state::lazy_pro_rata::allocate_bid_at_price(
        &weights,
        base_fill,
        resting_price,
        base_fee,
    )
    .map_err(|_| ProgramError::InvalidInstructionData)?;

    // Authenticate every maker balance against the program-owned sidecar.
    // Release is old ceil-quote collateral minus remaining ceil collateral.
    // Only unused collateral is unlocked now; debited quote remains locked
    // for the maker's eventual Merkle-authenticated claim.
    let mut updated_maker_balances = Vec::with_capacity(weights.len());
    for (index, (account, owner)) in maker_balance_accounts.iter().zip(&owners).enumerate() {
        if !account.is_writable()
            || fixed_accounts
                .iter()
                .any(|fixed| fixed.address() == account.address())
            || maker_balance_accounts[..index]
                .iter()
                .any(|previous| previous.address() == account.address())
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let balance = update_lazy_bid_maker_balance(
            program_id,
            market_account,
            account,
            *owner,
            weights[index],
            resting_price,
            &allocations[index],
        )?;
        updated_maker_balances.push(balance);
    }

    let mut custody = load_custody(program_id, market_account, custody_account)?;
    let mut reserve = load_lazy_reserve(program_id, market_account, reserve_account)?;
    let authority_bump = validate_bid_custody_token_accounts(
        program_id,
        market_account,
        &custody,
        taker,
        taker_base,
        taker_quote,
        base_vault,
        quote_vault,
        base_mint,
        quote_mint,
        vault_authority,
    )?;

    // Reconcile vault ownership and ALL historical liabilities before
    // creating the next epoch, not merely the new epoch's Merkle root.
    let (floor_base, floor_quote) = reserve
        .vault_floor(custody.total_base, custody.total_quote)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if token_amount(base_vault)? < floor_base
        || token_amount(quote_vault)? < floor_quote
        || custody.total_quote < quote_paid
    {
        return Err(ProgramError::InsufficientFunds);
    }
    let epoch_id = reserve.next_epoch_id;
    let totals = [0, base_fill - base_fee, quote_paid, 0, base_fee, 0];
    let id_bytes = epoch_id.to_le_bytes();
    let header = build_bid_epoch_header(
        &Pubkey::new_from_array(*program_id.as_array()),
        &Pubkey::new_from_array(*market_account.address().as_array()),
        &Pubkey::new_from_array(*epoch_account.address().as_array()),
        &custody,
        reserve.genesis,
        epoch_id,
        resting_tick,
        &owners,
        &weights,
        &allocations,
        totals,
    )?;
    let epoch_bump = header.bump;

    // Precalculate every state transition before the first token CPI.
    let fills: Vec<u64> = allocations
        .iter()
        .map(|claim| claim.base_proceeds + claim.base_fee)
        .collect();
    let removed = hybrid_state::apply_lazy_bid_fills(&mut bids, &mut owner_page, &fills)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    market.set_bid_count(
        market
            .bid_count()
            .checked_sub(removed as u32)
            .ok_or(ProgramError::InvalidAccountData)?,
    );
    custody.total_quote = custody
        .total_quote
        .checked_sub(quote_paid)
        .ok_or(ProgramError::InsufficientFunds)?;
    reserve
        .reserve_execution(epoch_id, totals)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let (next_floor_base, next_floor_quote) = reserve
        .vault_floor(custody.total_base, custody.total_quote)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if token_amount(base_vault)?
        .checked_add(base_fill)
        .ok_or(ProgramError::InvalidAccountData)?
        < next_floor_base
        || token_amount(quote_vault)?
            .checked_sub(quote_paid)
            .ok_or(ProgramError::InsufficientFunds)?
            < next_floor_quote
    {
        return Err(ProgramError::InsufficientFunds);
    }

    // First initialize the canonical epoch PDA, then atomically perform
    // both checked SPL CPIs and commit all bookkeeping. Any failed CPI
    // reverts the account creation and ALL account and token changes.
    let epoch_bytes = hybrid_state::frozen_epoch::compact_epoch_bytes(header.maker_count)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    create_pda(
        program_id,
        payer,
        epoch_account,
        system_program,
        &[
            b"frozen-epoch",
            market_account.address().as_array(),
            &id_bytes,
        ],
        epoch_bump,
        epoch_bytes,
    )?;
    {
        let mut bytes = epoch_account.try_borrow_mut()?;
        header
            .initialize_compact(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    transfer_checked(
        taker_base,
        base_mint,
        base_vault,
        taker,
        token_program,
        (base_fill, custody.base_decimals),
        None,
    )?;
    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[
        b"vault-authority",
        market_account.address().as_array(),
        &bump,
    ];
    transfer_checked(
        quote_vault,
        quote_mint,
        taker_quote,
        vault_authority,
        token_program,
        (quote_paid, custody.quote_decimals),
        Some(seeds),
    )?;
    {
        let mut bytes = market_account.try_borrow_mut()?;
        market
            .encode_into(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    {
        let mut bytes = bid_account.try_borrow_mut()?;
        bids.encode_into(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    {
        let mut bytes = owner_account.try_borrow_mut()?;
        owner_page
            .encode_into(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    // Refunds only reclassify free/locked quote, never move SPL tokens.
    for (account, balance) in maker_balance_accounts.iter().zip(&updated_maker_balances) {
        store_maker_balance(account, balance)?;
    }
    store_custody(custody_account, &custody)?;
    {
        let mut bytes = reserve_account.try_borrow_mut()?;
        reserve
            .encode(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    Ok(())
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
    if header.flags & super::MARKET_FLAG_AGGREGATE_GUARD == 0 {
        return execute_and_seal_bid(program_id, accounts, data);
    }
    let split = accounts
        .len()
        .checked_sub(4)
        .ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (inner, tail) = accounts.split_at(split);
    let custody = inner.get(1).ok_or(ProgramError::NotEnoughAccountKeys)?;
    let guard = [&tail[0], &tail[1], &tail[2], &tail[3]];
    verify_aggregate_coverage(program_id, market, custody, guard)?;
    execute_and_seal_bid(program_id, inner, data)?;
    verify_aggregate_coverage(program_id, market, custody, guard)
}
