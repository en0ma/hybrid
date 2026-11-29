//! Fee-equivalent direct credit candidate for same-tick ASK execution.
//! Unlike opcode 41, maker balances are authenticated and credited atomically
//! rather than sealing an epoch and later verifying Merkle claims. The
//! ordinary signed withdrawal path still pays the maker's external wallet.
//! Existing pending epochs, reserve balances and fee policy remain intact.
use super::*;
#[cfg(feature = "cu-classic-cpi")]
use super::research_classic_transfer::transfer as settlement_transfer;
#[cfg(not(feature = "cu-classic-cpi"))]
use super::transfer_checked as settlement_transfer;

const FIXED: usize = 13;
const MAX_MAKERS: usize = 16;

/// Opcode 48: [48, base_fill:u64LE, max_quote_in:u64LE].
/// market, custody, lazy reserve, ASK page, owner page, taker, taker quote,
/// taker base, quote vault, base vault, quote mint, base mint, vault authority,
/// token program, then one writable maker balance per resting order.
/// No epoch, payer or system program is necessary.
#[inline(never)]
pub(super) fn execute(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    cu_marker("M86CU direct entry");
    cu_marker("M86CU direct calibration");
    if data.len() != 17
        || data[0] != 48
        || accounts.len() < FIXED + 2
        || accounts.len() > FIXED + 1 + MAX_MAKERS
    {
        return Err(ProgramError::InvalidInstructionData);
    }
    let (fixed, balances) = accounts.split_at(FIXED + 1);
    let [market_account, custody_account, reserve_account, ask_account, owner_account, taker, taker_quote, taker_base, quote_vault, base_vault, quote_mint, base_mint, vault_authority, token_program] =
        fixed
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !taker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if *token_program.key != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    if fixed[..5]
        .iter()
        .any(|a| a.owner != program_id || !a.is_writable)
        || fixed[6..10].iter().any(|a| !a.is_writable)
        || balances.iter().any(|a| !a.is_writable)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    for (index, account) in accounts.iter().enumerate() {
        if accounts[index + 1..].iter().any(|a| a.key == account.key) {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    let base_fill = u64::from_le_bytes(
        data[1..9]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let max_quote = u64::from_le_bytes(
        data[9..17]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if base_fill == 0 || max_quote == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    cu_marker("M86CU direct input");
    let mut market = hybrid_state::MarketHeader::decode_from(&market_account.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.collateralized_active() || market.ask_count == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    let index = 0u32.to_le_bytes();
    let expected = Pubkey::find_program_address(
        &[b"ask-page", market_account.key.as_ref(), &index],
        program_id,
    )
    .0;
    if *ask_account.key != expected || market.reserved2 != owner_account.key.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    cu_marker("M86CU direct market_head");
    #[cfg(not(feature = "cu-inplace-book"))]
    let mut asks = load_active_ask_page(ask_account)?;
    #[cfg(not(feature = "cu-inplace-book"))]
    let mut owners = load_owner_page_box(owner_account)?;
    #[cfg(not(feature = "cu-inplace-book"))]
    {
        owners
            .validate_parallel(&asks)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if asks.links() != hybrid_state::PageLinks::new(0, None, None) {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    #[cfg(not(feature = "cu-inplace-book"))]
    let (rows, roster) = (asks.as_slice(), owners.as_slice());
    #[cfg(feature = "cu-inplace-book")]
    let mut order_data = ask_account.try_borrow_mut_data()?;
    #[cfg(feature = "cu-inplace-book")]
    let mut owner_data = owner_account.try_borrow_mut_data()?;
    #[cfg(feature = "cu-inplace-book")]
    let book = hybrid_state::direct_ask_book::DirectAskBook::new(&mut order_data, &mut owner_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    #[cfg(feature = "cu-inplace-book")]
    let (rows, roster) = (book.rows(), book.roster());
    if rows.len() != market.ask_count as usize
        || rows.len() != balances.len()
        || rows.is_empty()
        || rows.len() > MAX_MAKERS
    {
        return Err(ProgramError::InvalidAccountData);
    }
    cu_marker("M86CU direct book_decode");
    let first = rows[0];
    hybrid_engine::validate_limit_ask(first.as_limit_ask())
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let mut weights = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        if row.price_x64 != first.price_x64
            || row.sqrt_price_x64 != first.sqrt_price_x64
            || roster[..i].contains(&roster[i])
        {
            return Err(ProgramError::InvalidAccountData);
        }
        weights.push(row.base_qty);
    }
    let proceeds = hybrid_engine::quote_for_base_at_price(base_fill, first.price_x64)
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    if proceeds == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let fee = ((u128::from(proceeds) * u128::from(PASSIVE_FEE_BPS)) / 10_000) as u64;
    let quote_in = proceeds
        .checked_add(fee)
        .ok_or(ProgramError::InvalidInstructionData)?;
    if quote_in > max_quote {
        return Err(ProgramError::InsufficientFunds);
    }
    let allocations = hybrid_state::lazy_pro_rata::allocate_ask(&weights, base_fill, proceeds, fee)
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    cu_marker("M86CU direct math");
    let mut updated = Vec::with_capacity(balances.len());
    let mut fills = Vec::with_capacity(balances.len());
    for (i, allocation) in allocations.iter().enumerate() {
        if allocation.base_fill > 0 && allocation.quote_proceeds == 0 {
            return Err(ProgramError::InvalidInstructionData);
        }
        let mut balance = load_maker_balance_for_owner(
            program_id,
            market_account,
            &balances[i],
            roster[i],
        )?;
        if balance.locked_base < weights[i] {
            return Err(ProgramError::InsufficientFunds);
        }
        balance
            .settle_ask(allocation.base_fill, allocation.quote_proceeds)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        updated.push(balance);
        fills.push(allocation.base_fill);
    }
    cu_marker("M86CU direct makers");
    let mut custody = load_custody(program_id, market_account, custody_account)?;
    cu_marker("M86CU direct custody");
    let mut reserve = lazy_reserve::load_lazy_reserve(program_id, market_account, reserve_account)?;
    cu_marker("M86CU direct reserve");
    let bump = [lazy_bid_execute::validate_bid_custody_token_accounts(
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
    )?];
    cu_marker("M86CU direct tokens");
    let base = lazy_bid_execute::token_amount(base_vault)?;
    let quote = lazy_bid_execute::token_amount(quote_vault)?;
    let old_floor = reserve
        .vault_floor(custody.total_base, custody.total_quote)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if base < old_floor.0 || quote < old_floor.1 {
        return Err(ProgramError::InsufficientFunds);
    }
    custody.total_base = custody
        .total_base
        .checked_sub(base_fill)
        .ok_or(ProgramError::InsufficientFunds)?;
    custody.total_quote = custody
        .total_quote
        .checked_add(proceeds)
        .ok_or(ProgramError::InvalidAccountData)?;
    // No pending debit/credit or epoch ID changes: the maker ledger is
    // already credited. Preserve all historical lazy liabilities exactly.
    reserve.quote_fees = reserve
        .quote_fees
        .checked_add(fee)
        .ok_or(ProgramError::InvalidAccountData)?;
    let next_floor = reserve
        .vault_floor(custody.total_base, custody.total_quote)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if base
        .checked_sub(base_fill)
        .ok_or(ProgramError::InsufficientFunds)?
        < next_floor.0
        || quote
            .checked_add(quote_in)
            .ok_or(ProgramError::InvalidAccountData)?
            < next_floor.1
    {
        return Err(ProgramError::InsufficientFunds);
    }
    cu_marker("M86CU direct floors");
    #[cfg(not(feature = "cu-inplace-book"))]
    let removed = hybrid_state::apply_lazy_ask_fills(&mut asks, &mut owners, &fills)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    #[cfg(feature = "cu-inplace-book")]
    let removed = book.apply(&fills).map_err(|_| ProgramError::InvalidAccountData)?;
    #[cfg(feature = "cu-inplace-book")]
    {
        drop(order_data);
        drop(owner_data);
    }
    market.ask_count = market
        .ask_count
        .checked_sub(removed as u32)
        .ok_or(ProgramError::InvalidAccountData)?;

    cu_marker("M86CU direct compaction");

    // Every check above precedes the two token CPIs. A failure in either
    // CPI or any subsequent store rolls back the whole instruction.
    settlement_transfer(
        taker_quote,
        quote_mint,
        quote_vault,
        taker,
        token_program,
        (quote_in, custody.quote_decimals),
        None,
    )?;
    cu_marker("M86CU direct incoming_spl");
    let seeds: &[&[u8]] = &[b"vault-authority", market_account.key.as_ref(), &bump];
    settlement_transfer(
        base_vault,
        base_mint,
        taker_base,
        vault_authority,
        token_program,
        (base_fill, custody.base_decimals),
        Some(seeds),
    )?;
    cu_marker("M86CU direct outgoing_spl");
    market
        .encode_into(&mut market_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    #[cfg(not(feature = "cu-inplace-book"))]
    {
        asks.encode_into(&mut ask_account.try_borrow_mut_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        owners
            .encode_into(&mut owner_account.try_borrow_mut_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    cu_marker("M86CU direct book_store");
    for (account, balance) in balances.iter().zip(&updated) {
        store_maker_balance(account, balance)?;
    }
    cu_marker("M86CU direct maker_store");
    store_custody(custody_account, &custody)?;
    reserve
        .encode(&mut reserve_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    cu_marker("M86CU direct custody_reserve_store");
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn direct_credit_matches_lazy_allocation_and_preserves_old_liabilities() {
        let weights = [100, 100, 100];
        for fill in [3, 30, 150, 300] {
            let proceeds = fill * 2;
            let fee = proceeds / 100;
            let allocations =
                hybrid_state::lazy_pro_rata::allocate_ask(&weights, fill, proceeds, fee).unwrap();
            let mut reserve =
                hybrid_state::lazy_reserve::LazyReserve::new(1, [1; 32], [2; 32]).unwrap();
            reserve.reserve_execution(0, [7, 0, 0, 14, 0, 1]).unwrap();
            let before = reserve;
            let mut base = 0;
            let mut quote = 0;
            for (i, allocation) in allocations.iter().enumerate() {
                let mut maker = hybrid_state::MakerBalance::new(1, [1; 32], [i as u8 + 3; 32]);
                maker.locked_base = weights[i] + 7;
                maker
                    .settle_ask(allocation.base_fill, allocation.quote_proceeds)
                    .unwrap();
                assert_eq!(maker.locked_base, weights[i] + 7 - allocation.base_fill);
                base += allocation.base_fill;
                quote += maker.free_quote;
            }
            reserve.quote_fees += fee;
            assert_eq!((base, quote), (fill, proceeds));
            assert_eq!(reserve.next_epoch_id, before.next_epoch_id);
            assert_eq!(reserve.maker_base_debit, before.maker_base_debit);
            assert_eq!(reserve.maker_quote_credit, before.maker_quote_credit);
            assert_eq!(
                reserve.vault_floor(300 - fill, proceeds),
                Ok((300 - fill, proceeds + 15 + fee))
            );
        }
    }
}
