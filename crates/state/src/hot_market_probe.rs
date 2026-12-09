//! Research-only V2 integrated market wire format. Signed initialization
//! and append-only seat claims; no legacy migration or seat recycling.
use super::{get_u128, get_u16, get_u64, put_u128, put_u64, AskEntry, StateError};

pub const HEADER: usize = 320;
pub const SEAT: usize = 72;
pub const MAGIC: [u8; 8] = *b"HYBHOTP2";
pub const MAX_SEATS: usize = 4096;
pub const ORDER: usize = 48;
pub const TRADE_MAX_SEATS: usize = 32;
pub const MULTI_ORDER_SLOTS: usize = 2;
pub const MULTI_ORDER_MAX_SEATS: usize = TRADE_MAX_SEATS / MULTI_ORDER_SLOTS;

/// Exact cumulative prefix quotient. Ordinary token-sized inputs fit
/// u64; use the original u128 product/division on overflow, never round
/// differently. Denominator is nonzero and prefix <= denominator.
#[cfg(any(feature = "hot-ask-prefix-fast", test))]
fn prefix_floor(value: u64, prefix: u64, denominator: u64) -> u64 {
    if prefix == 0 {
        return 0;
    }
    if prefix == denominator {
        return value;
    }
    if value == denominator {
        return prefix;
    }
    match value.checked_mul(prefix) {
        Some(n) => n / denominator,
        None => ((u128::from(value) * u128::from(prefix)) / u128::from(denominator)) as u64,
    }
}

/// Drop repeated prefix divisions, not per-maker allocations. Same order,
/// checked weight cap, telescoping amounts and original failure semantics.
#[cfg(any(feature = "hot-ask-prefix-fast", test))]
fn allocate_ask_fast(
    weights: &[u64],
    fill: u64,
    proceeds: u64,
    fee: u64,
) -> Result<Vec<super::lazy_pro_rata::MakerAllocation>, super::lazy_pro_rata::ProRataError> {
    use super::lazy_pro_rata::{MakerAllocation, ProRataError};
    if weights.is_empty() || weights.len() > 32 || fill == 0 || proceeds == 0 {
        return Err(ProRataError::Invalid);
    }
    let total = weights
        .iter()
        .try_fold(
            0u64,
            |sum, w| if *w == 0 { None } else { sum.checked_add(*w) },
        )
        .ok_or(ProRataError::Overflow)?;
    if fill > total {
        return Err(ProRataError::Invalid);
    }
    if weights.len() == 1 {
        return Ok(vec![MakerAllocation {
            base_fill: fill,
            quote_proceeds: proceeds,
            quote_fee: fee,
        }]);
    }
    let (mut weight, mut filled, mut paid, mut charged) = (0u64, 0u64, 0u64, 0u64);
    let mut allocations = Vec::with_capacity(weights.len());
    for w in weights {
        weight = weight.checked_add(*w).ok_or(ProRataError::Overflow)?;
        let next_fill = prefix_floor(fill, weight, total);
        let next_paid = prefix_floor(proceeds, next_fill, fill);
        let next_fee = prefix_floor(fee, next_fill, fill);
        let a = MakerAllocation {
            base_fill: next_fill.checked_sub(filled).ok_or(ProRataError::Invalid)?,
            quote_proceeds: next_paid.checked_sub(paid).ok_or(ProRataError::Invalid)?,
            quote_fee: next_fee.checked_sub(charged).ok_or(ProRataError::Invalid)?,
        };
        if a.base_fill == 0 && (a.quote_proceeds != 0 || a.quote_fee != 0) {
            return Err(ProRataError::Invalid);
        }
        allocations.push(a);
        (filled, paid, charged) = (next_fill, next_paid, next_fee);
    }
    if (filled, paid, charged) != (fill, proceeds, fee) {
        return Err(ProRataError::Invalid);
    }
    Ok(allocations)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WithdrawalPlan {
    pub asset: u8,
    pub seat: usize,
    pub free_after: u64,
    pub total_after: u64,
    pub floor_before: [u64; 2],
    pub floor_after: [u64; 2],
}

/// Execution-derived claim record, not a caller-supplied proof. A future
/// sealer must bind all fields to the canonical program/market/epoch and
/// immutable roster, and authenticate the claim before releasing reserve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotLazyClaim {
    pub index: u16,
    pub generation: u64,
    pub owner: [u8; 32],
    pub sequence: u64,
    pub weight: u64,
    pub totals: [u64; 6],
    pub quote_surplus: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotLazyTick {
    pub price_x64: u128,
    pub sqrt_price_x64: u128,
    pub totals: [u64; 6],
    pub claims: Vec<HotLazyClaim>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotLazyPlan {
    pub bid: bool,
    pub fill: u64,
    pub quote: u64,
    pub floors: [u64; 2],
    pub totals: [u64; 6],
    pub ticks: Vec<HotLazyTick>,
    // Scratch representation of the equivalent immediate settlement.
    // Not lazy state and must never be persisted as a lazy execution.
    pub immediate_reference: Vec<u8>,
}

pub struct HotMarket<'a> {
    data: &'a mut [u8],
    count: usize,
    trading: bool,
    two_sided: bool,
}

/// Initialize only a zero-filled, fixed-capacity account. Processor
/// authenticates signer, rent, mints, empty vaults and canonical authority.
pub fn initialize(
    data: &mut [u8],
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
) -> Result<(), StateError> {
    if data.len() < HEADER
        || !(data.len() - HEADER).is_multiple_of(SEAT)
        || !hot_all_zero(data)
        || keys.contains(&[0; 32])
        || keys
            .iter()
            .enumerate()
            .any(|(i, k)| keys[i + 1..].contains(k))
    {
        return Err(StateError::Corrupt);
    }
    let count = (data.len() - HEADER) / SEAT;
    if count == 0 || count > MAX_SEATS {
        return Err(StateError::Corrupt);
    }
    data[..8].copy_from_slice(&MAGIC);
    data[8] = 2;
    data[9] = bump;
    data[10..12].copy_from_slice(&decimals);
    data[12..14].copy_from_slice(&(count as u16).to_le_bytes());
    for (i, key) in keys[..5].iter().enumerate() {
        data[16 + i * 32..48 + i * 32].copy_from_slice(key);
    }
    data[224..256].copy_from_slice(&keys[5]);
    Ok(())
}

/// Explicit trade layout: one resting ASK per indexed seat, up to 32.
pub fn initialize_trading(
    data: &mut [u8],
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
) -> Result<(), StateError> {
    if data.len() < HEADER
        || !(data.len() - HEADER).is_multiple_of(SEAT + ORDER)
        || data.iter().any(|b| *b != 0)
    {
        return Err(StateError::Corrupt);
    }
    let count = (data.len() - HEADER) / (SEAT + ORDER);
    if count == 0 || count > TRADE_MAX_SEATS {
        return Err(StateError::Corrupt);
    }
    initialize(&mut data[..HEADER + count * SEAT], keys, bump, decimals)?;
    put_u64(data, 288, 1);
    data[296] = 1;
    Ok(())
}

/// Separate opt-in layout with independent ASK and BID slots per seat.
/// Neither the original withdrawal layout nor ASK-only layout changes.
pub fn initialize_two_sided(
    data: &mut [u8],
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
) -> Result<(), StateError> {
    if data.len() < HEADER
        || !(data.len() - HEADER).is_multiple_of(SEAT + 2 * ORDER)
        || data.iter().any(|b| *b != 0)
    {
        return Err(StateError::Corrupt);
    }
    let count = (data.len() - HEADER) / (SEAT + 2 * ORDER);
    if count == 0 || count > TRADE_MAX_SEATS {
        return Err(StateError::Corrupt);
    }
    initialize(&mut data[..HEADER + count * SEAT], keys, bump, decimals)?;
    put_u64(data, 288, 1);
    data[296] = 2;
    Ok(())
}

/// Explicit opt-in to price-prioritized multi-tick execution; same physical
/// layout as version 2, but no implicit upgrade of existing markets.
pub fn initialize_multi_price(
    data: &mut [u8],
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
) -> Result<(), StateError> {
    initialize_two_sided(data, keys, bump, decimals)?;
    data[296] = 3;
    Ok(())
}

/// Layout 4: two independent slots per side per maker, at distinct
/// prices. Bound total rows per side to the existing 32-row envelope.
pub fn initialize_multi_order(
    data: &mut [u8],
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
) -> Result<(), StateError> {
    let stride = SEAT + 2 * MULTI_ORDER_SLOTS * ORDER;
    if data.len() < HEADER || !(data.len() - HEADER).is_multiple_of(stride) {
        return Err(StateError::Corrupt);
    }
    let count = (data.len() - HEADER) / stride;
    if count == 0 || count > MULTI_ORDER_MAX_SEATS {
        return Err(StateError::Corrupt);
    }
    let seat_end = HEADER + count * SEAT;
    // Validate the disjoint order suffix first. The base initializer
    // checks every header/seat byte before its first write.
    if !hot_all_zero(&data[seat_end..]) {
        return Err(StateError::Corrupt);
    }
    initialize(&mut data[..seat_end], keys, bump, decimals)?;
    put_u64(data, 288, 1);
    data[296] = 4;
    Ok(())
}

impl<'a> HotMarket<'a> {
    fn slots(&self) -> usize {
        if self.data[296] == 4 {
            MULTI_ORDER_SLOTS
        } else {
            1
        }
    }
    fn order_offset(&self, bid: bool, row: usize) -> usize {
        if bid {
            self.bid_order(row)
        } else {
            self.order(row)
        }
    }
    // Keep the explicit side, seat identity, quantity and price fields together.
    #[allow(clippy::too_many_arguments)]
    fn place_multi_order(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        qty: u64,
        price: u128,
        sqrt: u128,
    ) -> Result<(), StateError> {
        let seat = self.seat(index, generation, owner)?;
        let seq = get_u64(self.data, 288);
        AskEntry {
            price_x64: price,
            sqrt_price_x64: sqrt,
            base_qty: qty,
            sequence: seq,
        }
        .validate()?;
        let mut target = None;
        let slots = self.slots();
        for j in 0..slots {
            let o = self.order_offset(bid, usize::from(index) * slots + j);
            if get_u64(self.data, o + 32) == 0 {
                if self.data[o..o + ORDER].iter().any(|b| *b != 0) {
                    return Err(StateError::Corrupt);
                }
                if target.is_none() {
                    target = Some(o);
                }
            } else if get_u128(self.data, o) == price {
                // Preserve one maker weight per tick; no split-order rounding.
                return Err(StateError::InvalidAsk);
            }
        }
        let o = target.ok_or(StateError::Full)?;
        for j in 0..self.count * slots {
            let other = self.order_offset(!bid, j);
            if get_u64(self.data, other + 32) != 0 {
                let other_price = get_u128(self.data, other);
                if (bid && other_price <= price) || (!bid && other_price >= price) {
                    return Err(StateError::InvalidAsk);
                }
            }
        }
        let lock = if bid {
            hybrid_engine::quote_for_base_at_price(qty, price)
                .map_err(|_| StateError::InvalidAsk)?
        } else {
            qty
        };
        if lock == 0 {
            return Err(StateError::InvalidAsk);
        }
        let free_offset = seat + if bid { 56 } else { 40 };
        let locked_offset = free_offset + 8;
        let free = get_u64(self.data, free_offset)
            .checked_sub(lock)
            .ok_or(StateError::Unauthorized)?;
        let locked = get_u64(self.data, locked_offset)
            .checked_add(lock)
            .ok_or(StateError::Corrupt)?;
        let next = seq.checked_add(1).ok_or(StateError::Corrupt)?;
        put_u64(self.data, free_offset, free);
        put_u64(self.data, locked_offset, locked);
        put_u128(self.data, o, price);
        put_u128(self.data, o + 16, sqrt);
        put_u64(self.data, o + 32, qty);
        put_u64(self.data, o + 40, seq);
        put_u64(self.data, 288, next);
        Ok(())
    }

    fn cancel_multi_order(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        sequence: u64,
    ) -> Result<(), StateError> {
        let seat = self.seat(index, generation, owner)?;
        if sequence == 0 {
            return Err(StateError::NotFound);
        }
        let slots = self.slots();
        let mut target = None;
        for j in 0..slots {
            let o = self.order_offset(bid, usize::from(index) * slots + j);
            if get_u64(self.data, o + 32) != 0 && get_u64(self.data, o + 40) == sequence {
                if target.is_some() {
                    return Err(StateError::Corrupt);
                }
                target = Some(o);
            }
        }
        let o = target.ok_or(StateError::NotFound)?;
        let qty = get_u64(self.data, o + 32);
        let lock = if bid {
            hybrid_engine::quote_for_base_at_price(qty, get_u128(self.data, o))
                .map_err(|_| StateError::Corrupt)?
        } else {
            qty
        };
        let free_offset = seat + if bid { 56 } else { 40 };
        let locked_offset = free_offset + 8;
        let locked = get_u64(self.data, locked_offset)
            .checked_sub(lock)
            .ok_or(StateError::Corrupt)?;
        let free = get_u64(self.data, free_offset)
            .checked_add(lock)
            .ok_or(StateError::Corrupt)?;
        put_u64(self.data, locked_offset, locked);
        put_u64(self.data, free_offset, free);
        self.data[o..o + ORDER].fill(0);
        Ok(())
    }

    fn bid_order(&self, index: usize) -> usize {
        self.order(self.count * self.slots()) + index * ORDER
    }

    pub fn place_bid(
        &mut self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        qty: u64,
        price: u128,
        sqrt: u128,
    ) -> Result<(), StateError> {
        if self.data[296] == 4 {
            return self.place_multi_order(true, index, generation, owner, qty, price, sqrt);
        }
        if !self.two_sided {
            return Err(StateError::Corrupt);
        }
        let seat = self.seat(index, generation, owner)?;
        let o = self.bid_order(usize::from(index));
        let seq = get_u64(self.data, 288);
        AskEntry {
            price_x64: price,
            sqrt_price_x64: sqrt,
            base_qty: qty,
            sequence: seq,
        }
        .validate()?;
        if self.data[o..o + ORDER].iter().any(|b| *b != 0) {
            return Err(StateError::Full);
        }
        for i in 0..self.count {
            let b = self.bid_order(i);
            let a = self.order(i);
            if (self.data[296] != 3
                && get_u64(self.data, b + 32) != 0
                && (get_u128(self.data, b) != price || get_u128(self.data, b + 16) != sqrt))
                || (get_u64(self.data, a + 32) != 0 && get_u128(self.data, a) <= price)
            {
                return Err(StateError::InvalidAsk);
            }
        }
        let lock = hybrid_engine::quote_for_base_at_price(qty, price)
            .map_err(|_| StateError::InvalidAsk)?;
        if lock == 0 {
            return Err(StateError::InvalidAsk);
        }
        let free = get_u64(self.data, seat + 56)
            .checked_sub(lock)
            .ok_or(StateError::Unauthorized)?;
        let locked = get_u64(self.data, seat + 64)
            .checked_add(lock)
            .ok_or(StateError::Corrupt)?;
        let next = seq.checked_add(1).ok_or(StateError::Corrupt)?;
        put_u64(self.data, seat + 56, free);
        put_u64(self.data, seat + 64, locked);
        put_u128(self.data, o, price);
        put_u128(self.data, o + 16, sqrt);
        put_u64(self.data, o + 32, qty);
        put_u64(self.data, o + 40, seq);
        put_u64(self.data, 288, next);
        Ok(())
    }

    pub fn cancel_bid(
        &mut self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        sequence: u64,
    ) -> Result<(), StateError> {
        if self.data[296] == 4 {
            return self.cancel_multi_order(true, index, generation, owner, sequence);
        }
        if !self.two_sided {
            return Err(StateError::Corrupt);
        }
        let seat = self.seat(index, generation, owner)?;
        let o = self.bid_order(usize::from(index));
        let qty = get_u64(self.data, o + 32);
        if qty == 0 || sequence == 0 || get_u64(self.data, o + 40) != sequence {
            return Err(StateError::NotFound);
        }
        let release = hybrid_engine::quote_for_base_at_price(qty, get_u128(self.data, o))
            .map_err(|_| StateError::Corrupt)?;
        let locked = get_u64(self.data, seat + 64)
            .checked_sub(release)
            .ok_or(StateError::Corrupt)?;
        let free = get_u64(self.data, seat + 56)
            .checked_add(release)
            .ok_or(StateError::Corrupt)?;
        put_u64(self.data, seat + 64, locked);
        put_u64(self.data, seat + 56, free);
        self.data[o..o + ORDER].fill(0);
        Ok(())
    }

    /// Immediate BID credit equivalent to lazy allocation + claim.
    /// Release exact ceil collateral difference, spend allocated quote,
    /// unlock only unused rounding surplus, credit base net of fee.
    pub fn execute_bid(
        &mut self,
        fill: u64,
        min_quote: u64,
        vaults: [u64; 2],
    ) -> Result<(u64, [u64; 2]), StateError> {
        if !self.two_sided || fill == 0 || min_quote == 0 {
            return Err(StateError::Corrupt);
        }
        if self.data[296] >= 3 {
            return self.execute_multi_price(true, fill, min_quote, vaults);
        }
        let mut roster = Vec::new();
        let mut price = 0;
        let mut sqrt = 0;
        for i in 0..self.count {
            let o = self.bid_order(i);
            let qty = get_u64(self.data, o + 32);
            if qty == 0 {
                if self.data[o..o + ORDER].iter().any(|b| *b != 0) {
                    return Err(StateError::Corrupt);
                }
                continue;
            }
            let row = AskEntry {
                price_x64: get_u128(self.data, o),
                sqrt_price_x64: get_u128(self.data, o + 16),
                base_qty: qty,
                sequence: get_u64(self.data, o + 40),
            };
            row.validate()?;
            if roster.is_empty() {
                price = row.price_x64;
                sqrt = row.sqrt_price_x64;
            }
            if row.price_x64 != price
                || row.sqrt_price_x64 != sqrt
                || row.sequence >= get_u64(self.data, 288)
            {
                return Err(StateError::Corrupt);
            }
            let seat = HEADER + i * SEAT;
            let lock = hybrid_engine::quote_for_base_at_price(qty, price)
                .map_err(|_| StateError::Corrupt)?;
            if self.data[seat..seat + 32] == [0; 32]
                || get_u64(self.data, seat + 32) == 0
                || get_u64(self.data, seat + 64) < lock
            {
                return Err(StateError::Corrupt);
            }
            roster.push((row.sequence, i, qty, lock));
        }
        if roster.is_empty() {
            return Err(StateError::NotFound);
        }
        roster.sort_unstable_by_key(|r| r.0);
        if roster.windows(2).any(|r| r[0].0 == r[1].0) {
            return Err(StateError::Corrupt);
        }
        let quote = hybrid_engine::quote_for_base_at_price(fill, price)
            .map_err(|_| StateError::InvalidAsk)?;
        if quote < min_quote {
            return Err(StateError::Unauthorized);
        }
        let fee = fill / 100;
        let weights: Vec<u64> = roster.iter().map(|r| r.2).collect();
        let allocations = super::lazy_pro_rata::allocate_bid_at_price(&weights, fill, price, fee)
            .map_err(|_| StateError::InvalidAsk)?;
        let old_base = get_u64(self.data, 176);
        let old_quote = get_u64(self.data, 184);
        let total_base = old_base
            .checked_add(fill - fee)
            .ok_or(StateError::Corrupt)?;
        let total_quote = old_quote
            .checked_sub(quote)
            .ok_or(StateError::Unauthorized)?;
        let total_fee = get_u64(self.data, 208)
            .checked_add(fee)
            .ok_or(StateError::Corrupt)?;
        let old = [self.floor(0, old_base)?, self.floor(1, old_quote)?];
        let floors = [
            self.floor(0, total_base)?
                .checked_add(fee)
                .ok_or(StateError::Corrupt)?,
            self.floor(1, total_quote)?,
        ];
        if vaults[0] < old[0]
            || vaults[1] < old[1]
            || vaults[0].checked_add(fill).ok_or(StateError::Corrupt)? < floors[0]
            || vaults[1]
                .checked_sub(quote)
                .ok_or(StateError::Unauthorized)?
                < floors[1]
        {
            return Err(StateError::Unauthorized);
        }
        let mut updates = Vec::with_capacity(roster.len());
        for ((_, i, qty, lock), a) in roster.into_iter().zip(allocations) {
            let filled = a
                .base_proceeds
                .checked_add(a.base_fee)
                .ok_or(StateError::Corrupt)?;
            let remaining = qty.checked_sub(filled).ok_or(StateError::Corrupt)?;
            let next_lock = if remaining == 0 {
                0
            } else {
                hybrid_engine::quote_for_base_at_price(remaining, price)
                    .map_err(|_| StateError::Corrupt)?
            };
            let released = lock.checked_sub(next_lock).ok_or(StateError::Corrupt)?;
            let surplus = released
                .checked_sub(a.quote_spent)
                .ok_or(StateError::Corrupt)?;
            let seat = HEADER + i * SEAT;
            let locked = get_u64(self.data, seat + 64)
                .checked_sub(released)
                .ok_or(StateError::Corrupt)?;
            let free_quote = get_u64(self.data, seat + 56)
                .checked_add(surplus)
                .ok_or(StateError::Corrupt)?;
            let free_base = get_u64(self.data, seat + 40)
                .checked_add(a.base_proceeds)
                .ok_or(StateError::Corrupt)?;
            updates.push((
                seat,
                self.bid_order(i),
                remaining,
                locked,
                free_quote,
                free_base,
            ));
        }
        for (seat, o, remaining, locked, free_quote, free_base) in updates {
            put_u64(self.data, seat + 64, locked);
            put_u64(self.data, seat + 56, free_quote);
            put_u64(self.data, seat + 40, free_base);
            if remaining == 0 {
                self.data[o..o + ORDER].fill(0);
            } else {
                put_u64(self.data, o + 32, remaining);
            }
        }
        put_u64(self.data, 176, total_base);
        put_u64(self.data, 184, total_quote);
        put_u64(self.data, 208, total_fee);
        Ok((quote, floors))
    }

    fn seat(&self, index: u16, generation: u64, owner: &[u8; 32]) -> Result<usize, StateError> {
        if generation == 0 || usize::from(index) >= self.count {
            return Err(StateError::Corrupt);
        }
        let seat = HEADER + usize::from(index) * SEAT;
        if *owner == [0; 32]
            || self.data[seat..seat + 32] != *owner
            || get_u64(self.data, seat + 32) != generation
        {
            return Err(StateError::InvalidOwner);
        }
        Ok(seat)
    }
    fn order(&self, index: usize) -> usize {
        HEADER + self.count * SEAT + index * ORDER
    }

    pub fn place_ask(
        &mut self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        qty: u64,
        price: u128,
        sqrt: u128,
    ) -> Result<(), StateError> {
        if self.data[296] == 4 {
            return self.place_multi_order(false, index, generation, owner, qty, price, sqrt);
        }
        if !self.trading {
            return Err(StateError::Corrupt);
        }
        let seat = self.seat(index, generation, owner)?;
        let order = self.order(usize::from(index));
        let sequence = get_u64(self.data, 288);
        AskEntry {
            price_x64: price,
            sqrt_price_x64: sqrt,
            base_qty: qty,
            sequence,
        }
        .validate()?;
        if self.data[order..order + ORDER].iter().any(|b| *b != 0) {
            return Err(StateError::Full);
        }
        for i in 0..self.count {
            let o = self.order(i);
            if self.data[296] != 3
                && get_u64(self.data, o + 32) != 0
                && (get_u128(self.data, o) != price || get_u128(self.data, o + 16) != sqrt)
            {
                return Err(StateError::InvalidAsk);
            }
        }
        if self.two_sided {
            for i in 0..self.count {
                let b = self.bid_order(i);
                if get_u64(self.data, b + 32) != 0 && get_u128(self.data, b) >= price {
                    return Err(StateError::InvalidAsk);
                }
            }
        }
        let free = get_u64(self.data, seat + 40)
            .checked_sub(qty)
            .ok_or(StateError::Unauthorized)?;
        let locked = get_u64(self.data, seat + 48)
            .checked_add(qty)
            .ok_or(StateError::Corrupt)?;
        let next = sequence.checked_add(1).ok_or(StateError::Corrupt)?;
        put_u64(self.data, seat + 40, free);
        put_u64(self.data, seat + 48, locked);
        put_u128(self.data, order, price);
        put_u128(self.data, order + 16, sqrt);
        put_u64(self.data, order + 32, qty);
        put_u64(self.data, order + 40, sequence);
        put_u64(self.data, 288, next);
        Ok(())
    }

    pub fn cancel_ask(
        &mut self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        sequence: u64,
    ) -> Result<(), StateError> {
        if self.data[296] == 4 {
            return self.cancel_multi_order(false, index, generation, owner, sequence);
        }
        if !self.trading {
            return Err(StateError::Corrupt);
        }
        let seat = self.seat(index, generation, owner)?;
        let o = self.order(usize::from(index));
        let qty = get_u64(self.data, o + 32);
        if qty == 0 || sequence == 0 || get_u64(self.data, o + 40) != sequence {
            return Err(StateError::NotFound);
        }
        let locked = get_u64(self.data, seat + 48)
            .checked_sub(qty)
            .ok_or(StateError::Corrupt)?;
        let free = get_u64(self.data, seat + 40)
            .checked_add(qty)
            .ok_or(StateError::Corrupt)?;
        put_u64(self.data, seat + 48, locked);
        put_u64(self.data, seat + 40, free);
        self.data[o..o + ORDER].fill(0);
        Ok(())
    }

    /// Original cumulative pro-rata; derive complete ordered roster from
    /// program-owned rows. Validate all updates before mutation.
    pub fn execute_ask(
        &mut self,
        fill: u64,
        max_quote: u64,
        vaults: [u64; 2],
    ) -> Result<(u64, [u64; 2]), StateError> {
        if !self.trading || fill == 0 || max_quote == 0 {
            return Err(StateError::Corrupt);
        }
        if self.data[296] >= 3 {
            return self.execute_multi_price(false, fill, max_quote, vaults);
        }
        let mut roster = Vec::new();
        let mut price = 0;
        let mut sqrt = 0;
        for i in 0..self.count {
            let o = self.order(i);
            let qty = get_u64(self.data, o + 32);
            if qty == 0 {
                if self.data[o..o + ORDER].iter().any(|b| *b != 0) {
                    return Err(StateError::Corrupt);
                }
                continue;
            }
            let row = AskEntry {
                price_x64: get_u128(self.data, o),
                sqrt_price_x64: get_u128(self.data, o + 16),
                base_qty: qty,
                sequence: get_u64(self.data, o + 40),
            };
            row.validate()?;
            if roster.is_empty() {
                price = row.price_x64;
                sqrt = row.sqrt_price_x64;
            }
            if row.price_x64 != price
                || row.sqrt_price_x64 != sqrt
                || row.sequence >= get_u64(self.data, 288)
            {
                return Err(StateError::Corrupt);
            }
            let seat = HEADER + i * SEAT;
            if self.data[seat..seat + 32] == [0; 32]
                || get_u64(self.data, seat + 32) == 0
                || get_u64(self.data, seat + 48) < qty
            {
                return Err(StateError::Corrupt);
            }
            roster.push((row.sequence, i, qty));
        }
        if roster.is_empty() {
            return Err(StateError::NotFound);
        }
        roster.sort_unstable_by_key(|r| r.0);
        if roster.windows(2).any(|r| r[0].0 == r[1].0) {
            return Err(StateError::Corrupt);
        }
        let proceeds = hybrid_engine::quote_for_base_at_price(fill, price)
            .map_err(|_| StateError::InvalidAsk)?;
        if proceeds == 0 {
            return Err(StateError::InvalidAsk);
        }
        let fee = proceeds / 100;
        let quote = proceeds.checked_add(fee).ok_or(StateError::Corrupt)?;
        if quote > max_quote {
            return Err(StateError::Unauthorized);
        }
        let weights: Vec<u64> = roster.iter().map(|r| r.2).collect();
        #[cfg(not(feature = "hot-ask-prefix-fast"))]
        let allocations = super::lazy_pro_rata::allocate_ask(&weights, fill, proceeds, fee)
            .map_err(|_| StateError::InvalidAsk)?;
        #[cfg(feature = "hot-ask-prefix-fast")]
        let allocations =
            allocate_ask_fast(&weights, fill, proceeds, fee).map_err(|_| StateError::InvalidAsk)?;
        let old_base = get_u64(self.data, 176);
        let old_quote = get_u64(self.data, 184);
        let old_fee = get_u64(self.data, 216);
        let base = old_base.checked_sub(fill).ok_or(StateError::Unauthorized)?;
        let total_quote = old_quote.checked_add(proceeds).ok_or(StateError::Corrupt)?;
        let total_fee = old_fee.checked_add(fee).ok_or(StateError::Corrupt)?;
        let old = [self.floor(0, old_base)?, self.floor(1, old_quote)?];
        let floors = [
            self.floor(0, base)?,
            self.floor(1, total_quote)?
                .checked_add(fee)
                .ok_or(StateError::Corrupt)?,
        ];
        if vaults[0] < old[0]
            || vaults[1] < old[1]
            || vaults[0]
                .checked_sub(fill)
                .ok_or(StateError::Unauthorized)?
                < floors[0]
            || vaults[1].checked_add(quote).ok_or(StateError::Corrupt)? < floors[1]
        {
            return Err(StateError::Unauthorized);
        }
        let mut updates = Vec::with_capacity(roster.len());
        for ((_, index, qty), a) in roster.into_iter().zip(allocations) {
            if a.base_fill > 0 && a.quote_proceeds == 0 {
                return Err(StateError::InvalidAsk);
            }
            let seat = HEADER + index * SEAT;
            let locked = get_u64(self.data, seat + 48)
                .checked_sub(a.base_fill)
                .ok_or(StateError::Corrupt)?;
            let free_quote = get_u64(self.data, seat + 56)
                .checked_add(a.quote_proceeds)
                .ok_or(StateError::Corrupt)?;
            updates.push((
                seat,
                self.order(index),
                qty.checked_sub(a.base_fill).ok_or(StateError::Corrupt)?,
                locked,
                free_quote,
            ));
        }
        for (seat, order, remaining, locked, free_quote) in updates {
            put_u64(self.data, seat + 48, locked);
            put_u64(self.data, seat + 56, free_quote);
            if remaining == 0 {
                self.data[order..order + ORDER].fill(0);
            } else {
                put_u64(self.data, order + 32, remaining);
            }
        }
        put_u64(self.data, 176, base);
        put_u64(self.data, 184, total_quote);
        put_u64(self.data, 216, total_fee);
        Ok((quote, floors))
    }

    /// Layout 3 only. One live order per seat per side. Derive all rows
    /// from owned state, price-prioritize, and preserve cumulative pro-rata
    /// sequence and independent rounding/fees within each tick. Build all
    /// ledger updates before changing any byte; caller makes two atomic CPIs.
    fn execute_multi_price(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
    ) -> Result<(u64, [u64; 2]), StateError> {
        self.execute_multi_price_capture(bid, fill, limit, vaults, None)
    }
    /// Same checked engine, optionally capture the actual ordered allocations
    /// before applying the eager scratch transition. Eager callers allocate
    /// no claim roster. A failed preflight cannot publish captured ticks.
    fn execute_multi_price_capture(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
        mut capture: Option<&mut Vec<HotLazyTick>>,
    ) -> Result<(u64, [u64; 2]), StateError> {
        let slots = self.slots();
        let mut rows = Vec::with_capacity(self.count * slots);
        let mut lock_words = [0u64; TRADE_MAX_SEATS];
        let locks = &mut lock_words[..self.count];
        for i in 0..self.count * slots {
            let o = self.order_offset(bid, i);
            let qty = get_u64(self.data, o + 32);
            if qty == 0 {
                if !hot_all_zero(&self.data[o..o + ORDER]) {
                    return Err(StateError::Corrupt);
                }
                continue;
            }
            let row = AskEntry {
                price_x64: get_u128(self.data, o),
                sqrt_price_x64: get_u128(self.data, o + 16),
                base_qty: qty,
                sequence: get_u64(self.data, o + 40),
            };
            hot_validate_row(row)?;
            let maker = i / slots;
            let seat = HEADER + maker * SEAT;
            let lock = if bid {
                hybrid_engine::quote_for_base_at_price(qty, row.price_x64)
                    .map_err(|_| StateError::Corrupt)?
            } else {
                qty
            };
            locks[maker] = locks[maker].checked_add(lock).ok_or(StateError::Corrupt)?;
            if row.sequence >= get_u64(self.data, 288)
                || self.data[seat..seat + 32] == [0; 32]
                || get_u64(self.data, seat + 32) == 0
                || get_u64(self.data, seat + if bid { 64 } else { 48 }) < locks[maker]
                || rows.iter().any(|(r, j, _): &(AskEntry, usize, u64)| {
                    r.sequence == row.sequence
                        || (*j / slots == maker && r.price_x64 == row.price_x64)
                })
            {
                return Err(StateError::Corrupt);
            }
            rows.push((row, i, lock));
        }
        if slots > 1
            && locks.iter().enumerate().any(|(i, lock)| {
                get_u64(self.data, HEADER + i * SEAT + if bid { 64 } else { 48 }) != *lock
            })
        {
            return Err(StateError::Corrupt);
        }
        if rows.is_empty() {
            return Err(StateError::NotFound);
        }
        rows.sort_unstable_by(|a, b| {
            let price = if bid {
                b.0.price_x64.cmp(&a.0.price_x64)
            } else {
                a.0.price_x64.cmp(&b.0.price_x64)
            };
            price.then_with(|| a.0.sequence.cmp(&b.0.sequence))
        });
        // Every live row is validated, including prices beyond the fill.
        if rows.windows(2).any(|r| {
            r[0].0.price_x64 == r[1].0.price_x64 && r[0].0.sqrt_price_x64 != r[1].0.sqrt_price_x64
        }) {
            return Err(StateError::Corrupt);
        }
        let (mut remaining, mut gross, mut fees) = (fill, 0u64, 0u64);
        let mut updates = Vec::with_capacity(rows.len());
        let mut balances: Vec<[u64; 4]> = (0..self.count)
            .map(|i| core::array::from_fn(|j| get_u64(self.data, HEADER + i * SEAT + 40 + j * 8)))
            .collect();
        let mut start = 0;
        while start < rows.len() && remaining > 0 {
            let price = rows[start].0.price_x64;
            let mut end = start + 1;
            while end < rows.len() && rows[end].0.price_x64 == price {
                end += 1;
            }
            let tick = &rows[start..end];
            let mut weight_words = [0u64; TRADE_MAX_SEATS];
            let weights = &mut weight_words[..tick.len()];
            let mut capacity = 0u64;
            for (w, row) in weights.iter_mut().zip(tick) {
                *w = row.0.base_qty;
                capacity = capacity.checked_add(*w).ok_or(StateError::Corrupt)?;
            }
            let filled = remaining.min(capacity);
            let quote = hybrid_engine::quote_for_base_at_price(filled, price)
                .map_err(|_| StateError::InvalidAsk)?;
            if quote == 0 {
                return Err(StateError::InvalidAsk);
            }
            let fee = if bid { filled / 100 } else { quote / 100 };
            gross = gross.checked_add(quote).ok_or(StateError::Corrupt)?;
            fees = fees.checked_add(fee).ok_or(StateError::Corrupt)?;
            let mut claims = if capture.is_some() {
                Vec::with_capacity(tick.len())
            } else {
                Vec::new()
            };
            let mut record = |row: &AskEntry,
                              index: usize,
                              totals: [u64; 6],
                              quote_surplus: u64|
             -> Result<(), StateError> {
                if capture.is_some() {
                    let i = index / slots;
                    let seat = HEADER + i * SEAT;
                    claims.push(HotLazyClaim {
                        index: i as u16,
                        generation: get_u64(self.data, seat + 32),
                        owner: self.data[seat..seat + 32]
                            .try_into()
                            .map_err(|_| StateError::Corrupt)?,
                        sequence: row.sequence,
                        weight: row.base_qty,
                        totals,
                        quote_surplus,
                    });
                }
                Ok(())
            };
            if bid {
                let allocations =
                    super::lazy_pro_rata::allocate_bid_at_price(weights, filled, price, fee)
                        .map_err(|_| StateError::InvalidAsk)?;
                for ((row, i, lock), a) in tick.iter().zip(allocations) {
                    let base = a
                        .base_proceeds
                        .checked_add(a.base_fee)
                        .ok_or(StateError::Corrupt)?;
                    let left = row.base_qty.checked_sub(base).ok_or(StateError::Corrupt)?;
                    let next_lock = if left == 0 {
                        0
                    } else {
                        hybrid_engine::quote_for_base_at_price(left, price)
                            .map_err(|_| StateError::Corrupt)?
                    };
                    let released = lock.checked_sub(next_lock).ok_or(StateError::Corrupt)?;
                    let surplus = released
                        .checked_sub(a.quote_spent)
                        .ok_or(StateError::Corrupt)?;
                    let b = &mut balances[*i / slots];
                    b[3] = b[3].checked_sub(released).ok_or(StateError::Corrupt)?;
                    b[2] = b[2].checked_add(surplus).ok_or(StateError::Corrupt)?;
                    b[0] = b[0]
                        .checked_add(a.base_proceeds)
                        .ok_or(StateError::Corrupt)?;
                    updates.push((self.bid_order(*i), left));
                    record(
                        row,
                        *i,
                        [0, a.base_proceeds, a.quote_spent, 0, a.base_fee, 0],
                        surplus,
                    )?;
                }
            } else {
                #[cfg(not(feature = "hot-ask-prefix-fast"))]
                let allocations = super::lazy_pro_rata::allocate_ask(weights, filled, quote, fee)
                    .map_err(|_| StateError::InvalidAsk)?;
                #[cfg(feature = "hot-ask-prefix-fast")]
                let allocations = allocate_ask_fast(weights, filled, quote, fee)
                    .map_err(|_| StateError::InvalidAsk)?;
                for ((row, i, _), a) in tick.iter().zip(allocations) {
                    if a.base_fill > 0 && a.quote_proceeds == 0 {
                        return Err(StateError::InvalidAsk);
                    }
                    let b = &mut balances[*i / slots];
                    let left = row
                        .base_qty
                        .checked_sub(a.base_fill)
                        .ok_or(StateError::Corrupt)?;
                    b[1] = b[1].checked_sub(a.base_fill).ok_or(StateError::Corrupt)?;
                    b[2] = b[2]
                        .checked_add(a.quote_proceeds)
                        .ok_or(StateError::Corrupt)?;
                    updates.push((self.order(*i), left));
                    record(
                        row,
                        *i,
                        [a.base_fill, 0, 0, a.quote_proceeds, 0, a.quote_fee],
                        0,
                    )?;
                }
            }
            if let Some(out) = capture.as_deref_mut() {
                let totals = if bid {
                    [0, filled - fee, quote, 0, fee, 0]
                } else {
                    [filled, 0, 0, quote, 0, fee]
                };
                let mut actual = [0u64; 6];
                for c in &claims {
                    for j in 0..6 {
                        actual[j] = actual[j]
                            .checked_add(c.totals[j])
                            .ok_or(StateError::Corrupt)?;
                    }
                }
                if actual != totals {
                    return Err(StateError::Corrupt);
                }
                out.push(HotLazyTick {
                    price_x64: price,
                    sqrt_price_x64: tick[0].0.sqrt_price_x64,
                    totals,
                    claims,
                });
            }
            remaining -= filled;
            start = end;
        }
        if remaining != 0 {
            return Err(StateError::InvalidAsk);
        }
        let old_base = get_u64(self.data, 176);
        let old_quote = get_u64(self.data, 184);
        let old = [self.floor(0, old_base)?, self.floor(1, old_quote)?];
        let (quote, base, total_quote, fee_offset, projected) = if bid {
            if gross < limit {
                return Err(StateError::Unauthorized);
            }
            (
                gross,
                old_base
                    .checked_add(fill.checked_sub(fees).ok_or(StateError::Corrupt)?)
                    .ok_or(StateError::Corrupt)?,
                old_quote
                    .checked_sub(gross)
                    .ok_or(StateError::Unauthorized)?,
                208,
                [
                    vaults[0].checked_add(fill).ok_or(StateError::Corrupt)?,
                    vaults[1]
                        .checked_sub(gross)
                        .ok_or(StateError::Unauthorized)?,
                ],
            )
        } else {
            let quote = gross.checked_add(fees).ok_or(StateError::Corrupt)?;
            if quote > limit {
                return Err(StateError::Unauthorized);
            }
            (
                quote,
                old_base.checked_sub(fill).ok_or(StateError::Unauthorized)?,
                old_quote.checked_add(gross).ok_or(StateError::Corrupt)?,
                216,
                [
                    vaults[0]
                        .checked_sub(fill)
                        .ok_or(StateError::Unauthorized)?,
                    vaults[1].checked_add(quote).ok_or(StateError::Corrupt)?,
                ],
            )
        };
        let total_fee = get_u64(self.data, fee_offset)
            .checked_add(fees)
            .ok_or(StateError::Corrupt)?;
        let mut floors = [self.floor(0, base)?, self.floor(1, total_quote)?];
        let fee_asset = usize::from(!bid);
        floors[fee_asset] = floors[fee_asset]
            .checked_add(fees)
            .ok_or(StateError::Corrupt)?;
        if (0..2).any(|i| vaults[i] < old[i] || projected[i] < floors[i]) {
            return Err(StateError::Unauthorized);
        }
        for (i, b) in balances.into_iter().enumerate() {
            for (j, value) in b.into_iter().enumerate() {
                let o = HEADER + i * SEAT + 40 + j * 8;
                if get_u64(self.data, o) != value {
                    put_u64(self.data, o, value);
                }
            }
        }
        for (o, left) in updates {
            if left == 0 {
                self.data[o..o + ORDER].fill(0);
            } else {
                put_u64(self.data, o + 32, left);
            }
        }
        put_u64(self.data, 176, base);
        put_u64(self.data, 184, total_quote);
        put_u64(self.data, fee_offset, total_fee);
        Ok((quote, floors))
    }

    /// Research-only read-only preflight for layout 4. Reuse the actual
    /// immediate engine on scratch bytes as an independent state oracle.
    /// Produce per-tick ordered immutable claim inputs and prove their
    /// reconciliation with the direct state transition. No storage or CPI
    /// is authorized by this plan. Future lazy execution must update
    /// custody/reserve and epoch data atomically, and track pending spent
    /// locks independently of resting orders before exposing a handler.
    /// Single-pass planner consumes a private eager scratch buffer and
    /// captures the exact same allocation rows used to mutate it. Retain
    /// the independent two-pass oracle for differential native tests.
    fn plan_lazy_owned(
        mut reference: Vec<u8>,
        market: &[u8; 32],
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
    ) -> Result<HotLazyPlan, StateError> {
        if fill == 0 || limit == 0 {
            return Err(StateError::Corrupt);
        }
        let mut ticks = Vec::new();
        let (quote, floors) = {
            let mut m = HotMarket::load(&mut reference, market)?;
            if m.data[296] != 4 {
                return Err(StateError::Corrupt);
            }
            m.execute_multi_price_capture(bid, fill, limit, vaults, Some(&mut ticks))?
        };
        let mut totals = [0u64; 6];
        for tick in &ticks {
            for j in 0..6 {
                totals[j] = totals[j]
                    .checked_add(tick.totals[j])
                    .ok_or(StateError::Corrupt)?;
            }
        }
        if ticks.is_empty() {
            return Err(StateError::Corrupt);
        }
        if bid {
            if totals[1].checked_add(totals[4]) != Some(fill) || totals[2] != quote {
                return Err(StateError::Corrupt);
            }
        } else if totals[0] != fill || totals[3].checked_add(totals[5]) != Some(quote) {
            return Err(StateError::Corrupt);
        }
        Ok(HotLazyPlan {
            bid,
            fill,
            quote,
            floors,
            totals,
            ticks,
            immediate_reference: reference,
        })
    }
    pub fn plan_lazy_execution(
        &self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
    ) -> Result<HotLazyPlan, StateError> {
        if self.data[296] != 4 {
            return Err(StateError::Corrupt);
        }
        let market: [u8; 32] = self.data[16..48]
            .try_into()
            .map_err(|_| StateError::Corrupt)?;
        let mut reference = self.data.to_vec();
        let (quote, floors) = {
            let mut m = HotMarket::load(&mut reference, &market)?;
            if bid {
                m.execute_bid(fill, limit, vaults)?
            } else {
                m.execute_ask(fill, limit, vaults)?
            }
        };
        // Successful direct preflight already verified every row, canonical
        // price, sequence, maker lock sum, full depth and both vault floors.
        let slots = self.slots();
        let mut rows = Vec::with_capacity(self.count * slots);
        for i in 0..self.count * slots {
            let o = self.order_offset(bid, i);
            let weight = get_u64(self.data, o + 32);
            if weight != 0 {
                rows.push((
                    get_u128(self.data, o),
                    get_u128(self.data, o + 16),
                    get_u64(self.data, o + 40),
                    i,
                    weight,
                ));
            }
        }
        rows.sort_unstable_by(|a, b| {
            let p = if bid { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) };
            p.then_with(|| a.2.cmp(&b.2))
        });
        let mut ticks = Vec::new();
        let mut totals = [0u64; 6];
        let mut pending = fill;
        let mut start = 0;
        let mut spent = vec![0u64; self.count];
        let mut credited = vec![0u64; self.count];
        let mut surplus = vec![0u64; self.count];
        while start < rows.len() && pending != 0 {
            let (price, sqrt, _, _, _) = rows[start];
            let mut end = start + 1;
            while end < rows.len() && rows[end].0 == price {
                end += 1;
            }
            let tick = &rows[start..end];
            let weights: Vec<u64> = tick.iter().map(|r| r.4).collect();
            let capacity = weights
                .iter()
                .try_fold(0u64, |sum, w| sum.checked_add(*w))
                .ok_or(StateError::Corrupt)?;
            let filled = pending.min(capacity);
            let gross = hybrid_engine::quote_for_base_at_price(filled, price)
                .map_err(|_| StateError::InvalidAsk)?;
            let fee = if bid { filled / 100 } else { gross / 100 };
            let tick_totals = if bid {
                [0, filled - fee, gross, 0, fee, 0]
            } else {
                [filled, 0, 0, gross, 0, fee]
            };
            let mut claims = Vec::with_capacity(tick.len());
            let mut add_claim = |row: &(u128, u128, u64, usize, u64),
                                 amounts: [u64; 6],
                                 dust: u64,
                                 used: u64|
             -> Result<(), StateError> {
                let i = row.3 / slots;
                let seat = HEADER + i * SEAT;
                let o = self.order_offset(bid, row.3);
                // Compare exact remaining quantity against the execution oracle.
                if get_u64(&reference, o + 32)
                    != row.4.checked_sub(used).ok_or(StateError::Corrupt)?
                {
                    return Err(StateError::Corrupt);
                }
                let debit = amounts[if bid { 2 } else { 0 }];
                let credit = amounts[if bid { 1 } else { 3 }];
                spent[i] = spent[i].checked_add(debit).ok_or(StateError::Corrupt)?;
                credited[i] = credited[i].checked_add(credit).ok_or(StateError::Corrupt)?;
                surplus[i] = surplus[i].checked_add(dust).ok_or(StateError::Corrupt)?;
                claims.push(HotLazyClaim {
                    index: i as u16,
                    generation: get_u64(self.data, seat + 32),
                    owner: self.data[seat..seat + 32]
                        .try_into()
                        .map_err(|_| StateError::Corrupt)?,
                    sequence: row.2,
                    weight: row.4,
                    totals: amounts,
                    quote_surplus: dust,
                });
                Ok(())
            };
            if bid {
                let a = super::lazy_pro_rata::allocate_bid_at_price(&weights, filled, price, fee)
                    .map_err(|_| StateError::InvalidAsk)?;
                for (row, claim) in tick.iter().zip(a) {
                    let used = claim
                        .base_proceeds
                        .checked_add(claim.base_fee)
                        .ok_or(StateError::Corrupt)?;
                    let left = row.4.checked_sub(used).ok_or(StateError::Corrupt)?;
                    let old = hybrid_engine::quote_for_base_at_price(row.4, price)
                        .map_err(|_| StateError::Corrupt)?;
                    let next = if left == 0 {
                        0
                    } else {
                        hybrid_engine::quote_for_base_at_price(left, price)
                            .map_err(|_| StateError::Corrupt)?
                    };
                    let dust = old
                        .checked_sub(next)
                        .and_then(|n| n.checked_sub(claim.quote_spent))
                        .ok_or(StateError::Corrupt)?;
                    add_claim(
                        row,
                        [
                            0,
                            claim.base_proceeds,
                            claim.quote_spent,
                            0,
                            claim.base_fee,
                            0,
                        ],
                        dust,
                        used,
                    )?;
                }
            } else {
                // Reference allocator rather than optimized implementation:
                // this cross-check must not inherit the fast prefix math.
                let a = super::lazy_pro_rata::allocate_ask(&weights, filled, gross, fee)
                    .map_err(|_| StateError::InvalidAsk)?;
                for (row, claim) in tick.iter().zip(a) {
                    add_claim(
                        row,
                        [
                            claim.base_fill,
                            0,
                            0,
                            claim.quote_proceeds,
                            0,
                            claim.quote_fee,
                        ],
                        0,
                        claim.base_fill,
                    )?;
                }
            }
            let mut sums = [0u64; 6];
            for claim in &claims {
                for j in 0..6 {
                    sums[j] = sums[j]
                        .checked_add(claim.totals[j])
                        .ok_or(StateError::Corrupt)?;
                }
            }
            if sums != tick_totals {
                return Err(StateError::Corrupt);
            }
            for j in 0..6 {
                totals[j] = totals[j].checked_add(sums[j]).ok_or(StateError::Corrupt)?;
            }
            ticks.push(HotLazyTick {
                price_x64: price,
                sqrt_price_x64: sqrt,
                totals: sums,
                claims,
            });
            pending -= filled;
            start = end;
        }
        if pending != 0 || ticks.is_empty() {
            return Err(StateError::Corrupt);
        }
        // Reconcile cumulative per-seat amounts even when one maker fills
        // at several ticks. The future claim payout debits spent lock only;
        // BID surplus is unlocked at execution, never paid twice.
        for i in 0..self.count {
            let seat = HEADER + i * SEAT;
            let expected = if bid {
                [
                    get_u64(self.data, seat + 40).checked_add(credited[i]),
                    Some(get_u64(self.data, seat + 48)),
                    get_u64(self.data, seat + 56).checked_add(surplus[i]),
                    get_u64(self.data, seat + 64)
                        .checked_sub(spent[i])
                        .and_then(|v| v.checked_sub(surplus[i])),
                ]
            } else {
                [
                    Some(get_u64(self.data, seat + 40)),
                    get_u64(self.data, seat + 48).checked_sub(spent[i]),
                    get_u64(self.data, seat + 56).checked_add(credited[i]),
                    Some(get_u64(self.data, seat + 64)),
                ]
            };
            if expected
                .iter()
                .enumerate()
                .any(|(j, v)| *v != Some(get_u64(&reference, seat + 40 + j * 8)))
            {
                return Err(StateError::Corrupt);
            }
        }
        if bid {
            if totals[1].checked_add(totals[4]) != Some(fill) || totals[2] != quote {
                return Err(StateError::Corrupt);
            }
        } else if totals[0] != fill || totals[3].checked_add(totals[5]) != Some(quote) {
            return Err(StateError::Corrupt);
        }
        Ok(HotLazyPlan {
            bid,
            fill,
            quote,
            floors,
            totals,
            ticks,
            immediate_reference: reference,
        })
    }

    /// Fixed capacity, no recycle. Reject duplicate owner and occupied or
    /// malformed target seat. Generation is assigned by program, not user.
    pub fn claim_seat(&mut self, index: u16, owner: &[u8; 32]) -> Result<(), StateError> {
        let i = usize::from(index);
        if i >= self.count || *owner == [0; 32] {
            return Err(StateError::Corrupt);
        }
        let offset = HEADER + i * SEAT;
        if self.data[offset..offset + SEAT].iter().any(|b| *b != 0)
            || self.data[HEADER..HEADER + self.count * SEAT]
                .as_chunks::<SEAT>()
                .0
                .iter()
                .any(|seat| seat[..32] == *owner)
        {
            return Err(StateError::InvalidOwner);
        }
        self.data[offset..offset + 32].copy_from_slice(owner);
        put_u64(self.data, offset + 32, 1);
        Ok(())
    }

    /// Deposit into authenticated seat. All additions and both projected
    /// coverage checks precede mutation. Caller verifies actual post-CPI.
    pub fn credit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
        vault_amounts: [u64; 2],
    ) -> Result<[u64; 2], StateError> {
        if asset > 1 || amount == 0 || generation == 0 || usize::from(index) >= self.count {
            return Err(StateError::Corrupt);
        }
        let seat = HEADER + usize::from(index) * SEAT;
        if *owner == [0; 32]
            || self.data[seat..seat + 32] != *owner
            || get_u64(self.data, seat + 32) != generation
        {
            return Err(StateError::InvalidOwner);
        }
        let a = usize::from(asset);
        let totals = [get_u64(self.data, 176), get_u64(self.data, 184)];
        let old = [self.floor(0, totals[0])?, self.floor(1, totals[1])?];
        let free = get_u64(self.data, seat + 40 + a * 16)
            .checked_add(amount)
            .ok_or(StateError::Corrupt)?;
        let total = totals[a].checked_add(amount).ok_or(StateError::Corrupt)?;
        let mut next = old;
        next[a] = self.floor(a, total)?;
        let mut projected = vault_amounts;
        projected[a] = projected[a]
            .checked_add(amount)
            .ok_or(StateError::Corrupt)?;
        if (0..2).any(|i| vault_amounts[i] < old[i] || projected[i] < next[i]) {
            return Err(StateError::Unauthorized);
        }
        put_u64(self.data, seat + 40 + a * 16, free);
        put_u64(self.data, 176 + a * 8, total);
        Ok(next)
    }

    pub fn load(data: &'a mut [u8], market: &[u8; 32]) -> Result<Self, StateError> {
        if data.len() < HEADER
            || data[..8] != MAGIC
            || data[8] != 2
            || data[14..16] != [0; 2]
            || data[16..48] != *market
            || data[297..320] != [0; 23]
            || data[296] > 4
        {
            return Err(StateError::Corrupt);
        }
        let count = usize::from(get_u16(data, 12));
        let trading = data[296] != 0;
        let two_sided = data[296] >= 2;
        let multi_order = data[296] == 4;
        if count == 0
            || count > MAX_SEATS
            || (trading && (count > TRADE_MAX_SEATS || get_u64(data, 288) == 0))
            || (multi_order && count > MULTI_ORDER_MAX_SEATS)
            || (!trading && get_u64(data, 288) != 0)
            || data.len()
                != HEADER
                    + count
                        * (SEAT
                            + if multi_order {
                                2 * MULTI_ORDER_SLOTS * ORDER
                            } else if two_sided {
                                2 * ORDER
                            } else if trading {
                                ORDER
                            } else {
                                0
                            })
            || data[48..80] == data[80..112]
            || data[112..144] == data[144..176]
            || [48, 80, 112, 144, 224]
                .iter()
                .any(|i| data[*i..*i + 32] == [0; 32])
        {
            return Err(StateError::Corrupt);
        }
        Ok(Self {
            data,
            count,
            trading,
            two_sided,
        })
    }

    pub fn mint(&self, asset: usize) -> &[u8] {
        &self.data[48 + asset * 32..80 + asset * 32]
    }
    pub fn vault(&self, asset: usize) -> &[u8] {
        &self.data[112 + asset * 32..144 + asset * 32]
    }
    pub fn authority(&self) -> &[u8] {
        &self.data[224..256]
    }
    pub fn is_trading(&self) -> bool {
        self.trading
    }
    pub fn authority_bump(&self) -> u8 {
        self.data[9]
    }
    pub fn decimals(&self, asset: usize) -> u8 {
        self.data[10 + asset]
    }

    fn floor(&self, asset: usize, total: u64) -> Result<u64, StateError> {
        // custody + outstanding lazy credits + protocol fees + passive
        // liabilities. Historic lazy debits have already left the vault.
        total
            .checked_add(get_u64(self.data, 192 + asset * 8))
            .and_then(|n| n.checked_add(get_u64(self.data, 208 + asset * 8)))
            .and_then(|n| n.checked_add(get_u64(self.data, 256 + asset * 8)))
            .ok_or(StateError::Corrupt)
    }

    pub fn plan(
        &self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
    ) -> Result<WithdrawalPlan, StateError> {
        if asset > 1 || amount == 0 || generation == 0 || usize::from(index) >= self.count {
            return Err(StateError::Corrupt);
        }
        let seat = HEADER + usize::from(index) * SEAT;
        if *owner == [0; 32]
            || self.data[seat..seat + 32] != *owner
            || get_u64(self.data, seat + 32) != generation
        {
            return Err(StateError::InvalidOwner);
        }
        let a = usize::from(asset);
        let free_after = get_u64(self.data, seat + 40 + a * 16)
            .checked_sub(amount)
            .ok_or(StateError::Unauthorized)?;
        let total_after = get_u64(self.data, 176 + a * 8)
            .checked_sub(amount)
            .ok_or(StateError::Corrupt)?;
        let floor_before = [
            self.floor(0, get_u64(self.data, 176))?,
            self.floor(1, get_u64(self.data, 184))?,
        ];
        let mut floor_after = floor_before;
        floor_after[a] = self.floor(a, total_after)?;
        Ok(WithdrawalPlan {
            asset,
            seat,
            free_after,
            total_after,
            floor_before,
            floor_after,
        })
    }

    /// Validate and mutate under one exclusive borrow. Caller must verify
    /// vault coverage and invoke checked token CPI atomically in same tx.
    pub fn debit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
        vault_amounts: [u64; 2],
    ) -> Result<WithdrawalPlan, StateError> {
        let p = self.plan(asset, index, generation, owner, amount)?;
        let a = usize::from(asset);
        let mut after = vault_amounts;
        after[a] = after[a]
            .checked_sub(amount)
            .ok_or(StateError::Unauthorized)?;
        if (0..2).any(|i| vault_amounts[i] < p.floor_before[i] || after[i] < p.floor_after[i]) {
            return Err(StateError::Unauthorized);
        }
        put_u64(self.data, p.seat + 40 + a * 16, p.free_after);
        put_u64(self.data, 176 + a * 8, p.total_after);
        Ok(p)
    }
}

// All persisted reserved bytes still participate in corruption checks.
// Word-at-a-time scanning avoids a byte loop over each empty epoch or
// range. Safe slice reads, no alignment assumptions or unsafe casts.
#[inline]
fn hot_all_zero(bytes: &[u8]) -> bool {
    // Every supported journal/row fits this static block. Slice equality
    // permits the compiler's bulk byte comparison rather than our own
    // repeated word reads. No alignment, unsafe casts, or ignored padding.
    // Keep an exact fallback for arbitrary larger inputs.
    static ZERO: [u8; 4 * (64 + MULTI_ORDER_MAX_SEATS * 80)] =
        [0; 4 * (64 + MULTI_ORDER_MAX_SEATS * 80)];
    if let Some(zero) = ZERO.get(..bytes.len()) {
        bytes == zero
    } else {
        bytes.iter().all(|b| *b == 0)
    }
}

// Exact fast path for integer Q64 square roots. For s=k*2^64,
// floor(s*s/2^64)=k*k*2^64 and floor((s+1)^2/2^64)
// is that value + 2*k. For all other inputs and all failures
// defer to the original validator (including its exact error).
#[inline]
fn hot_validate_row(row: AskEntry) -> Result<(), StateError> {
    let k = (row.sqrt_price_x64 >> 64) as u64;
    if row.sequence != 0
        && row.base_qty != 0
        && k != 0
        && k <= u64::from(u32::MAX)
        && row.sqrt_price_x64 as u64 == 0
    {
        let lower = u128::from(k * k) << 64;
        if row.price_x64 >= lower && row.price_x64 - lower < u128::from(k * 2) {
            return Ok(());
        }
    }
    row.validate()
}

/// Native research layout 5. The prefix is layout 4 with a distinct
/// layout byte; the tail segregates pending spent collateral and retains
/// four immutable epoch rosters. No processor accepts this format yet.
/// Historical spent locks are represented separately from resting locks,
/// so neither cancellation nor ordinary debit can release them.
pub const HOT_LAZY_EPOCHS: usize = 4;
const HOT_LAZY_EPOCH_HEADER: usize = 64;
const HOT_LAZY_ROW: usize = 80;
pub struct HotLazyMarket<'a> {
    data: &'a mut [u8],
    count: usize,
    prefix: usize,
}
pub fn hot_lazy_bytes(count: usize) -> Result<usize, StateError> {
    if count == 0 || count > MULTI_ORDER_MAX_SEATS {
        return Err(StateError::Corrupt);
    }
    Ok(HEADER
        + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER)
        + count * 16
        + HOT_LAZY_EPOCHS * (HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW))
}
pub fn initialize_lazy_market(
    data: &mut [u8],
    count: usize,
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
) -> Result<(), StateError> {
    if data.len() != hot_lazy_bytes(count)? {
        return Err(StateError::Corrupt);
    }
    let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
    // All pending/epoch bytes must be zero before the nested
    // initializer writes. It authenticates the remaining prefix.
    if !hot_all_zero(&data[prefix..]) {
        return Err(StateError::Corrupt);
    }
    initialize_multi_order(&mut data[..prefix], keys, bump, decimals)?;
    data[296] = 5;
    put_u64(data, 304, 1);
    Ok(())
}
impl<'a> HotLazyMarket<'a> {
    pub fn load(data: &'a mut [u8], market: &[u8; 32]) -> Result<Self, StateError> {
        Self::load_layout(data, market, 5)
    }
    // Read-only validation of the same eager header invariants on its
    // canonical extended prefix. Do not allocate a converted copy just to
    // check the header. Layout 6 is accepted only by the private parent
    // loader, which also checks the passive suffix and its liabilities.
    fn load_layout(data: &'a mut [u8], market: &[u8; 32], layout: u8) -> Result<Self, StateError> {
        let state = Self::load_layout_header(data, market, layout)?;
        state.validate_journal()?;
        Ok(state)
    }
    // Private shape/binding check only. Callers must reconcile the
    // journal before any transition or use the full loader above.
    fn load_layout_header(
        data: &'a mut [u8],
        market: &[u8; 32],
        layout: u8,
    ) -> Result<Self, StateError> {
        if data.len() < HEADER
            || data[296] != layout
            || data[..8] != MAGIC
            || data[8] != 2
            || data[14..16] != [0; 2]
            || data[16..48] != *market
            || data[297..304] != [0; 7]
            || data[312..320] != [0; 8]
            || get_u64(data, 304) == 0
            || get_u64(data, 288) == 0
            || data[48..80] == data[80..112]
            || data[112..144] == data[144..176]
            || [48, 80, 112, 144, 224]
                .iter()
                .any(|i| data[*i..*i + 32] == [0; 32])
        {
            return Err(StateError::Corrupt);
        }
        let count = usize::from(get_u16(data, 12));
        if data.len() != hot_lazy_bytes(count)? {
            return Err(StateError::Corrupt);
        }
        let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
        Ok(Self {
            data,
            count,
            prefix,
        })
    }
    pub fn mint(&self, asset: usize) -> &[u8] {
        &self.data[48 + asset * 32..80 + asset * 32]
    }
    pub fn vault(&self, asset: usize) -> &[u8] {
        &self.data[112 + asset * 32..144 + asset * 32]
    }
    pub fn authority(&self) -> &[u8] {
        &self.data[224..256]
    }
    pub fn authority_bump(&self) -> u8 {
        self.data[9]
    }
    pub fn decimals(&self, asset: usize) -> u8 {
        self.data[10 + asset]
    }
    pub fn seat_count(&self) -> usize {
        self.count
    }
    fn scratch(&self) -> Vec<u8> {
        let mut b = self.data[..self.prefix].to_vec();
        b[296] = 4;
        b[304..312].fill(0);
        b
    }
    fn epoch(&self, slot: usize) -> usize {
        self.prefix + self.count * 16 + slot * (HOT_LAZY_EPOCH_HEADER + self.count * HOT_LAZY_ROW)
    }
    fn row(&self, epoch: usize, i: usize) -> usize {
        epoch + HOT_LAZY_EPOCH_HEADER + i * HOT_LAZY_ROW
    }
    fn pending_offset(&self, i: usize, asset: usize) -> usize {
        self.prefix + i * 16 + asset * 8
    }
    fn validate_journal(&self) -> Result<u8, StateError> {
        // Fixed power-of-two capacities are common integrated market
        // sizes. Specialize only the iteration bounds and offsets;
        // every size retains the identical validation algorithm.
        match self.count {
            1 => self.validate_journal_sized::<1>(),
            2 => self.validate_journal_sized::<2>(),
            4 => self.validate_journal_sized::<4>(),
            8 => self.validate_journal_sized::<8>(),
            _ => self.validate_journal_sized::<0>(),
        }
    }
    #[inline(never)]
    fn validate_journal_sized<const N: usize>(&self) -> Result<u8, StateError> {
        let count = if N == 0 { self.count } else { N };
        let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
        if count != self.count || prefix != self.prefix {
            return Err(StateError::Corrupt);
        }
        let next_id = get_u64(self.data, 304);
        let next_sequence = get_u64(self.data, 288);
        let epoch_bytes = HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW;
        let seats = &self.data[HEADER..HEADER + count * SEAT];
        let epochs = &self.data[prefix + count * 16..];
        // Exact one-live-epoch fast path for common measured capacities.
        // All remaining epoch bytes, including headers and padding, must
        // be zero. A populated/dirty tail always uses the full validator.
        if (N == 1 || N == 8) && get_u64(epochs, 0) != 0 && hot_all_zero(&epochs[epoch_bytes..]) {
            let epoch = &epochs[..epoch_bytes];
            let pending = &self.data[prefix..prefix + count * 16];
            // Keep the existing one-seat scan. At eight seats dispatch
            // once on the persisted side, not once per historical row.
            // Invalid sides fail closed; the zero-tail proof is unchanged.
            if N == 8 {
                return match epoch[8] {
                    0 => self.validate_first_epoch::<N, 0>(
                        epoch,
                        seats,
                        pending,
                        next_id,
                        next_sequence,
                    ),
                    1 => self.validate_first_epoch::<N, 1>(
                        epoch,
                        seats,
                        pending,
                        next_id,
                        next_sequence,
                    ),
                    _ => Err(StateError::Corrupt),
                };
            }
            return self.validate_first_epoch::<N, 2>(
                epoch,
                seats,
                pending,
                next_id,
                next_sequence,
            );
        }
        let mut reusable = 0u8;
        let mut credits = [0u64; 2];
        let mut debits = [0u64; 2];
        let mut pending = [[0u64; 2]; MULTI_ORDER_MAX_SEATS];
        let mut ids = [0u64; HOT_LAZY_EPOCHS];
        for slot in 0..HOT_LAZY_EPOCHS {
            let epoch = &epochs[slot * epoch_bytes..(slot + 1) * epoch_bytes];
            let id = get_u64(epoch, 0);
            if id == 0 {
                // The already-read zero ID covers the first eight bytes.
                if !hot_all_zero(&epoch[8..]) {
                    return Err(StateError::Corrupt);
                }
                reusable |= 1u8 << slot;
                continue;
            }
            let side = usize::from(epoch[8]);
            let bits = get_u64(epoch, 48);
            if id >= next_id
                || ids.contains(&id)
                || side > 1
                || epoch[9..16] != [0; 7]
                || get_u64(epoch, 56) != 0
                || bits >> count != 0
            {
                return Err(StateError::Corrupt);
            }
            ids[slot] = id;
            let mut roster = 0u64;
            let mut epoch_debit = 0u64;
            let mut epoch_credit = 0u64;
            let price = get_u128(epoch, 16);
            let sqrt = get_u128(epoch, 32);
            for i in 0..count {
                let row_start = HOT_LAZY_EPOCH_HEADER + i * HOT_LAZY_ROW;
                let row = &epoch[row_start..row_start + HOT_LAZY_ROW];
                let seat = &seats[i * SEAT..(i + 1) * SEAT];
                let spent = get_u64(row, 56);
                // A nonzero spent field proves this row is not empty.
                // For zero spent, still inspect every byte before
                // accepting it as an empty row.
                if spent == 0 && hot_all_zero(row) {
                    continue;
                }
                let first = roster == 0;
                roster |= 1u64 << i;
                let generation = get_u64(row, 32);
                let sequence = get_u64(row, 40);
                let weight = get_u64(row, 48);
                let payout = get_u64(row, 64);
                let fee = get_u64(row, 72);
                // Price/sqrt are shared by every roster row. Validate the
                // pair exactly once, retaining individual nonzero checks.
                if first || sequence == 0 || weight == 0 {
                    hot_validate_row(AskEntry {
                        price_x64: price,
                        sqrt_price_x64: sqrt,
                        base_qty: weight,
                        sequence,
                    })?;
                }
                if row[..32] != seat[..32]
                    || row[..32] == [0; 32]
                    || generation == 0
                    || generation != get_u64(seat, 32)
                    || sequence >= next_sequence
                    || (side == 0 && spent > weight)
                    || (side == 1 && payout.checked_add(fee).ok_or(StateError::Corrupt)? > weight)
                    || spent == 0
                    || payout == 0
                {
                    return Err(StateError::Corrupt);
                }
                if bits & (1u64 << i) == 0 {
                    epoch_debit = epoch_debit.checked_add(spent).ok_or(StateError::Corrupt)?;
                    epoch_credit = epoch_credit
                        .checked_add(payout)
                        .ok_or(StateError::Corrupt)?;
                    pending[i][side] = pending[i][side]
                        .checked_add(spent)
                        .ok_or(StateError::Corrupt)?;
                }
            }
            if roster == 0 || bits & !roster != 0 {
                return Err(StateError::Corrupt);
            }
            if bits == roster {
                reusable |= 1u8 << slot;
            }
            // Nonnegative checked sums are associative. Fold each
            // epoch's exact unclaimed contributions into global totals
            // once, not through dynamic global indices per maker.
            debits[side] = debits[side]
                .checked_add(epoch_debit)
                .ok_or(StateError::Corrupt)?;
            credits[1 - side] = credits[1 - side]
                .checked_add(epoch_credit)
                .ok_or(StateError::Corrupt)?;
        }
        if credits != [get_u64(self.data, 192), get_u64(self.data, 200)]
            || debits != [get_u64(self.data, 272), get_u64(self.data, 280)]
        {
            return Err(StateError::Corrupt);
        }
        let pending_bytes = &self.data[prefix..prefix + count * 16];
        for (expected, row) in pending[..count]
            .iter()
            .zip(pending_bytes.as_chunks::<16>().0.iter())
        {
            if *expected != [get_u64(row, 0), get_u64(row, 8)] {
                return Err(StateError::Corrupt);
            }
        }
        Ok(reusable)
    }
    // Exactly one nonempty epoch, authenticated by the caller's
    // complete zero comparison of slots 1..3. Each seat has at most
    // one pending debit, so check the persisted pair directly instead
    // of accumulating a cross-epoch scratch matrix.
    #[inline(never)]
    fn validate_first_epoch<const N: usize, const SIDE: usize>(
        &self,
        epoch: &[u8],
        seats: &[u8],
        pending: &[u8],
        next_id: u64,
        next_sequence: u64,
    ) -> Result<u8, StateError> {
        // Exact lengths are already established by the caller's
        // authenticated layout. Keep an explicit fail-closed guard so
        // zipped iterators cannot silently truncate any section.
        if epoch.len() != HOT_LAZY_EPOCH_HEADER + N * HOT_LAZY_ROW
            || seats.len() != N * SEAT
            || pending.len() != N * 16
        {
            return Err(StateError::Corrupt);
        }
        let id = get_u64(epoch, 0);
        // SIDE=2 retains the runtime-side implementation for one seat.
        // Fixed-side callers must still agree with the serialized side.
        let stored_side = usize::from(epoch[8]);
        let side = if SIDE == 2 { stored_side } else { SIDE };
        let bits = get_u64(epoch, 48);
        if id == 0
            || id >= next_id
            || side > 1
            || stored_side != side
            || epoch[9..16] != [0; 7]
            || get_u64(epoch, 56) != 0
            || bits >> N != 0
        {
            return Err(StateError::Corrupt);
        }
        let price = get_u128(epoch, 16);
        let sqrt = get_u128(epoch, 32);
        let mut roster = 0u64;
        let mut debit = 0u64;
        let mut credit = 0u64;
        // All nonempty rows share one immutable price/sqrt pair.
        // Validate on the first occupied row, keeping the exact
        // per-row sequence and weight requirements separately.
        let mut price_checked = false;
        // Advance each exact row slice once; avoid multiplying the
        // index into three separate variable-offset slices per seat.
        let rows = epoch[HOT_LAZY_EPOCH_HEADER..]
            .as_chunks::<HOT_LAZY_ROW>()
            .0
            .iter();
        let seats = seats.as_chunks::<SEAT>().0.iter();
        let pending = pending.as_chunks::<16>().0.iter();
        for (i, ((row, seat), pending_row)) in rows.zip(seats).zip(pending).enumerate() {
            let spent = get_u64(row, 56);
            let mut expected_spent = 0u64;
            if spent != 0 || !hot_all_zero(row) {
                let mask = 1u64 << i;
                roster |= mask;
                let generation = get_u64(row, 32);
                let sequence = get_u64(row, 40);
                let weight = get_u64(row, 48);
                let payout = get_u64(row, 64);
                if sequence == 0 || weight == 0 {
                    return Err(StateError::InvalidAsk);
                }
                if !price_checked {
                    hot_validate_row(AskEntry {
                        price_x64: price,
                        sqrt_price_x64: sqrt,
                        base_qty: weight,
                        sequence,
                    })?;
                    price_checked = true;
                }
                if row[..40] != seat[..40]
                    || row[..32] == [0; 32]
                    || generation == 0
                    || sequence >= next_sequence
                    || (side == 0 && spent > weight)
                    || (side == 1
                        && payout
                            .checked_add(get_u64(row, 72))
                            .ok_or(StateError::Corrupt)?
                            > weight)
                    || spent == 0
                    || payout == 0
                {
                    return Err(StateError::Corrupt);
                }
                if bits & mask == 0 {
                    debit = debit.checked_add(spent).ok_or(StateError::Corrupt)?;
                    credit = credit.checked_add(payout).ok_or(StateError::Corrupt)?;
                    expected_spent = spent;
                }
            }
            // The opposite pending asset is zero in a single epoch,
            // including empty and claimed rows. Compare both exact
            // words without constructing a dynamically indexed pair.
            if SIDE == 2 {
                let (base, quote) = if side == 0 {
                    (expected_spent, 0)
                } else {
                    (0, expected_spent)
                };
                if get_u64(pending_row, 0) != base || get_u64(pending_row, 8) != quote {
                    return Err(StateError::Corrupt);
                }
            } else if get_u64(pending_row, side * 8) != expected_spent
                || get_u64(pending_row, (1 - side) * 8) != 0
            {
                return Err(StateError::Corrupt);
            }
        }
        if roster == 0 || bits & !roster != 0 {
            return Err(StateError::Corrupt);
        }
        let (credits, debits) = if side == 0 {
            ([0, credit], [debit, 0])
        } else {
            ([credit, 0], [0, debit])
        };
        if credits != [get_u64(self.data, 192), get_u64(self.data, 200)]
            || debits != [get_u64(self.data, 272), get_u64(self.data, 280)]
        {
            return Err(StateError::Corrupt);
        }
        Ok(if bits == roster { 15 } else { 14 })
    }

    fn write_prefix(&mut self, bytes: &[u8]) {
        let id = get_u64(self.data, 304);
        let layout = self.data[296];
        self.data[..self.prefix].copy_from_slice(bytes);
        self.data[296] = layout;
        put_u64(self.data, 304, id);
    }
    /// Ordinary authenticated mutations use only the resting/free ledger,
    /// never pending spent locks. No public arbitrary mutation callback.
    fn ordinary<T>(
        &mut self,
        f: impl FnOnce(&mut HotMarket<'_>) -> Result<T, StateError>,
    ) -> Result<T, StateError> {
        self.validate_journal()?;
        self.ordinary_reconciled(f)
    }
    // Private: caller has authenticated the journal under an exclusive
    // borrow. The scratch transition and passive-liability guard remain.
    fn ordinary_reconciled<T>(
        &mut self,
        f: impl FnOnce(&mut HotMarket<'_>) -> Result<T, StateError>,
    ) -> Result<T, StateError> {
        let mut scratch = self.scratch();
        let market: [u8; 32] = self.data[16..48]
            .try_into()
            .map_err(|_| StateError::Corrupt)?;
        let result = f(&mut HotMarket::load(&mut scratch, &market)?)?;
        if scratch[256..272] != self.data[256..272] {
            return Err(StateError::Corrupt);
        }
        self.write_prefix(&scratch);
        Ok(result)
    }
    pub fn claim_seat(&mut self, index: u16, owner: &[u8; 32]) -> Result<(), StateError> {
        self.ordinary(|m| m.claim_seat(index, owner))
    }
    pub fn credit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
        vaults: [u64; 2],
    ) -> Result<[u64; 2], StateError> {
        self.ordinary(|m| m.credit(asset, index, generation, owner, amount, vaults))
    }
    pub fn debit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
        vaults: [u64; 2],
    ) -> Result<WithdrawalPlan, StateError> {
        self.ordinary(|m| m.debit(asset, index, generation, owner, amount, vaults))
    }
    // Preserve the existing research API and explicit authenticated seat fields.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        qty: u64,
        price: u128,
        sqrt: u128,
    ) -> Result<(), StateError> {
        self.ordinary(|m| {
            if bid {
                m.place_bid(index, generation, owner, qty, price, sqrt)
            } else {
                m.place_ask(index, generation, owner, qty, price, sqrt)
            }
        })
    }
    pub fn cancel(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        sequence: u64,
    ) -> Result<(), StateError> {
        self.ordinary(|m| {
            if bid {
                m.cancel_bid(index, generation, owner, sequence)
            } else {
                m.cancel_ask(index, generation, owner, sequence)
            }
        })
    }
    fn checked_floor(data: &[u8], asset: usize) -> Result<u64, StateError> {
        get_u64(data, 176 + asset * 8)
            .checked_add(get_u64(data, 192 + asset * 8))
            .and_then(|v| v.checked_add(get_u64(data, 208 + asset * 8)))
            .and_then(|v| v.checked_add(get_u64(data, 256 + asset * 8)))
            .ok_or(StateError::Corrupt)
    }
    /// Seal only execution-derived rows; no caller-provided liability/root.
    /// Native atomic candidate; a processor must authenticate accounts and
    /// atomically transfer the taker amounts before this can be dispatched.
    pub fn execute(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
    ) -> Result<(u64, [u64; 2], Vec<u64>), StateError> {
        let reusable = self.validate_journal()?;
        self.execute_reconciled(bid, fill, limit, vaults, reusable)
    }
    // Private: caller has reconciled this exact, exclusively borrowed
    // journal, with no intervening changes since the mask was computed.
    fn execute_reconciled(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
        reusable: u8,
    ) -> Result<(u64, [u64; 2], Vec<u64>), StateError> {
        let mut scratch = vec![0; self.prefix];
        let mut next = vec![0; self.data.len()];
        self.execute_with_buffers(bid, fill, limit, vaults, reusable, &mut scratch, &mut next)
    }

    // Scratch buffers are exclusively owned by the caller, never aliased
    // with the market. Recover the eager planner's allocation on success.
    #[allow(clippy::too_many_arguments)]
    fn execute_with_buffers(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
        reusable: u8,
        scratch: &mut Vec<u8>,
        next: &mut [u8],
    ) -> Result<(u64, [u64; 2], Vec<u64>), StateError> {
        if scratch.len() != self.prefix || next.len() < self.data.len() {
            return Err(StateError::Corrupt);
        }
        let next = &mut next[..self.data.len()];
        scratch.copy_from_slice(&self.data[..self.prefix]);
        scratch[296] = 4;
        scratch[304..312].fill(0);
        let buffer = core::mem::take(scratch);
        let market: [u8; 32] = self.data[16..48]
            .try_into()
            .map_err(|_| StateError::Corrupt)?;
        let plan = HotMarket::plan_lazy_owned(buffer, &market, bid, fill, limit, vaults)?;
        let side = usize::from(bid);
        if (reusable.count_ones() as usize) < plan.ticks.len() {
            return Err(StateError::Full);
        }
        let mut free = (0..HOT_LAZY_EPOCHS).filter(|slot| reusable & (1u8 << slot) != 0);
        let next_id = get_u64(self.data, 304);
        let after_id = next_id
            .checked_add(plan.ticks.len() as u64)
            .ok_or(StateError::Corrupt)?;
        // Stage a complete transition; validation failure never burns a slot.
        next.copy_from_slice(self.data);
        next[..self.prefix].copy_from_slice(&plan.immediate_reference);
        let layout = self.data[296];
        next[296] = layout;
        put_u64(next, 304, after_id);
        let mut ids = Vec::with_capacity(plan.ticks.len());
        let mut aggregate_debit = 0u64;
        let mut aggregate_credit = 0u64;
        for (j, tick) in plan.ticks.iter().enumerate() {
            let e = self.epoch(free.next().ok_or(StateError::Corrupt)?);
            let end = e + HOT_LAZY_EPOCH_HEADER + self.count * HOT_LAZY_ROW;
            next[e..end].fill(0);
            let id = next_id + j as u64;
            ids.push(id);
            put_u64(next, e, id);
            next[e + 8] = side as u8;
            put_u128(next, e + 16, tick.price_x64);
            put_u128(next, e + 32, tick.sqrt_price_x64);
            let mut roster = 0u64;
            let mut tick_debit = 0u64;
            let mut tick_credit = 0u64;
            let mut tick_fee = 0u64;
            // Price and sequence were checked for every live order by the
            // matching engine. Captured rows have the exact preflight
            // owner, generation, weight and ordered allocation.
            for claim in &tick.claims {
                let i = usize::from(claim.index);
                let debit = claim.totals[if bid { 2 } else { 0 }];
                let credit = claim.totals[if bid { 1 } else { 3 }];
                let fee = claim.totals[if bid { 4 } else { 5 }];
                if debit == 0 && credit == 0 && fee == 0 {
                    continue;
                }
                if debit == 0 || credit == 0 {
                    return Err(StateError::InvalidAsk);
                }
                // Fresh slot was either empty or completely claimed
                // in the validated pre-state. A per-tick mask prevents
                // aliasing rows, including repeated maker allocation.
                if i >= self.count
                    || roster & (1u64 << i) != 0
                    || claim.sequence == 0
                    || claim.sequence >= get_u64(self.data, 288)
                    || claim.generation == 0
                    || claim.weight == 0
                    || claim.owner == [0; 32]
                    || (side == 0 && debit > claim.weight)
                    || (side == 1
                        && credit.checked_add(fee).ok_or(StateError::Corrupt)? > claim.weight)
                {
                    return Err(StateError::Corrupt);
                }
                let seat = HEADER + i * SEAT;
                if self.data[seat..seat + 32] != claim.owner
                    || get_u64(self.data, seat + 32) != claim.generation
                {
                    return Err(StateError::Corrupt);
                }
                roster |= 1u64 << i;
                tick_debit = tick_debit.checked_add(debit).ok_or(StateError::Corrupt)?;
                tick_credit = tick_credit.checked_add(credit).ok_or(StateError::Corrupt)?;
                tick_fee = tick_fee.checked_add(fee).ok_or(StateError::Corrupt)?;
                let r = self.row(e, i);
                next[r..r + 32].copy_from_slice(&claim.owner);
                for (k, v) in [
                    claim.generation,
                    claim.sequence,
                    claim.weight,
                    debit,
                    credit,
                    fee,
                ]
                .into_iter()
                .enumerate()
                {
                    put_u64(next, r + 32 + k * 8, v);
                }
                // Immediate oracle credited the maker; move credit out of
                // ordinary custody into unclaimed reserves instead.
                let off = HEADER + i * SEAT + 40 + (1 - side) * 16;
                let n = get_u64(next, off)
                    .checked_sub(credit)
                    .ok_or(StateError::Corrupt)?;
                put_u64(next, off, n);
                let p = self.pending_offset(i, side);
                let n = get_u64(next, p)
                    .checked_add(debit)
                    .ok_or(StateError::Corrupt)?;
                put_u64(next, p, n);
            }
            if roster == 0
                || tick_debit != tick.totals[if bid { 2 } else { 0 }]
                || tick_credit != tick.totals[if bid { 1 } else { 3 }]
                || tick_fee != tick.totals[if bid { 4 } else { 5 }]
            {
                return Err(StateError::Corrupt);
            }
            aggregate_debit = aggregate_debit
                .checked_add(tick_debit)
                .ok_or(StateError::Corrupt)?;
            aggregate_credit = aggregate_credit
                .checked_add(tick_credit)
                .ok_or(StateError::Corrupt)?;
        }
        // Old unclaimed rows are unchanged, and replaced slots contributed
        // zero pending balances. New rows and per-seat pending counters
        // were reconciled above. Update the three global counters once,
        // with the identical checked sum of the new row contributions.
        if aggregate_debit != plan.totals[if bid { 2 } else { 0 }]
            || aggregate_credit != plan.totals[if bid { 1 } else { 3 }]
        {
            return Err(StateError::Corrupt);
        }
        for (o, value, add) in [
            (176 + (1 - side) * 8, aggregate_credit, false),
            (192 + (1 - side) * 8, aggregate_credit, true),
            (272 + side * 8, aggregate_debit, true),
        ] {
            let old = get_u64(next, o);
            let n = if add {
                old.checked_add(value)
            } else {
                old.checked_sub(value)
            }
            .ok_or(StateError::Corrupt)?;
            put_u64(next, o, n);
        }
        if [Self::checked_floor(next, 0)?, Self::checked_floor(next, 1)?] != plan.floors {
            return Err(StateError::Corrupt);
        }
        // All header fields apart from the validated eager state and
        // checked monotonic epoch id remain unchanged. Native test builds
        // additionally exercise the full independent journal oracle.
        #[cfg(test)]
        HotLazyMarket::load_layout(next, &market, layout)?;
        // The eager scratch engine cannot change the independently
        // segregated passive principal/fee totals.
        if next[256..272] != self.data[256..272] {
            return Err(StateError::Corrupt);
        }
        self.data.copy_from_slice(next);
        *scratch = plan.immediate_reference;
        Ok((plan.quote, plan.floors, ids))
    }
    /// Native claim transition, returning payout asset, amount, and both
    /// projected floors. Caller must later authenticate signer and perform
    /// the external SPL CPI atomically. No fee is released by a claim.
    pub fn claim(
        &mut self,
        id: u64,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        vaults: [u64; 2],
    ) -> Result<(u8, u64, [u64; 2]), StateError> {
        self.validate_journal()?;
        self.claim_reconciled(id, index, generation, owner, vaults)
    }
    // Private: caller has proved the journal invariant and exclusively
    // owns its bytes. Every successful transition preserves that invariant.
    fn claim_reconciled(
        &mut self,
        id: u64,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        vaults: [u64; 2],
    ) -> Result<(u8, u64, [u64; 2]), StateError> {
        let i = usize::from(index);
        if id == 0 || i >= self.count || generation == 0 {
            return Err(StateError::Corrupt);
        }
        // The exclusive loader proved the journal shape. Use a single
        // exact epoch-header slice and a single exact row slice rather
        // than repeatedly adding absolute offsets to the full account.
        // Keep the original slot search order (including reused epochs).
        let first = self.epoch(0);
        let e = if get_u64(self.data, first) == id {
            first
        } else {
            (1..HOT_LAZY_EPOCHS)
                .map(|s| self.epoch(s))
                .find(|e| get_u64(self.data, *e) == id)
                .ok_or(StateError::NotFound)?
        };
        let header = &self.data[e..e + HOT_LAZY_EPOCH_HEADER];
        let r = self.row(e, i);
        let row = &self.data[r..r + HOT_LAZY_ROW];
        let bits = get_u64(header, 48);
        let mask = 1u64 << i;
        if bits & mask != 0
            || row[..32] != *owner
            || *owner == [0; 32]
            || get_u64(row, 32) != generation
        {
            return Err(StateError::InvalidOwner);
        }
        let side = usize::from(header[8]);
        let spent = get_u64(row, 56);
        let payout = get_u64(row, 64);
        if spent == 0 || payout == 0 {
            return Err(StateError::Corrupt);
        }
        // The journal proof fixes the side. Dispatch once so the
        // reserve offsets and payout-floor index are compile-time
        // constants in each accounting lane. No caller-selected side.
        match side {
            0 => self.claim_accounting::<0>(e, i, bits | mask, spent, payout, vaults),
            1 => self.claim_accounting::<1>(e, i, bits | mask, spent, payout, vaults),
            _ => Err(StateError::Corrupt),
        }
    }
    // Private, reached only after authenticated row/bitmap validation.
    #[inline]
    fn claim_accounting<const SIDE: usize>(
        &mut self,
        e: usize,
        i: usize,
        claimed: u64,
        spent: u64,
        payout: u64,
        vaults: [u64; 2],
    ) -> Result<(u8, u64, [u64; 2]), StateError> {
        let side = SIDE;
        let asset = 1 - SIDE;
        let before = [
            Self::checked_floor(self.data, 0)?,
            Self::checked_floor(self.data, 1)?,
        ];
        // The unchanged asset is covered by its pre-state floor.
        // For the payout asset, checked floor subtraction below proves
        // payout <= before[asset]; if vault >= before, then both the
        // projected subtraction and projected coverage necessarily hold.
        if vaults[0] < before[0] || vaults[1] < before[1] {
            return Err(StateError::Unauthorized);
        }
        // Full journal reconciliation above establishes that this exact
        // unclaimed row contributes once to these three distinct counters.
        // Compute every fallible operation before mutation. Clearing that
        // contribution and setting its claim bit preserves reconciliation;
        // all other journal bytes, custody, fees and passive liabilities
        // stay unchanged. No full-account copy or second journal scan.
        let credit_off = 192 + asset * 8;
        let debit_off = 272 + side * 8;
        let pending_off = self.pending_offset(i, side);
        let credit_after = get_u64(self.data, credit_off)
            .checked_sub(payout)
            .ok_or(StateError::Corrupt)?;
        let debit_after = get_u64(self.data, debit_off)
            .checked_sub(spent)
            .ok_or(StateError::Corrupt)?;
        let pending_after = get_u64(self.data, pending_off)
            .checked_sub(spent)
            .ok_or(StateError::Corrupt)?;
        let mut floors = before;
        floors[asset] = floors[asset]
            .checked_sub(payout)
            .ok_or(StateError::Corrupt)?;
        // The processor still verifies both actual post-CPI vault amounts.
        #[cfg(test)]
        {
            let mut projected = vaults;
            projected[asset] = projected[asset]
                .checked_sub(payout)
                .ok_or(StateError::Unauthorized)?;
            assert!(projected[0] >= floors[0] && projected[1] >= floors[1]);
        }
        put_u64(self.data, credit_off, credit_after);
        put_u64(self.data, debit_off, debit_after);
        put_u64(self.data, pending_off, pending_after);
        put_u64(self.data, e + 48, claimed);
        Ok((asset as u8, payout, floors))
    }
}

/// Native integrated passive prototype: one range per authenticated seat,
/// with no expanded price levels. Layout 6 is not accepted by the processor.
/// The layout-5 prefix remains the active/lazy source of truth.
const HOT_PASSIVE_ROW: usize = 80;
pub fn hot_passive_bytes(count: usize) -> Result<usize, StateError> {
    Ok(hot_lazy_bytes(count)? + 16 + count * HOT_PASSIVE_ROW)
}
pub fn initialize_passive_market(
    data: &mut [u8],
    count: usize,
    keys: [[u8; 32]; 6],
    bump: u8,
    decimals: [u8; 2],
    sqrt: u128,
) -> Result<(), StateError> {
    if sqrt == 0 || data.len() != hot_passive_bytes(count)? {
        return Err(StateError::Corrupt);
    }
    let prefix = hot_lazy_bytes(count)?;
    // Check the complete passive suffix once, before the nested
    // initializer checks the lazy/active sections and writes anything.
    if !hot_all_zero(&data[prefix..]) {
        return Err(StateError::Corrupt);
    }
    initialize_lazy_market(&mut data[..prefix], count, keys, bump, decimals)?;
    data[296] = 6;
    put_u128(data, prefix, sqrt);
    Ok(())
}
/// Signed route quantities are hints, never authority for prices or payouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotMixedLeg {
    Active { base: u64 },
    Passive { gross: u64 },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotMixedResult {
    pub input: u64,
    pub output: u64,
    pub floors: [u64; 2],
    pub epochs: Vec<u64>,
}
/// Research-only native batch request. The eventual processor must
/// authenticate each owner as a transaction signer and bind every
/// destination before invoking this planner. No amount is caller supplied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotBatchClaim {
    pub epoch: u64,
    pub index: u16,
    pub generation: u64,
    pub owner: [u8; 32],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotBatchPayout {
    pub asset: u8,
    pub amount: u64,
    pub floors: [u64; 2],
}
pub const HOT_BATCH_CLAIM_MAX: usize = 8;

pub struct HotPassiveMarket<'a> {
    data: &'a mut [u8],
    count: usize,
    prefix: usize,
    // Ephemeral proof from the exclusive loader; not serialized and
    // never supplied by a signer. None means the slot mask is stale,
    // not that the journal invariant is invalid.
    reusable: Option<u8>,
}
impl<'a> HotPassiveMarket<'a> {
    pub fn load(data: &'a mut [u8], market: &[u8; 32]) -> Result<Self, StateError> {
        if data.len() < HEADER || data[296] != 6 {
            return Err(StateError::Corrupt);
        }
        let count = usize::from(get_u16(data, 12));
        if data.len() != hot_passive_bytes(count)? {
            return Err(StateError::Corrupt);
        }
        let prefix = hot_lazy_bytes(count)?;
        let reusable = HotLazyMarket::load_layout_header(&mut data[..prefix], market, 6)?
            .validate_journal()?;
        let m = Self {
            data,
            count,
            prefix,
            reusable: Some(reusable),
        };
        m.validate_pool()?;
        Ok(m)
    }
    pub fn mint(&self, asset: usize) -> &[u8] {
        &self.data[48 + asset * 32..80 + asset * 32]
    }
    pub fn vault(&self, asset: usize) -> &[u8] {
        &self.data[112 + asset * 32..144 + asset * 32]
    }
    pub fn authority(&self) -> &[u8] {
        &self.data[224..256]
    }
    pub fn authority_bump(&self) -> u8 {
        self.data[9]
    }
    pub fn decimals(&self, asset: usize) -> u8 {
        self.data[10 + asset]
    }
    fn market(&self) -> [u8; 32] {
        self.data[16..48].try_into().expect("validated market")
    }
    fn row(&self, index: usize) -> usize {
        self.prefix + 16 + index * HOT_PASSIVE_ROW
    }
    pub fn sqrt_price(&self) -> u128 {
        get_u128(self.data, self.prefix)
    }
    pub fn seat_count_for_batch(&self) -> usize {
        self.count
    }
    // Single shared row validator. Callers that only need custody
    // reconciliation never construct heap-owned range collections.
    fn scan_pool(
        &self,
        mut visit: impl FnMut(usize, crate::passive_segments::RangeClaim),
    ) -> Result<crate::passive::PassivePool, StateError> {
        use crate::passive::PassivePool;
        use crate::passive_segments::RangeClaim;
        use hybrid_engine::range_position::RangePosition;
        if self.sqrt_price() == 0 {
            return Err(StateError::Corrupt);
        }
        let mut pool = PassivePool::default();
        for i in 0..self.count {
            let o = self.row(i);
            if hot_all_zero(&self.data[o..o + HOT_PASSIVE_ROW]) {
                continue;
            }
            let seat = HEADER + i * SEAT;
            if self.data[seat..seat + 32] == [0; 32] || get_u64(self.data, seat + 32) == 0 {
                return Err(StateError::Corrupt);
            }
            let range = RangePosition {
                lower_sqrt_price_x64: get_u128(self.data, o),
                upper_sqrt_price_x64: get_u128(self.data, o + 16),
                liquidity: get_u128(self.data, o + 32),
            };
            range.validate().map_err(|_| StateError::Corrupt)?;
            let p = RangeClaim {
                range,
                base: get_u64(self.data, o + 48),
                quote: get_u64(self.data, o + 56),
                base_fees: get_u64(self.data, o + 64),
                quote_fees: get_u64(self.data, o + 72),
            };
            pool.total_liquidity = pool
                .total_liquidity
                .checked_add(range.liquidity)
                .ok_or(StateError::Corrupt)?;
            pool.base_reserve = pool
                .base_reserve
                .checked_add(p.base)
                .ok_or(StateError::Corrupt)?;
            pool.quote_reserve = pool
                .quote_reserve
                .checked_add(p.quote)
                .ok_or(StateError::Corrupt)?;
            pool.accrued_base_fees = pool
                .accrued_base_fees
                .checked_add(p.base_fees)
                .ok_or(StateError::Corrupt)?;
            pool.accrued_quote_fees = pool
                .accrued_quote_fees
                .checked_add(p.quote_fees)
                .ok_or(StateError::Corrupt)?;
            visit(i, p);
        }
        let b = pool
            .base_reserve
            .checked_add(pool.accrued_base_fees)
            .ok_or(StateError::Corrupt)?;
        let q = pool
            .quote_reserve
            .checked_add(pool.accrued_quote_fees)
            .ok_or(StateError::Corrupt)?;
        if [b, q] != [get_u64(self.data, 256), get_u64(self.data, 264)] {
            return Err(StateError::Corrupt);
        }
        Ok(pool)
    }
    fn validate_pool(&self) -> Result<(), StateError> {
        // Exact all-empty suffix fast path, not a liability-only hint.
        // Nonzero bytes (even reserved bytes) use the complete scanner.
        // The loader fixes the suffix length before this call.
        if self.sqrt_price() != 0
            && self.data[256..272] == [0; 16]
            && hot_all_zero(&self.data[self.prefix + 16..])
        {
            return Ok(());
        }
        self.scan_pool(|_, _| {}).map(|_| ())
    }
    fn decode_pool(
        &self,
    ) -> Result<(crate::passive_segments::SegmentedPool, Vec<usize>), StateError> {
        use crate::passive_segments::SegmentedPool;
        let mut positions = Vec::with_capacity(self.count);
        let mut indices = Vec::with_capacity(self.count);
        let pool = self.scan_pool(|i, p| {
            positions.push(p);
            indices.push(i);
        })?;
        let book = SegmentedPool { pool, positions };
        book.verify().map_err(|_| StateError::Corrupt)?;
        Ok((book, indices))
    }
    fn owner_seat(
        &self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
    ) -> Result<usize, StateError> {
        let i = usize::from(index);
        if i >= self.count || generation == 0 {
            return Err(StateError::Corrupt);
        }
        let o = HEADER + i * SEAT;
        if *owner == [0; 32]
            || self.data[o..o + 32] != *owner
            || get_u64(self.data, o + 32) != generation
        {
            return Err(StateError::InvalidOwner);
        }
        Ok(o)
    }
    fn floors(data: &[u8]) -> Result<[u64; 2], StateError> {
        Ok([
            HotLazyMarket::checked_floor(data, 0)?,
            HotLazyMarket::checked_floor(data, 1)?,
        ])
    }
    fn commit(&mut self, mut next: Vec<u8>) -> Result<(), StateError> {
        self.commit_buffer(&mut next)
    }

    fn commit_buffer(&mut self, next: &mut [u8]) -> Result<(), StateError> {
        let reusable = HotPassiveMarket::load(next, &self.market())?.reusable;
        self.data.copy_from_slice(next);
        self.reusable = reusable;
        Ok(())
    }
    fn ordinary<T>(
        &mut self,
        f: impl FnOnce(&mut HotLazyMarket<'_>) -> Result<T, StateError>,
    ) -> Result<T, StateError> {
        self.validate_pool()?;
        let market = self.market();
        // Borrow the authenticated lazy prefix directly. Its private
        // transitions validate every fallible operation before commit,
        // preserve layout 6 and check passive liability equality before
        // writing. Claims write only reserve/bitmap fields. The LP suffix
        // is outside this borrow and cannot be changed. No second copy or
        // second wrapper-level validation of the same completed transition.
        // All private ordinary targets reconcile the full journal
        // themselves before writing. Do not scan it twice here.
        f(&mut HotLazyMarket::load_layout_header(
            &mut self.data[..self.prefix],
            &market,
            6,
        )?)
    }
    pub fn claim_seat(&mut self, index: u16, owner: &[u8; 32]) -> Result<(), StateError> {
        self.ordinary(|m| m.claim_seat(index, owner))
    }
    pub fn credit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
        vaults: [u64; 2],
    ) -> Result<[u64; 2], StateError> {
        self.reconciled_mutation(|m| m.credit(asset, index, generation, owner, amount, vaults))
    }
    pub fn debit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        amount: u64,
        vaults: [u64; 2],
    ) -> Result<WithdrawalPlan, StateError> {
        self.reconciled_mutation(|m| m.debit(asset, index, generation, owner, amount, vaults))
    }
    // The exclusive layout-6 loader authenticated the pool and journal.
    // Placement/cancellation preserve seat identities, epoch and pending
    // bytes, passive suffix/liabilities and only increase next_sequence
    // (or leave it unchanged). All prior row sequence bounds still hold.
    // Credit/debit change only authenticated free collateral and the
    // corresponding custody total, with checked arithmetic and both
    // projected vault floors; neither changes a pending debit, lazy
    // credit, seat identity, range or historical row. The checked scratch
    // commit still verifies passive liability equality before writing.
    // Every other exposed transition preserves these invariants or
    // revalidates staged bytes before commit, as for claim/execute_active.
    // Do not expose a caller-provided proof or arbitrary public callback.
    fn reconciled_mutation<T>(
        &mut self,
        f: impl FnOnce(&mut HotMarket<'_>) -> Result<T, StateError>,
    ) -> Result<T, StateError> {
        let count = self.count;
        let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
        let mut lazy = HotLazyMarket {
            data: &mut self.data[..self.prefix],
            count,
            prefix,
        };
        let result = lazy.ordinary_reconciled(f)?;
        #[cfg(test)]
        {
            lazy.validate_journal()?;
            self.validate_pool()?;
        }
        Ok(result)
    }
    // Preserve the existing research API and explicit authenticated seat fields.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        qty: u64,
        price: u128,
        sqrt: u128,
    ) -> Result<(), StateError> {
        self.reconciled_mutation(|m| {
            if bid {
                m.place_bid(index, generation, owner, qty, price, sqrt)
            } else {
                m.place_ask(index, generation, owner, qty, price, sqrt)
            }
        })
    }
    pub fn cancel(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        sequence: u64,
    ) -> Result<(), StateError> {
        self.reconciled_mutation(|m| {
            if bid {
                m.cancel_bid(index, generation, owner, sequence)
            } else {
                m.cancel_ask(index, generation, owner, sequence)
            }
        })
    }
    pub fn execute_active(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
    ) -> Result<(u64, [u64; 2], Vec<u64>), StateError> {
        // Loader verified the LP ledger; all ordinary transitions
        // preserve its liabilities and cannot touch the range suffix.
        // Every passive/mixed commit revalidates the complete account.
        // Shape and bindings were authenticated at the exclusive load.
        // All exposed transitions preserve the header shape/discriminator,
        // and commit() fully checks any changed passive account.
        let count = self.count;
        let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
        let mut lazy = HotLazyMarket {
            data: &mut self.data[..self.prefix],
            count,
            prefix,
        };
        let reusable = match self.reusable {
            Some(mask) => mask,
            None => lazy.validate_journal()?,
        };
        let result = lazy.execute_reconciled(bid, fill, limit, vaults, reusable)?;
        self.reusable = None;
        Ok(result)
    }
    pub fn claim(
        &mut self,
        id: u64,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        vaults: [u64; 2],
    ) -> Result<(u8, u64, [u64; 2]), StateError> {
        // The full loader reconciled the journal and LP ledger; every
        // transition either preserves the invariant by construction or
        // revalidates the staged state before commit. No external alias
        // can mutate the account while this exclusive borrow lives.
        // Shape and bindings were authenticated at the exclusive load.
        // All exposed transitions preserve the header shape/discriminator,
        // and commit() fully checks any changed passive account.
        let count = self.count;
        let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
        let mut lazy = HotLazyMarket {
            data: &mut self.data[..self.prefix],
            count,
            prefix,
        };
        let result = lazy.claim_reconciled(id, index, generation, owner, vaults)?;
        self.reusable = None;
        Ok(result)
    }
    /// Research-only native atomic batch transition, not wired to an opcode.
    /// The exclusive loader has reconciled both ledgers. Stage the lazy
    /// prefix once; each row uses the same checked single-claim transition.
    /// A later failed row never commits earlier claims. Each projected
    /// external debit is applied in order, and both floors remain covered.
    /// The eventual processor must authenticate every signer/destination,
    /// execute every transfer and check actual post-CPI balances atomically.
    pub fn claim_batch(
        &mut self,
        claims: &[HotBatchClaim],
        vaults: [u64; 2],
    ) -> Result<Vec<HotBatchPayout>, StateError> {
        if claims.is_empty() || claims.len() > HOT_BATCH_CLAIM_MAX {
            return Err(StateError::Corrupt);
        }
        let mut next = self.data[..self.prefix].to_vec();
        let mut projected = vaults;
        let mut payouts = Vec::with_capacity(claims.len());
        {
            let count = self.count;
            let prefix = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
            let mut lazy = HotLazyMarket {
                data: &mut next,
                count,
                prefix,
            };
            for c in claims {
                let (asset, amount, floors) =
                    lazy.claim_reconciled(c.epoch, c.index, c.generation, &c.owner, projected)?;
                let a = usize::from(asset);
                projected[a] = projected[a]
                    .checked_sub(amount)
                    .ok_or(StateError::Unauthorized)?;
                if projected[0] < floors[0] || projected[1] < floors[1] {
                    return Err(StateError::Unauthorized);
                }
                payouts.push(HotBatchPayout {
                    asset,
                    amount,
                    floors,
                });
            }
            #[cfg(test)]
            lazy.validate_journal()?;
        }
        // All fallible operations preceded this single commit. LP suffix
        // and its liabilities were untouched by the private transition.
        self.data[..self.prefix].copy_from_slice(&next);
        self.reusable = None;
        Ok(payouts)
    }
    /// Convert funded free custody into explicitly segregated range principal;
    /// no caller-supplied principal, mint amount or LP fee is trusted.
    pub fn open_range(
        &mut self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        range: hybrid_engine::range_position::RangePosition,
        vaults: [u64; 2],
    ) -> Result<[u64; 2], StateError> {
        let seat = self.owner_seat(index, generation, owner)?;
        let o = self.row(usize::from(index));
        self.validate_pool()?;
        if !hot_all_zero(&self.data[o..o + HOT_PASSIVE_ROW]) {
            return Err(StateError::Full);
        }
        let (base, quote) = range
            .required_deposit(self.sqrt_price())
            .map_err(|_| StateError::InvalidAsk)?;
        if base == 0 && quote == 0 {
            return Err(StateError::InvalidAsk);
        }
        let floor = Self::floors(self.data)?;
        if (0..2).any(|a| vaults[a] < floor[a]) {
            return Err(StateError::Unauthorized);
        }
        let mut next = self.data.to_vec();
        for (a, amount) in [base, quote].into_iter().enumerate() {
            for off in [seat + 40 + a * 16, 176 + a * 8] {
                let v = get_u64(&next, off)
                    .checked_sub(amount)
                    .ok_or(StateError::Unauthorized)?;
                put_u64(&mut next, off, v);
            }
            let off = 256 + a * 8;
            let v = get_u64(&next, off)
                .checked_add(amount)
                .ok_or(StateError::Corrupt)?;
            put_u64(&mut next, off, v);
        }
        put_u128(&mut next, o, range.lower_sqrt_price_x64);
        put_u128(&mut next, o + 16, range.upper_sqrt_price_x64);
        put_u128(&mut next, o + 32, range.liquidity);
        put_u64(&mut next, o + 48, base);
        put_u64(&mut next, o + 56, quote);
        if Self::floors(&next)? != floor {
            return Err(StateError::Corrupt);
        }
        self.commit(next)?;
        Ok([base, quote])
    }
    /// Single-segment exact-in diagnostic only. Until the mixed router is
    /// integrated, reject any active order on the executable side rather
    /// than silently trade around it. Range crossings fail closed.
    pub fn swap_passive(
        &mut self,
        buy: bool,
        gross: u64,
        min_out: u64,
        vaults: [u64; 2],
    ) -> Result<(crate::passive_execution::PricedSegment, [u64; 2]), StateError> {
        if self.active_edge(buy)?.0.is_some() {
            return Err(StateError::InvalidAsk);
        }
        self.passive_segment(buy, gross, min_out, vaults)
    }
    /// Derive best executable active price and total quantity at or better
    /// than the live passive spot from the owned book, not caller hints.
    fn active_edge(&self, buy: bool) -> Result<(Option<u128>, u64), StateError> {
        let spot =
            hybrid_engine::spot_price_x64(self.sqrt_price()).map_err(|_| StateError::InvalidAsk)?;
        // Layout 6 has the same immutable active row offsets as layout 4.
        // The enclosing loader already authenticated the header and size.
        let rows = self.count * MULTI_ORDER_SLOTS;
        let start = HEADER + self.count * SEAT + if buy { 0 } else { rows * ORDER };
        let mut best: Option<u128> = None;
        let mut eligible = 0u64;
        for i in 0..rows {
            let o = start + i * ORDER;
            let qty = get_u64(self.data, o + 32);
            if qty == 0 {
                if self.data[o..o + ORDER].iter().any(|b| *b != 0) {
                    return Err(StateError::Corrupt);
                }
                continue;
            }
            let price = get_u128(self.data, o);
            let row = AskEntry {
                price_x64: price,
                sqrt_price_x64: get_u128(self.data, o + 16),
                base_qty: qty,
                sequence: get_u64(self.data, o + 40),
            };
            row.validate()?;
            best = Some(match best {
                None => price,
                Some(old) => {
                    if buy {
                        old.min(price)
                    } else {
                        old.max(price)
                    }
                }
            });
            if (buy && price <= spot) || (!buy && price >= spot) {
                eligible = eligible.checked_add(qty).ok_or(StateError::Corrupt)?;
            }
        }
        Ok((best, eligible))
    }
    /// Internal passive transition. Standalone and mixed callers enforce
    /// the respective active-price guards before allowing it to commit.
    fn passive_segment(
        &mut self,
        buy: bool,
        gross: u64,
        min_out: u64,
        vaults: [u64; 2],
    ) -> Result<(crate::passive_execution::PricedSegment, [u64; 2]), StateError> {
        let mut next = self.data.to_vec();
        self.passive_segment_with_buffer(buy, gross, min_out, vaults, &mut next)
    }

    fn passive_segment_with_buffer(
        &mut self,
        buy: bool,
        gross: u64,
        min_out: u64,
        vaults: [u64; 2],
        next: &mut [u8],
    ) -> Result<(crate::passive_execution::PricedSegment, [u64; 2]), StateError> {
        use crate::passive_execution::{apply_priced_segment, Direction};
        if next.len() != self.data.len() {
            return Err(StateError::Corrupt);
        }
        let (mut book, indices) = self.decode_pool()?;
        let old = Self::floors(self.data)?;
        if (0..2).any(|a| vaults[a] < old[a]) {
            return Err(StateError::Unauthorized);
        }
        let mut sqrt = self.sqrt_price();
        let result = apply_priced_segment(
            &mut book,
            &mut sqrt,
            if buy {
                Direction::BuyBase
            } else {
                Direction::SellBase
            },
            gross,
            100,
            min_out,
        )
        .map_err(|_| StateError::InvalidAsk)?;
        let input = usize::from(buy);
        let output = 1 - input;
        let mut projected = vaults;
        projected[input] = projected[input]
            .checked_add(gross)
            .ok_or(StateError::Corrupt)?;
        projected[output] = projected[output]
            .checked_sub(result.output)
            .ok_or(StateError::Unauthorized)?;
        next.copy_from_slice(self.data);
        put_u128(next, self.prefix, sqrt);
        for (i, p) in indices.into_iter().zip(book.positions.iter()) {
            let o = self.row(i);
            for (j, v) in [p.base, p.quote, p.base_fees, p.quote_fees]
                .into_iter()
                .enumerate()
            {
                put_u64(next, o + 48 + j * 8, v);
            }
        }
        put_u64(
            next,
            256,
            book.pool
                .base_reserve
                .checked_add(book.pool.accrued_base_fees)
                .ok_or(StateError::Corrupt)?,
        );
        put_u64(
            next,
            264,
            book.pool
                .quote_reserve
                .checked_add(book.pool.accrued_quote_fees)
                .ok_or(StateError::Corrupt)?,
        );
        let floors = Self::floors(next)?;
        if floors[input] != old[input].checked_add(gross).ok_or(StateError::Corrupt)?
            || floors[output]
                != old[output]
                    .checked_sub(result.output)
                    .ok_or(StateError::Corrupt)?
            || (0..2).any(|a| projected[a] < floors[a])
        {
            return Err(StateError::Unauthorized);
        }
        self.commit_buffer(next)?;
        Ok((result, floors))
    }
    /// Bounded native mixed-route candidate. All legs are replayed against
    /// current state on scratch; active legs may only consume prices at
    /// or better than spot, passive legs may not bypass eligible active
    /// depth or cross the next active price. Ties favor the active book.
    /// A passive leg may land on the next active price; it may not trade
    /// through it. Existing segment boundary restrictions still apply.
    /// No state escapes until aggregate limits and both vault floors pass.
    /// A future processor must execute only the aggregate SPL transfer and
    /// authenticate the account graph, signer and token balances atomically.
    pub fn execute_mixed(
        &mut self,
        buy: bool,
        legs: &[HotMixedLeg],
        max_input: u64,
        min_output: u64,
        vaults: [u64; 2],
    ) -> Result<HotMixedResult, StateError> {
        if legs.len() < 2
            || legs.len() > 4
            || max_input == 0
            || min_output == 0
            || !legs.iter().any(|l| matches!(l, HotMixedLeg::Active { .. }))
            || !legs
                .iter()
                .any(|l| matches!(l, HotMixedLeg::Passive { .. }))
        {
            return Err(StateError::InvalidAsk);
        }
        let input = usize::from(buy);
        let output = 1 - input;
        let old = Self::floors(self.data)?;
        if (0..2).any(|a| vaults[a] < old[a]) {
            return Err(StateError::Unauthorized);
        }
        let market = self.market();
        let mut next = self.data.to_vec();
        // One transition buffer shared by all legs, plus one reusable
        // active-prefix planner buffer. SBF bump allocation never frees
        // dropped Vec storage, so do not allocate a ledger copy per leg.
        let mut transition = vec![0; self.data.len()];
        let active_prefix = HEADER + self.count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
        let mut active_scratch = vec![0; active_prefix];
        let mut projected = vaults;
        let (mut total_in, mut total_out) = (0u64, 0u64);
        let mut epochs = Vec::with_capacity(HOT_LAZY_EPOCHS);
        {
            let mut m = HotPassiveMarket::load(&mut next, &market)?;
            for leg in legs {
                let (best, eligible) = m.active_edge(buy)?;
                let (spent, received, floors) = match *leg {
                    HotMixedLeg::Active { base } => {
                        if base == 0 || base > eligible {
                            return Err(StateError::InvalidAsk);
                        }
                        let count = m.count;
                        let mut lazy = HotLazyMarket {
                            data: &mut m.data[..m.prefix],
                            count,
                            prefix: active_prefix,
                        };
                        let reusable = match m.reusable {
                            Some(mask) => mask,
                            None => lazy.validate_journal()?,
                        };
                        let (quote, f, ids) = lazy.execute_with_buffers(
                            !buy,
                            base,
                            if buy { u64::MAX } else { 1 },
                            projected,
                            reusable,
                            &mut active_scratch,
                            &mut transition,
                        )?;
                        m.reusable = None;
                        epochs.extend(ids);
                        if buy {
                            (quote, base, f)
                        } else {
                            (base, quote, f)
                        }
                    }
                    HotMixedLeg::Passive { gross } => {
                        if gross == 0 || eligible != 0 {
                            return Err(StateError::InvalidAsk);
                        }
                        let (priced, f) = m.passive_segment_with_buffer(
                            buy,
                            gross,
                            1,
                            projected,
                            &mut transition,
                        )?;
                        let end = hybrid_engine::spot_price_x64(m.sqrt_price())
                            .map_err(|_| StateError::InvalidAsk)?;
                        if best.is_some_and(|p| if buy { end > p } else { end < p }) {
                            return Err(StateError::InvalidAsk);
                        }
                        (gross, priced.output, f)
                    }
                };
                total_in = total_in.checked_add(spent).ok_or(StateError::Corrupt)?;
                total_out = total_out.checked_add(received).ok_or(StateError::Corrupt)?;
                if total_in > max_input {
                    return Err(StateError::Unauthorized);
                }
                projected[input] = projected[input]
                    .checked_add(spent)
                    .ok_or(StateError::Corrupt)?;
                projected[output] = projected[output]
                    .checked_sub(received)
                    .ok_or(StateError::Unauthorized)?;
                if (0..2).any(|a| projected[a] < floors[a]) {
                    return Err(StateError::Unauthorized);
                }
            }
        }
        if total_out < min_output {
            return Err(StateError::Unauthorized);
        }
        let floors = Self::floors(&next)?;
        if floors[input]
            != old[input]
                .checked_add(total_in)
                .ok_or(StateError::Corrupt)?
            || floors[output]
                != old[output]
                    .checked_sub(total_out)
                    .ok_or(StateError::Corrupt)?
            || (0..2).any(|a| projected[a] < floors[a])
        {
            return Err(StateError::Corrupt);
        }
        self.commit(next)?;
        Ok(HotMixedResult {
            input: total_in,
            output: total_out,
            floors,
            epochs,
        })
    }

    /// Redeem current principal and attributed fees back to authenticated
    /// free custody; ordinary withdrawal is the only external payout path.
    pub fn redeem(
        &mut self,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        vaults: [u64; 2],
    ) -> Result<[u64; 2], StateError> {
        let seat = self.owner_seat(index, generation, owner)?;
        let (mut book, indices) = self.decode_pool()?;
        let j = indices
            .iter()
            .position(|i| *i == usize::from(index))
            .ok_or(StateError::NotFound)?;
        let (base, quote) = book.redeem(j).map_err(|_| StateError::Corrupt)?;
        let floor = Self::floors(self.data)?;
        if (0..2).any(|a| vaults[a] < floor[a]) {
            return Err(StateError::Unauthorized);
        }
        let mut next = self.data.to_vec();
        let o = self.row(usize::from(index));
        next[o..o + HOT_PASSIVE_ROW].fill(0);
        for (a, amount) in [base, quote].into_iter().enumerate() {
            for off in [seat + 40 + a * 16, 176 + a * 8] {
                let v = get_u64(&next, off)
                    .checked_add(amount)
                    .ok_or(StateError::Corrupt)?;
                put_u64(&mut next, off, v);
            }
            let off = 256 + a * 8;
            let v = get_u64(&next, off)
                .checked_sub(amount)
                .ok_or(StateError::Corrupt)?;
            put_u64(&mut next, off, v);
        }
        if Self::floors(&next)? != floor {
            return Err(StateError::Corrupt);
        }
        self.commit(next)?;
        Ok([base, quote])
    }
}

#[path = "hot_market_indexed.rs"]
pub mod indexed_storage;

#[cfg(any(test, feature = "compact-storage-probe"))]
#[path = "hot_market_compact_bounded.rs"]
pub mod compact_storage;

#[cfg(test)]
#[path = "hot_market_compact_research.rs"]
mod compact_epoch_research;

#[cfg(test)]
mod tests {
    #[test]
    fn hot_integer_sqrt_validation_matches_reference() {
        let q = hybrid_engine::Q64;
        for k in [
            1u64,
            2,
            3,
            17,
            65535,
            u64::from(u32::MAX),
            u64::from(u32::MAX) + 1,
            u64::MAX,
        ] {
            let sqrt = u128::from(k) * q;
            let lower = (u128::from(k) * u128::from(k)).checked_mul(q);
            for price in [
                Some(0),
                Some(q),
                lower,
                lower.and_then(|x| x.checked_sub(1)),
                lower.and_then(|x| x.checked_add(u128::from(k) * 2 - 1)),
                lower.and_then(|x| x.checked_add(u128::from(k) * 2)),
                Some(u128::MAX),
            ]
            .into_iter()
            .flatten()
            {
                for root in [sqrt, sqrt - 1, sqrt + 1] {
                    for (weight, sequence) in [(1, 1), (0, 1), (1, 0)] {
                        let row = AskEntry {
                            price_x64: price,
                            sqrt_price_x64: root,
                            base_qty: weight,
                            sequence,
                        };
                        assert_eq!(
                            hot_validate_row(row),
                            row.validate(),
                            "price={price} sqrt={root}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn disjoint_initializers_reject_every_dirty_byte_before_writing() {
        let keys = [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]];
        let q = hybrid_engine::Q64;
        for count in [1usize, 8, MULTI_ORDER_MAX_SEATS] {
            let seat_end = HEADER + count * SEAT;
            let active_end = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER);
            let lazy_end = hot_lazy_bytes(count).unwrap();
            let passive_end = hot_passive_bytes(count).unwrap();
            for (layout, len) in [
                (0u8, seat_end),
                (4, active_end),
                (5, lazy_end),
                (6, passive_end),
            ] {
                let init = |data: &mut [u8]| match layout {
                    0 => initialize(data, keys, 254, [6, 9]),
                    4 => initialize_multi_order(data, keys, 254, [6, 9]),
                    5 => initialize_lazy_market(data, count, keys, 254, [6, 9]),
                    6 => initialize_passive_market(data, count, keys, 254, [6, 9], q),
                    _ => unreachable!(),
                };
                // Independent byte-level oracle for every clean layout.
                let mut expected = vec![0; len];
                expected[..8].copy_from_slice(&MAGIC);
                expected[8] = 2;
                expected[9] = 254;
                expected[10..12].copy_from_slice(&[6, 9]);
                expected[12..14].copy_from_slice(&(count as u16).to_le_bytes());
                for (i, key) in keys[..5].iter().enumerate() {
                    expected[16 + i * 32..48 + i * 32].copy_from_slice(key);
                }
                expected[224..256].copy_from_slice(&keys[5]);
                if layout != 0 {
                    put_u64(&mut expected, 288, 1);
                    expected[296] = layout;
                }
                if layout >= 5 {
                    put_u64(&mut expected, 304, 1);
                }
                if layout == 6 {
                    put_u128(&mut expected, lazy_end, q);
                }
                let mut clean = vec![0; len];
                init(&mut clean).unwrap();
                assert_eq!(clean, expected);
                let before = clean.clone();
                assert_eq!(init(&mut clean), Err(StateError::Corrupt));
                assert_eq!(clean, before);
                // Poison every byte, including all section boundaries.
                // A rejection must never partially initialize the prefix.
                let mut dirty = vec![0; len];
                for i in 0..len {
                    dirty[i] = 1;
                    let before = dirty.clone();
                    assert_eq!(
                        init(&mut dirty),
                        Err(StateError::Corrupt),
                        "layout={layout} count={count} byte={i}"
                    );
                    assert_eq!(dirty, before);
                    dirty[i] = 0;
                }
                for bad_keys in [
                    [[0; 32]; 6],
                    [[1; 32], [1; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                ] {
                    let before = dirty.clone();
                    let result = match layout {
                        0 => initialize(&mut dirty, bad_keys, 254, [6, 9]),
                        4 => initialize_multi_order(&mut dirty, bad_keys, 254, [6, 9]),
                        5 => initialize_lazy_market(&mut dirty, count, bad_keys, 254, [6, 9]),
                        6 => initialize_passive_market(&mut dirty, count, bad_keys, 254, [6, 9], q),
                        _ => unreachable!(),
                    };
                    assert_eq!(result, Err(StateError::Corrupt));
                    assert_eq!(dirty, before);
                }
            }
        }
    }

    #[test]
    fn word_zero_scan_matches_every_reserved_byte() {
        for len in [
            0usize, 1, 7, 8, 9, 16, 48, 64, 80, 144, 224, 704, 1344, 1345, 2112, 5376, 5377,
        ] {
            let mut data = vec![0u8; len + 1];
            assert!(hot_all_zero(&data[1..]));
            for i in 0..len {
                data[1 + i] = 0x80;
                assert!(!hot_all_zero(&data[1..]), "len={len} byte={i}");
                data[1 + i] = 0;
            }
        }
    }
    #[test]
    fn first_epoch_fast_path_matches_general_across_live_claimed_and_dirty_tail() {
        let q = hybrid_engine::Q64;
        for count in [1usize, 8] {
            for bid in [false, true] {
                let mut b = vec![0; hot_lazy_bytes(count).unwrap()];
                initialize_lazy_market(
                    &mut b,
                    count,
                    [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                    254,
                    [6, 6],
                )
                .unwrap();
                let mut m = HotLazyMarket::load(&mut b, &[1; 32]).unwrap();
                let asset = usize::from(bid);
                let mut v = [0u64; 2];
                for i in 0..count as u16 {
                    let owner = [7 + i as u8; 32];
                    m.claim_seat(i, &owner).unwrap();
                    m.credit(asset as u8, i, 1, &owner, 200, v).unwrap();
                    v[asset] += 200;
                    m.place(bid, i, 1, &owner, 100, q, q).unwrap();
                }
                let fill = 100 * count as u64;
                let limit = if bid { fill } else { fill + fill / 100 };
                let (_, f, _) = m.execute(bid, fill, limit, v).unwrap();
                v = f;
                assert_eq!(m.validate_journal().unwrap(), 14);
                assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                // The optimized first-epoch scanner must agree with
                // the general validator on every byte of the live epoch,
                // per-seat pending ledger and header reserve counters.
                for off in (m.prefix..m.epoch(1)).chain(192..208).chain(272..288) {
                    let old = m.data[off];
                    m.data[off] ^= 1;
                    assert_eq!(
                        m.validate_journal().is_ok(),
                        m.validate_journal_sized::<0>().is_ok(),
                        "live epoch count={count} bid={bid} off={off}"
                    );
                    m.data[off] = old;
                }
                let tail = m.epoch(1);
                for off in tail..m.data.len() {
                    m.data[off] ^= 1;
                    assert_eq!(
                        m.validate_journal().is_ok(),
                        m.validate_journal_sized::<0>().is_ok(),
                        "dirty tail {off}"
                    );
                    m.data[off] ^= 1;
                }
                for i in (0..count as u16).rev() {
                    let (_, _, f) = m.claim(1, i, 1, &[7 + i as u8; 32], v).unwrap();
                    v = f;
                    assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                }
                assert_eq!(m.validate_journal().unwrap(), 15);
                for i in 0..count as u16 {
                    m.place(bid, i, 1, &[7 + i as u8; 32], 100, q, q).unwrap();
                }
                let (_, _, ids) = m.execute(bid, fill, limit, v).unwrap();
                assert_eq!(ids, vec![2]);
                assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
            }
        }
    }

    #[test]
    fn side_specialized_first_epoch_matches_sparse_and_interleaved_claims() {
        let q = hybrid_engine::Q64;
        for bid in [false, true] {
            let mut b = vec![0; hot_lazy_bytes(8).unwrap()];
            initialize_lazy_market(
                &mut b,
                8,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
            )
            .unwrap();
            let mut m = HotLazyMarket::load(&mut b, &[1; 32]).unwrap();
            let asset = usize::from(bid);
            let mut v = [0u64; 2];
            for i in 0..8u16 {
                let owner = [7 + i as u8; 32];
                m.claim_seat(i, &owner).unwrap();
                if [1u16, 4, 7].contains(&i) {
                    m.credit(asset as u8, i, 1, &owner, 200, v).unwrap();
                    v[asset] += 200;
                    m.place(bid, i, 1, &owner, 100, q, q).unwrap();
                }
            }
            let (_, f, ids) = m.execute(bid, 300, if bid { 300 } else { 303 }, v).unwrap();
            assert_eq!(ids, vec![1]);
            v = f;
            // A zip must never accept shortened or extended sections.
            {
                let epoch = &m.data[m.epoch(0)..m.epoch(1)];
                let seats = &m.data[HEADER..HEADER + 8 * SEAT];
                let pending = &m.data[m.prefix..m.prefix + 8 * 16];
                let next_id = get_u64(m.data, 304);
                let next_sequence = get_u64(m.data, 288);
                let scan = |e: &[u8], s: &[u8], p: &[u8]| {
                    if bid {
                        m.validate_first_epoch::<8, 1>(e, s, p, next_id, next_sequence)
                    } else {
                        m.validate_first_epoch::<8, 0>(e, s, p, next_id, next_sequence)
                    }
                };
                assert_eq!(scan(epoch, seats, pending), m.validate_journal_sized::<0>());
                for n in [1, HOT_LAZY_ROW] {
                    assert_eq!(
                        scan(&epoch[..epoch.len() - n], seats, pending),
                        Err(StateError::Corrupt)
                    );
                }
                for n in [1, SEAT] {
                    assert_eq!(
                        scan(epoch, &seats[..seats.len() - n], pending),
                        Err(StateError::Corrupt)
                    );
                }
                for n in [1, 16] {
                    assert_eq!(
                        scan(epoch, seats, &pending[..pending.len() - n]),
                        Err(StateError::Corrupt)
                    );
                }
                let mut e = epoch.to_vec();
                e.push(0);
                let mut s = seats.to_vec();
                s.push(0);
                let mut p = pending.to_vec();
                p.push(0);
                assert_eq!(scan(&e, seats, pending), Err(StateError::Corrupt));
                assert_eq!(scan(epoch, &s, pending), Err(StateError::Corrupt));
                assert_eq!(scan(epoch, seats, &p), Err(StateError::Corrupt));
            }
            let order = [4u16, 1, 7];
            for stage in 0..=order.len() {
                assert_eq!(
                    m.validate_journal().unwrap(),
                    if stage == order.len() { 15 } else { 14 }
                );
                assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                // Exercise every byte of occupied and unused roster rows,
                // both pending words, both reserve pairs and seat identity.
                // Compare acceptance and the exact reusable mask with the
                // unchanged general scanner after each out-of-order claim.
                for off in (m.prefix..m.epoch(1))
                    .chain(192..208)
                    .chain(272..288)
                    .chain((0..8).flat_map(|i| HEADER + i * SEAT..HEADER + i * SEAT + 40))
                {
                    m.data[off] ^= 1;
                    let fast = m.validate_journal();
                    let general = m.validate_journal_sized::<0>();
                    assert_eq!(fast.ok(), general.ok(), "bid={bid} stage={stage} off={off}");
                    m.data[off] ^= 1;
                }
                // Invalid persisted side must never select an accepted lane.
                let e = m.epoch(0);
                let old = m.data[e + 8];
                m.data[e + 8] = 2;
                assert_eq!(m.validate_journal(), Err(StateError::Corrupt));
                m.data[e + 8] = old;
                if let Some(&i) = order.get(stage) {
                    let (_, _, f) = m.claim(1, i, 1, &[7 + i as u8; 32], v).unwrap();
                    v = f;
                }
            }
        }
    }

    #[test]
    fn fixed_capacity_journal_scan_matches_dynamic_for_all_supported_sizes() {
        let q = hybrid_engine::Q64;
        for count in 1..=MULTI_ORDER_MAX_SEATS {
            for bid in [false, true] {
                let mut b = vec![0; hot_lazy_bytes(count).unwrap()];
                initialize_lazy_market(
                    &mut b,
                    count,
                    [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                    254,
                    [6, 6],
                )
                .unwrap();
                let mut m = HotLazyMarket::load(&mut b, &[1; 32]).unwrap();
                assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                let asset = usize::from(bid);
                let mut v = [0u64; 2];
                for i in 0..count as u16 {
                    let owner = [7 + i as u8; 32];
                    m.claim_seat(i, &owner).unwrap();
                    m.credit(asset as u8, i, 1, &owner, 100, v).unwrap();
                    v[asset] += 100;
                    m.place(bid, i, 1, &owner, 100, q, q).unwrap();
                }
                let fill = 100 * count as u64;
                let (_, f, ids) = m
                    .execute(bid, fill, if bid { fill } else { fill + fill / 100 }, v)
                    .unwrap();
                assert_eq!(ids, vec![1]);
                v = f;
                assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                for i in (0..count as u16).rev() {
                    let (_, _, f) = m.claim(1, i, 1, &[7 + i as u8; 32], v).unwrap();
                    v = f;
                    assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                }
                for off in (m.prefix..m.data.len())
                    .step_by(7)
                    .chain(192..208)
                    .chain(272..288)
                {
                    let old = m.data[off];
                    m.data[off] ^= 1;
                    assert_eq!(
                        m.validate_journal(),
                        m.validate_journal_sized::<0>(),
                        "count={count} bid={bid} off={off}"
                    );
                    m.data[off] = old;
                }
            }
        }
    }

    #[test]
    fn eight_maker_claim_reconciles_epoch_totals_and_other_vault_floor() {
        let q = hybrid_engine::Q64;
        let mut b = vec![0; hot_passive_bytes(8).unwrap()];
        initialize_passive_market(
            &mut b,
            8,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
        let mut v = [0u64, 0];
        for i in 0..8u16 {
            let owner = [7 + i as u8; 32];
            m.claim_seat(i, &owner).unwrap();
            m.credit(0, i, 1, &owner, 101, v).unwrap();
            v[0] += 101;
            m.place(false, i, 1, &owner, 100, q, q).unwrap();
        }
        let (_, f, ids) = m.execute_active(false, 800, 808, v).unwrap();
        assert_eq!(f, [8, 808]);
        assert_eq!(ids, vec![1]);
        v = f;
        for i in [7u16, 0, 6, 1, 5, 2, 4, 3] {
            let owner = [7 + i as u8; 32];
            let before = m.data.to_vec();
            assert!(m.claim(1, i, 1, &owner, [7, v[1]]).is_err());
            assert_eq!(m.data, &before[..]);
            assert!(m.claim(1, i, 1, &owner, [8, v[1] - 1]).is_err());
            assert_eq!(m.data, &before[..]);
            let (_, payout, f) = m.claim(1, i, 1, &owner, v).unwrap();
            assert_eq!(payout, 100);
            v[1] -= 100;
            assert_eq!(f, v);
            let key = m.market();
            let prefix = m.prefix;
            HotLazyMarket::load_layout(&mut m.data[..prefix], &key, 6).unwrap();
        }
        assert_eq!(v, [8, 8]);
        HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
    }

    #[test]
    fn batch_claim_matches_serial_claims_and_is_atomic() {
        let q = hybrid_engine::Q64;
        for count in [1usize, 8] {
            for bid in [false, true] {
                let mut b = vec![0; hot_passive_bytes(count).unwrap()];
                initialize_passive_market(
                    &mut b,
                    count,
                    [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                    254,
                    [6, 6],
                    q,
                )
                .unwrap();
                let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
                let side = usize::from(bid);
                let mut v = [0u64; 2];
                for i in 0..count as u16 {
                    let owner = [7 + i as u8; 32];
                    m.claim_seat(i, &owner).unwrap();
                    m.credit(side as u8, i, 1, &owner, 200, v).unwrap();
                    v[side] += 200;
                    m.place(bid, i, 1, &owner, 100, q, q).unwrap();
                }
                let fill = 100 * count as u64;
                let (_, f, ids) = m
                    .execute_active(bid, fill, if bid { fill } else { fill + fill / 100 }, v)
                    .unwrap();
                assert_eq!(ids, vec![1]);
                v = f;
                let claims: Vec<_> = (0..count as u16)
                    .rev()
                    .map(|i| HotBatchClaim {
                        epoch: 1,
                        index: i,
                        generation: 1,
                        owner: [7 + i as u8; 32],
                    })
                    .collect();
                let before = m.data.to_vec();
                let reusable = m.reusable;
                assert_eq!(m.claim_batch(&[], v), Err(StateError::Corrupt));
                assert_eq!(
                    m.claim_batch(&vec![claims[0]; HOT_BATCH_CLAIM_MAX + 1], v),
                    Err(StateError::Corrupt)
                );
                let mut invalid = claims.clone();
                invalid.last_mut().unwrap().generation = 2;
                assert_eq!(m.claim_batch(&invalid, v), Err(StateError::InvalidOwner));
                let mut invalid = claims.clone();
                invalid.last_mut().unwrap().owner = [99; 32];
                assert_eq!(m.claim_batch(&invalid, v), Err(StateError::InvalidOwner));
                let mut invalid = claims.clone();
                invalid.last_mut().unwrap().epoch = 999;
                assert_eq!(m.claim_batch(&invalid, v), Err(StateError::NotFound));
                assert_eq!(
                    m.claim_batch(&[claims[0], claims[0]], v),
                    Err(StateError::InvalidOwner)
                );
                for asset in 0..2 {
                    let mut low = v;
                    low[asset] -= 1;
                    assert_eq!(m.claim_batch(&claims, low), Err(StateError::Unauthorized));
                }
                assert_eq!(m.data, &before[..]);
                assert_eq!(m.reusable, reusable);
                let mut expected = before;
                let mut serial = HotPassiveMarket::load(&mut expected, &[1; 32]).unwrap();
                let mut out = Vec::new();
                let mut actual = v;
                for c in &claims {
                    let (asset, amount, floors) = serial
                        .claim(c.epoch, c.index, c.generation, &c.owner, actual)
                        .unwrap();
                    actual[usize::from(asset)] -= amount;
                    out.push(HotBatchPayout {
                        asset,
                        amount,
                        floors,
                    });
                }
                assert_eq!(m.claim_batch(&claims, v).unwrap(), out);
                assert_eq!(m.data, serial.data);
                assert_eq!(m.reusable, None);
                let after = m.data.to_vec();
                assert_eq!(
                    m.claim_batch(&claims, actual),
                    Err(StateError::InvalidOwner)
                );
                assert_eq!(m.data, &after[..]);
                HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
            }
        }
    }

    #[test]
    fn batch_mixed_epochs_assets_live_range_and_reused_slot_match_serial() {
        use hybrid_engine::range_position::RangePosition;
        let q = hybrid_engine::Q64;
        let mut b = vec![0; hot_passive_bytes(8).unwrap()];
        initialize_passive_market(
            &mut b,
            8,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
        let mut v = [0u64; 2];
        for i in 0..4u16 {
            let owner = [7 + i as u8; 32];
            m.claim_seat(i, &owner).unwrap();
            for a in 0..2u8 {
                m.credit(a, i, 1, &owner, 2000, v).unwrap();
                v[usize::from(a)] += 2000;
            }
        }
        let range = RangePosition {
            lower_sqrt_price_x64: q / 2,
            upper_sqrt_price_x64: 2 * q,
            liquidity: 1000,
        };
        assert_eq!(m.open_range(3, 1, &[10; 32], range, v).unwrap(), [500, 500]);
        // First epoch has two makers; settle just one before creating
        // further ASK/BID epochs. The historical claimed row remains.
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        m.place(false, 2, 1, &[9; 32], 100, q, q).unwrap();
        let (_, f, ids) = m.execute_active(false, 200, 202, v).unwrap();
        assert_eq!(ids, vec![1]);
        v = f;
        let (_, p, f) = m.claim(1, 0, 1, &[7; 32], v).unwrap();
        assert_eq!(p, 100);
        v = f;
        m.place(true, 1, 1, &[8; 32], 100, q, q).unwrap();
        let (_, f, ids) = m.execute_active(true, 100, 100, v).unwrap();
        assert_eq!(ids, vec![2]);
        v = f;
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let (_, f, ids) = m.execute_active(false, 100, 101, v).unwrap();
        assert_eq!(ids, vec![3]);
        v = f;
        assert_eq!(HotPassiveMarket::floors(m.data).unwrap(), v);
        // Include nonzero LP fees from both passive directions while
        // outstanding epochs coexist with the range ledger.
        let (buy, f) = m.swap_passive(true, 101, 1, v).unwrap();
        assert_eq!(buy.fee, 2);
        v = f;
        let (sell, f) = m.swap_passive(false, 101, 1, v).unwrap();
        assert_eq!(sell.fee, 2);
        v = f;
        super::compact_epoch_research::assert_round_trip(m.data);
        let before = m.data.to_vec();
        let reusable = m.reusable;
        let suffix = m.data[m.prefix..].to_vec();
        let lp = m.data[256..272].to_vec();
        let fees = m.data[208..224].to_vec();
        let claims = [
            HotBatchClaim {
                epoch: 3,
                index: 0,
                generation: 1,
                owner: [7; 32],
            },
            HotBatchClaim {
                epoch: 2,
                index: 1,
                generation: 1,
                owner: [8; 32],
            },
            HotBatchClaim {
                epoch: 1,
                index: 2,
                generation: 1,
                owner: [9; 32],
            },
        ];
        let mut invalid = claims;
        invalid[2] = HotBatchClaim {
            epoch: 1,
            index: 0,
            generation: 1,
            owner: [7; 32],
        };
        assert_eq!(m.claim_batch(&invalid, v), Err(StateError::InvalidOwner));
        assert_eq!(m.data, &before[..]);
        assert_eq!(m.reusable, reusable);
        for a in 0..2 {
            let mut low = v;
            low[a] -= 1;
            assert_eq!(m.claim_batch(&claims, low), Err(StateError::Unauthorized));
            assert_eq!(m.data, &before[..]);
            assert_eq!(m.reusable, reusable);
        }
        // Compare out-of-order mixed-asset payouts and the entire account
        // against independently reloaded serial claims at every step.
        let mut expected = before;
        let mut out = Vec::new();
        let mut actual = v;
        for c in &claims {
            let mut serial = HotPassiveMarket::load(&mut expected, &[1; 32]).unwrap();
            let (asset, amount, floors) = serial
                .claim(c.epoch, c.index, c.generation, &c.owner, actual)
                .unwrap();
            actual[usize::from(asset)] -= amount;
            assert_eq!(floors, actual);
            out.push(HotBatchPayout {
                asset,
                amount,
                floors,
            });
        }
        assert_eq!(
            out.iter().map(|p| p.asset).collect::<Vec<_>>(),
            vec![1, 0, 1]
        );
        assert_eq!(m.claim_batch(&claims, v).unwrap(), out);
        assert_eq!(m.data, &expected[..]);
        assert_eq!(&m.data[m.prefix..], &suffix[..]);
        assert_eq!(&m.data[256..272], &lp[..]);
        assert_eq!(&m.data[208..224], &fees[..]);
        assert_eq!(HotPassiveMarket::floors(m.data).unwrap(), actual);
        assert_eq!(m.reusable, None);
        // Reload, reuse a fully claimed slot, then batch a fresh claim.
        let mut m = HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
        assert_eq!(m.reusable, Some(15));
        m.place(false, 2, 1, &[9; 32], 100, q, q).unwrap();
        let (_, f, ids) = m.execute_active(false, 100, 101, actual).unwrap();
        assert_eq!(ids, vec![4]);
        v = f;
        let before = m.data.to_vec();
        assert_eq!(m.claim_batch(&[claims[2]], v), Err(StateError::NotFound));
        assert_eq!(m.data, &before[..]);
        let fresh = HotBatchClaim {
            epoch: 4,
            index: 2,
            generation: 1,
            owner: [9; 32],
        };
        let mut expected = before;
        let mut serial = HotPassiveMarket::load(&mut expected, &[1; 32]).unwrap();
        let (asset, amount, floors) = serial.claim(4, 2, 1, &[9; 32], v).unwrap();
        assert_eq!(
            m.claim_batch(&[fresh], v).unwrap(),
            vec![HotBatchPayout {
                asset,
                amount,
                floors
            }]
        );
        assert_eq!(m.data, serial.data);
        super::compact_epoch_research::assert_round_trip(m.data);
        let mut m = HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
        assert_eq!(
            m.redeem(3, 1, &[10; 32], floors).unwrap(),
            [get_u64(&lp, 0), get_u64(&lp, 8)]
        );
        assert_eq!([get_u64(m.data, 256), get_u64(m.data, 264)], [0, 0]);
        HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
    }

    #[test]
    fn claim_fixed_slices_match_exact_byte_transition_in_both_directions() {
        let q = hybrid_engine::Q64;
        for count in [1usize, 8] {
            for bid in [false, true] {
                let mut b = vec![0; hot_lazy_bytes(count).unwrap()];
                initialize_lazy_market(
                    &mut b,
                    count,
                    [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                    254,
                    [6, 6],
                )
                .unwrap();
                let mut m = HotLazyMarket::load(&mut b, &[1; 32]).unwrap();
                let side = usize::from(bid);
                let asset = 1 - side;
                let mut v = [0u64; 2];
                for i in 0..count as u16 {
                    let owner = [7 + i as u8; 32];
                    m.claim_seat(i, &owner).unwrap();
                    m.credit(side as u8, i, 1, &owner, 200, v).unwrap();
                    v[side] += 200;
                    m.place(bid, i, 1, &owner, 100, q, q).unwrap();
                }
                let fill = 100 * count as u64;
                let (_, f, ids) = m
                    .execute(bid, fill, if bid { fill } else { fill + fill / 100 }, v)
                    .unwrap();
                assert_eq!(ids, vec![1]);
                v = f;
                for i in (0..count as u16).rev() {
                    let owner = [7 + i as u8; 32];
                    let e = m.epoch(0);
                    let row = m.row(e, usize::from(i));
                    let spent = get_u64(m.data, row + 56);
                    let payout = get_u64(m.data, row + 64);
                    let before = m.data.to_vec();
                    assert_eq!(
                        m.claim(1, i, 1, &[99; 32], v),
                        Err(StateError::InvalidOwner)
                    );
                    assert_eq!(m.claim(1, i, 2, &owner, v), Err(StateError::InvalidOwner));
                    let mut low = v;
                    low[asset] -= 1;
                    assert_eq!(m.claim(1, i, 1, &owner, low), Err(StateError::Unauthorized));
                    let mut low = v;
                    low[side] -= 1;
                    assert_eq!(m.claim(1, i, 1, &owner, low), Err(StateError::Unauthorized));
                    assert_eq!(m.data, &before[..]);
                    let mut expected = before;
                    for (off, n) in [
                        (192 + asset * 8, payout),
                        (272 + side * 8, spent),
                        (m.pending_offset(usize::from(i), side), spent),
                    ] {
                        let next = get_u64(&expected, off) - n;
                        put_u64(&mut expected, off, next);
                    }
                    let bits = get_u64(&expected, e + 48) | (1u64 << i);
                    put_u64(&mut expected, e + 48, bits);
                    v[asset] -= payout;
                    let mut pre = v;
                    pre[asset] += payout;
                    assert_eq!(
                        m.claim(1, i, 1, &owner, pre).unwrap(),
                        (asset as u8, payout, v)
                    );
                    assert_eq!(m.data, &expected[..]);
                    assert_eq!(m.validate_journal(), m.validate_journal_sized::<0>());
                    assert_eq!(m.claim(1, i, 1, &owner, v), Err(StateError::InvalidOwner));
                    assert_eq!(m.data, &expected[..]);
                }
            }
        }
    }

    #[test]
    fn journal_slice_scan_rejects_corrupted_empty_slots_and_rows() {
        let q = hybrid_engine::Q64;
        let mut b = vec![0; hot_lazy_bytes(2).unwrap()];
        initialize_lazy_market(
            &mut b,
            2,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
        )
        .unwrap();
        let mut m = HotLazyMarket::load(&mut b, &[1; 32]).unwrap();
        m.claim_seat(0, &[7; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 100, [0, 0]).unwrap();
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let (_, f, ids) = m.execute(false, 100, 101, [100, 0]).unwrap();
        assert_eq!(ids, vec![1]);
        let empty = m.epoch(1);
        let end = empty + HOT_LAZY_EPOCH_HEADER + 2 * HOT_LAZY_ROW;
        let row = m.row(m.epoch(0), 1);
        for off in (empty + 8..end).chain(row..row + HOT_LAZY_ROW) {
            m.data[off] = 1;
            assert!(m.validate_journal().is_err(), "offset={off}");
            m.data[off] = 0;
        }
        assert_eq!(m.validate_journal().unwrap(), 14);
        assert_eq!(m.claim(1, 0, 1, &[7; 32], f).unwrap(), (1, 100, [0, 1]));
        assert_eq!(m.validate_journal().unwrap(), 15);
    }

    #[test]
    fn journal_reusable_mask_matches_authenticated_empty_and_claimed_slots() {
        let mut b = vec![0; hot_lazy_bytes(1).unwrap()];
        initialize_lazy_market(
            &mut b,
            1,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
        )
        .unwrap();
        let mut m = HotLazyMarket::load(&mut b, &[1; 32]).unwrap();
        assert_eq!(m.validate_journal().unwrap(), 15);
        let last = m.epoch(3) + HOT_LAZY_EPOCH_HEADER + HOT_LAZY_ROW - 1;
        m.data[last] = 1;
        assert!(m.validate_journal().is_err());
        m.data[last] = 0;
        m.claim_seat(0, &[7; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 100, [0, 0]).unwrap();
        let q = hybrid_engine::Q64;
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let (_, f, ids) = m.execute(false, 100, 101, [100, 0]).unwrap();
        assert_eq!(ids, vec![1]);
        assert_eq!(m.validate_journal().unwrap(), 14);
        m.claim(1, 0, 1, &[7; 32], f).unwrap();
        assert_eq!(m.validate_journal().unwrap(), 15);
    }
    #[test]
    fn mixed_route_atomic_price_priority_both_directions() {
        use hybrid_engine::range_position::RangePosition;
        for buy in [true, false] {
            let q = hybrid_engine::Q64;
            let mut b = vec![0; hot_passive_bytes(2).unwrap()];
            initialize_passive_market(
                &mut b,
                2,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
                q,
            )
            .unwrap();
            let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
            let mut v = [0u64; 2];
            for i in 0..2 {
                m.claim_seat(i, &[7 + i as u8; 32]).unwrap();
                for a in 0..2 {
                    m.credit(a, i, 1, &[7 + i as u8; 32], 2000, v).unwrap();
                    v[a as usize] += 2000;
                }
                m.open_range(
                    i,
                    1,
                    &[7 + i as u8; 32],
                    RangePosition {
                        lower_sqrt_price_x64: q / 2,
                        upper_sqrt_price_x64: 2 * q,
                        liquidity: 1000,
                    },
                    v,
                )
                .unwrap();
            }
            // One eligible at spot, another outside the passive leg's
            // reachable price, which must remain untouched.
            m.place(!buy, 0, 1, &[7; 32], 100, q, q).unwrap();
            let (price, sqrt) = if buy { (4 * q, 2 * q) } else { (q / 4, q / 2) };
            m.place(!buy, 1, 1, &[8; 32], 100, price, sqrt).unwrap();
            let active = HotMixedLeg::Active { base: 100 };
            let passive = HotMixedLeg::Passive { gross: 101 };
            let before = m.data.to_vec();
            assert!(m
                .execute_mixed(buy, &[passive, active], 1000, 1, v)
                .is_err());
            assert!(m
                .execute_mixed(
                    buy,
                    &[HotMixedLeg::Active { base: 101 }, passive],
                    1000,
                    1,
                    v
                )
                .is_err());
            assert!(m
                .execute_mixed(buy, &[active, passive], 1000, u64::MAX, v)
                .is_err());
            assert!(m.execute_mixed(buy, &[active, passive], 100, 1, v).is_err());
            assert_eq!(m.data, &before[..]);
            let result = m.execute_mixed(buy, &[active, passive], 202, 1, v).unwrap();
            assert_eq!(result.epochs, vec![1]);
            assert_eq!(result.input, if buy { 202 } else { 201 });
            assert_eq!(result.output, 194);
            let input = usize::from(buy);
            let output = 1 - input;
            v[input] += result.input;
            v[output] -= result.output;
            assert_eq!(v, result.floors);
            assert_eq!(m.active_edge(buy).unwrap(), (Some(price), 0));
            let (asset, payout, floors) = m.claim(1, 0, 1, &[7; 32], v).unwrap();
            assert_eq!(asset as usize, input);
            assert_eq!(payout, if buy { 100 } else { 99 });
            v[input] -= payout;
            assert_eq!(v, floors);
        }
    }

    #[test]
    fn eight_seat_four_leg_mixed_route_matches_serial_and_rolls_back() {
        use hybrid_engine::range_position::RangePosition;
        for buy in [true, false] {
            let q = hybrid_engine::Q64;
            let mut bytes = vec![0; hot_passive_bytes(8).unwrap()];
            initialize_passive_market(
                &mut bytes,
                8,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
                q,
            )
            .unwrap();
            let mut market = HotPassiveMarket::load(&mut bytes, &[1; 32]).unwrap();
            let mut vaults = [0u64; 2];
            for i in 0..8 {
                let owner = [7 + i as u8; 32];
                market.claim_seat(i, &owner).unwrap();
                for a in 0..2 {
                    market.credit(a, i, 1, &owner, 2000, vaults).unwrap();
                    vaults[a as usize] += 2000;
                }
                market
                    .open_range(
                        i,
                        1,
                        &owner,
                        RangePosition {
                            lower_sqrt_price_x64: q / 2,
                            upper_sqrt_price_x64: 2 * q,
                            liquidity: 1000,
                        },
                        vaults,
                    )
                    .unwrap();
            }
            market.place(!buy, 0, 1, &[7; 32], 100, q, q).unwrap();
            let legs = [
                HotMixedLeg::Active { base: 100 },
                HotMixedLeg::Passive { gross: 101 },
                HotMixedLeg::Passive { gross: 101 },
                HotMixedLeg::Passive { gross: 101 },
            ];
            let before = market.data.to_vec();
            assert!(market
                .execute_mixed(buy, &legs, 1000, u64::MAX, vaults)
                .is_err());
            assert_eq!(market.data, &before[..]);

            let mut serial_bytes = before.clone();
            let mut serial = HotPassiveMarket::load(&mut serial_bytes, &[1; 32]).unwrap();
            let input = usize::from(buy);
            let output = 1 - input;
            let (quote, _, ids) = serial
                .execute_active(!buy, 100, if buy { u64::MAX } else { 1 }, vaults)
                .unwrap();
            let (mut spent, mut received) = if buy { (quote, 100) } else { (100, quote) };
            let mut projected = vaults;
            projected[input] += spent;
            projected[output] -= received;
            for _ in 0..3 {
                let (priced, _) = serial.swap_passive(buy, 101, 1, projected).unwrap();
                projected[input] += 101;
                projected[output] -= priced.output;
                spent += 101;
                received += priced.output;
            }
            let result = market
                .execute_mixed(buy, &legs, spent, received, vaults)
                .unwrap();
            assert_eq!(
                (result.input, result.output, result.epochs),
                (spent, received, ids)
            );
            assert_eq!(market.data, &serial_bytes[..]);
            assert_eq!(result.floors, projected);
            HotPassiveMarket::load(market.data, &[1; 32]).unwrap();
        }
    }

    #[test]
    fn passive_reconciled_slot_mask_never_reuses_pending_epoch() {
        let q = hybrid_engine::Q64;
        let mut b = vec![0; hot_passive_bytes(1).unwrap()];
        initialize_passive_market(
            &mut b,
            1,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
        assert_eq!(m.reusable, Some(15));
        m.claim_seat(0, &[7; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 500, [0, 0]).unwrap();
        let mut v = [500u64, 0];
        for id in 1..=4 {
            m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
            let (_, f, ids) = m.execute_active(false, 100, 101, v).unwrap();
            assert_eq!(ids, vec![id]);
            assert_eq!(m.reusable, None);
            v = f;
        }
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let before = m.data.to_vec();
        assert!(m.execute_active(false, 100, 101, v).is_err());
        assert_eq!(m.data, &before[..]);
        let (_, _, f) = m.claim(1, 0, 1, &[7; 32], v).unwrap();
        let (_, f, ids) = m.execute_active(false, 100, 101, f).unwrap();
        assert_eq!(ids, vec![5]);
        let before = m.data.to_vec();
        assert!(m.claim(1, 0, 1, &[7; 32], f).is_err());
        assert_eq!(m.data, &before[..]);
        HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
        // Fresh load must reject corrupted pending reserves.
        put_u64(&mut b, 200, 0);
        assert!(HotPassiveMarket::load(&mut b, &[1; 32]).is_err());
    }

    #[test]
    fn empty_passive_suffix_fast_path_matches_full_scan() {
        for count in [1usize, 2, 8, 16] {
            let mut b = vec![0; hot_passive_bytes(count).unwrap()];
            initialize_passive_market(
                &mut b,
                count,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
                hybrid_engine::Q64,
            )
            .unwrap();
            let m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
            assert!(m.validate_pool().is_ok());
            for off in (m.prefix..m.data.len()).chain(256..272) {
                let original = m.data[off];
                m.data[off] ^= 1;
                assert_eq!(
                    m.validate_pool().is_ok(),
                    m.scan_pool(|_, _| {}).is_ok(),
                    "count={count} off={off}"
                );
                m.data[off] = original;
            }
        }
    }

    #[test]
    fn passive_validation_only_scan_matches_materialized_decode() {
        use hybrid_engine::range_position::RangePosition;
        let q = hybrid_engine::Q64;
        let mut b = vec![0; hot_passive_bytes(2).unwrap()];
        initialize_passive_market(
            &mut b,
            2,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
        assert_eq!(
            m.scan_pool(|_, _| {}).unwrap(),
            m.decode_pool().unwrap().0.pool
        );
        m.claim_seat(0, &[7; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 2000, [0, 0]).unwrap();
        m.credit(1, 0, 1, &[7; 32], 2000, [2000, 0]).unwrap();
        m.open_range(
            0,
            1,
            &[7; 32],
            RangePosition {
                lower_sqrt_price_x64: q / 2,
                upper_sqrt_price_x64: 2 * q,
                liquidity: 1000,
            },
            [2000, 2000],
        )
        .unwrap();
        assert_eq!(
            m.scan_pool(|_, _| {}).unwrap(),
            m.decode_pool().unwrap().0.pool
        );
        let empty = m.row(1);
        let live = m.row(0);
        for off in [
            256,
            264,
            live,
            live + 16,
            live + 48,
            empty + 79,
            HEADER + 32,
        ] {
            let old = m.data[off];
            // Some mutations to price may still describe a valid range;
            // require exact parity rather than blanket rejection.
            m.data[off] ^= 1;
            assert_eq!(m.validate_pool().is_ok(), m.decode_pool().is_ok());
            m.data[off] = old;
        }
        assert!(m.validate_pool().is_ok());
    }

    #[test]
    fn passive_order_mutation_matches_full_scans_with_live_epoch_and_range() {
        use hybrid_engine::range_position::RangePosition;
        let q = hybrid_engine::Q64;
        for bid in [false, true] {
            let mut b = vec![0; hot_passive_bytes(2).unwrap()];
            initialize_passive_market(
                &mut b,
                2,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
                q,
            )
            .unwrap();
            let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
            m.claim_seat(0, &[7; 32]).unwrap();
            m.claim_seat(1, &[8; 32]).unwrap();
            m.credit(0, 0, 1, &[7; 32], 2000, [0, 0]).unwrap();
            m.credit(1, 0, 1, &[7; 32], 2000, [2000, 0]).unwrap();
            m.credit(bid as u8, 1, 1, &[8; 32], 500, [2000, 2000])
                .unwrap();
            let mut v = [2000u64, 2000];
            v[usize::from(bid)] += 500;
            m.open_range(
                0,
                1,
                &[7; 32],
                RangePosition {
                    lower_sqrt_price_x64: q / 2,
                    upper_sqrt_price_x64: 2 * q,
                    liquidity: 1000,
                },
                v,
            )
            .unwrap();
            m.place(bid, 1, 1, &[8; 32], 100, q, q).unwrap();
            let (_, f, ids) = m
                .execute_active(bid, 100, if bid { 100 } else { 101 }, v)
                .unwrap();
            assert_eq!(ids, vec![1]);
            v = f;
            assert_eq!(m.reusable, None);
            // Compare the new private proof-reusing route against the
            // previous fully rescanned ordinary route from identical bytes.
            let mut expected = m.data.to_vec();
            let mut old = HotPassiveMarket::load(&mut expected, &[1; 32]).unwrap();
            let seq = get_u64(m.data, 288);
            assert_eq!(
                m.place(bid, 1, 1, &[8; 32], 50, q, q),
                old.ordinary(|l| l.place(bid, 1, 1, &[8; 32], 50, q, q))
            );
            assert_eq!(m.data, old.data);
            let before = m.data.to_vec();
            assert_eq!(
                m.cancel(bid, 1, 2, &[8; 32], seq),
                old.ordinary(|l| l.cancel(bid, 1, 2, &[8; 32], seq))
            );
            assert_eq!(m.data, &before[..]);
            assert_eq!(
                m.cancel(bid, 1, 1, &[8; 32], seq),
                old.ordinary(|l| l.cancel(bid, 1, 1, &[8; 32], seq))
            );
            assert_eq!(m.data, old.data);
            assert_eq!(
                m.claim(1, 1, 1, &[8; 32], v),
                old.claim(1, 1, 1, &[8; 32], v)
            );
            assert_eq!(m.data, old.data);
            HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
        }
    }

    #[test]
    fn passive_collateral_mutation_matches_full_scans_with_live_epoch_and_range() {
        use hybrid_engine::range_position::RangePosition;
        let q = hybrid_engine::Q64;
        for bid in [false, true] {
            let mut b = vec![0; hot_passive_bytes(2).unwrap()];
            initialize_passive_market(
                &mut b,
                2,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
                q,
            )
            .unwrap();
            let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
            m.claim_seat(0, &[7; 32]).unwrap();
            m.claim_seat(1, &[8; 32]).unwrap();
            m.credit(0, 0, 1, &[7; 32], 2000, [0, 0]).unwrap();
            m.credit(1, 0, 1, &[7; 32], 2000, [2000, 0]).unwrap();
            let side = usize::from(bid);
            m.credit(side as u8, 1, 1, &[8; 32], 500, [2000, 2000])
                .unwrap();
            let mut v = [2000u64, 2000];
            v[side] += 500;
            m.open_range(
                0,
                1,
                &[7; 32],
                RangePosition {
                    lower_sqrt_price_x64: q / 2,
                    upper_sqrt_price_x64: 2 * q,
                    liquidity: 1000,
                },
                v,
            )
            .unwrap();
            m.place(bid, 1, 1, &[8; 32], 100, q, q).unwrap();
            let (_, f, ids) = m
                .execute_active(bid, 100, if bid { 100 } else { 101 }, v)
                .unwrap();
            assert_eq!(ids, vec![1]);
            v = f;
            assert_eq!(m.reusable, None);
            let mut expected = m.data.to_vec();
            let mut old = HotPassiveMarket::load(&mut expected, &[1; 32]).unwrap();
            let prefix = m.prefix;
            let liabilities = m.data[192..208].to_vec();
            let tail = m.data[HEADER + 2 * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER)..].to_vec();
            for asset in 0..2u8 {
                let before = m.data.to_vec();
                let mut low = v;
                low[1 - usize::from(asset)] -= 1;
                let fail = m.credit(asset, 1, 1, &[8; 32], 25, low);
                assert!(fail.is_err());
                assert_eq!(
                    fail,
                    old.ordinary(|l| l.credit(asset, 1, 1, &[8; 32], 25, low))
                );
                assert_eq!(
                    m.credit(asset, 1, 1, &[8; 32], u64::MAX, v),
                    old.ordinary(|l| l.credit(asset, 1, 1, &[8; 32], u64::MAX, v))
                );
                assert_eq!(
                    m.debit(asset, 1, 2, &[8; 32], 1, v),
                    old.ordinary(|l| l.debit(asset, 1, 2, &[8; 32], 1, v))
                );
                assert_eq!(m.data, &before[..]);
                let credited = m.credit(asset, 1, 1, &[8; 32], 25, v);
                assert_eq!(
                    credited,
                    old.ordinary(|l| l.credit(asset, 1, 1, &[8; 32], 25, v))
                );
                v[usize::from(asset)] += 25;
                assert_eq!(credited.unwrap(), v);
                assert_eq!(m.data, old.data);
                let before = m.data.to_vec();
                let mut low = v;
                low[1 - usize::from(asset)] -= 1;
                let fail = m.debit(asset, 1, 1, &[8; 32], 15, low);
                assert!(fail.is_err());
                assert_eq!(
                    fail,
                    old.ordinary(|l| l.debit(asset, 1, 1, &[8; 32], 15, low))
                );
                assert_eq!(m.data, &before[..]);
                let debited = m.debit(asset, 1, 1, &[8; 32], 15, v);
                assert_eq!(
                    debited,
                    old.ordinary(|l| l.debit(asset, 1, 1, &[8; 32], 15, v))
                );
                v[usize::from(asset)] -= 15;
                assert_eq!(debited.unwrap().floor_after, v);
                assert_eq!(m.data, old.data);
            }
            assert_eq!(&m.data[192..208], &liabilities[..]);
            assert_eq!(
                &m.data[HEADER + 2 * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER)..],
                &tail[..]
            );
            assert_eq!(m.prefix, prefix);
            assert_eq!(
                m.claim(1, 1, 1, &[8; 32], v),
                old.claim(1, 1, 1, &[8; 32], v)
            );
            assert_eq!(m.data, old.data);
            HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
        }
    }

    #[test]
    fn passive_prefix_direct_borrow_preserves_layout_and_suffix() {
        use hybrid_engine::range_position::RangePosition;
        let q = hybrid_engine::Q64;
        let mut b = vec![0; hot_passive_bytes(2).unwrap()];
        initialize_passive_market(
            &mut b,
            2,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
        m.claim_seat(0, &[7; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 2000, [0, 0]).unwrap();
        m.credit(1, 0, 1, &[7; 32], 2000, [2000, 0]).unwrap();
        let mut v = [2000u64, 2000];
        m.open_range(
            0,
            1,
            &[7; 32],
            RangePosition {
                lower_sqrt_price_x64: q / 2,
                upper_sqrt_price_x64: 2 * q,
                liquidity: 1000,
            },
            v,
        )
        .unwrap();
        let suffix = m.data[m.prefix..].to_vec();
        let liabilities = m.data[256..272].to_vec();
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let before = m.data.to_vec();
        assert!(m.execute_active(false, 100, 100, v).is_err());
        assert_eq!(m.data, &before[..]);
        let (_, floors, ids) = m.execute_active(false, 100, 101, v).unwrap();
        v = [1900, 2101];
        assert_eq!(floors, v);
        let before = m.data.to_vec();
        assert!(m.claim(ids[0], 0, 1, &[8; 32], v).is_err());
        assert_eq!(m.data, &before[..]);
        assert_eq!(
            m.claim(ids[0], 0, 1, &[7; 32], v).unwrap(),
            (1, 100, [1900, 2001])
        );
        assert_eq!(m.data[296], 6);
        assert_eq!(&m.data[m.prefix..], &suffix[..]);
        assert_eq!(&m.data[256..272], &liabilities[..]);
        HotPassiveMarket::load(m.data, &[1; 32]).unwrap();
    }

    #[test]
    fn integrated_passive_ranges_and_lazy_liabilities_share_vaults() {
        use hybrid_engine::range_position::RangePosition;
        let mut b = vec![0; hot_passive_bytes(2).unwrap()];
        let q = hybrid_engine::Q64;
        initialize_passive_market(
            &mut b,
            2,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        let mut m = HotPassiveMarket::load(&mut b, &[1; 32]).unwrap();
        for i in 0..2 {
            m.claim_seat(i, &[7 + i as u8; 32]).unwrap();
        }
        let mut v = [0u64; 2];
        for i in 0..2 {
            for a in 0..2 {
                m.credit(a, i, 1, &[7 + i as u8; 32], 2000, v).unwrap();
                v[a as usize] += 2000;
            }
        }
        let range = RangePosition {
            lower_sqrt_price_x64: q / 2,
            upper_sqrt_price_x64: 2 * q,
            liquidity: 1000,
        };
        for i in 0..2 {
            assert_eq!(
                m.open_range(i, 1, &[7 + i as u8; 32], range, v).unwrap(),
                [500, 500]
            );
        }
        assert_eq!(HotPassiveMarket::floors(m.data).unwrap(), v);
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let before = m.data.to_vec();
        assert!(m.swap_passive(true, 101, 1, v).is_err()); // cannot bypass active ASK
        assert_eq!(m.data, &before[..]);
        let (quote, floors, ids) = m.execute_active(false, 100, 101, v).unwrap();
        assert_eq!((quote, ids), (101, vec![1]));
        v = [v[0] - 100, v[1] + 101];
        assert_eq!(v, floors);
        let before = m.data.to_vec();
        assert!(m.swap_passive(true, 101, u64::MAX, v).is_err());
        assert!(m.redeem(0, 1, &[8; 32], v).is_err());
        assert!(m.swap_passive(true, 101, 1, [v[0] - 1, v[1]]).is_err());
        assert_eq!(m.data, &before[..]);
        let (buy, f) = m.swap_passive(true, 101, 1, v).unwrap();
        assert_eq!(buy.fee, 2);
        v = [v[0] - buy.output, v[1] + 101];
        assert_eq!(v, f);
        let (sell, f) = m.swap_passive(false, 101, 1, v).unwrap();
        assert_eq!(sell.fee, 2);
        v = [v[0] + 101, v[1] - sell.output];
        assert_eq!(v, f);
        assert_eq!(get_u64(m.data, 200), 100); // active claim untouched
        let mut redeemed = [0u64; 2];
        let owed = [get_u64(m.data, 256), get_u64(m.data, 264)];
        for i in 0..2 {
            let p = m.redeem(i, 1, &[7 + i as u8; 32], v).unwrap();
            for a in 0..2 {
                redeemed[a] += p[a];
            }
        }
        assert_eq!(redeemed, owed);
        assert_eq!([get_u64(m.data, 256), get_u64(m.data, 264)], [0, 0]);
        let (asset, payout, f) = m.claim(1, 0, 1, &[7; 32], v).unwrap();
        assert_eq!((asset, payout), (1, 100));
        v[1] -= 100;
        assert_eq!(v, f);
        assert_eq!(get_u64(m.data, 216), 1); // active protocol fee retained
    }

    use super::*;
    #[test]
    fn persistent_lazy_epochs_interleaved_claims_and_reuse() {
        let mut bytes = vec![0; hot_lazy_bytes(2).unwrap()];
        initialize_lazy_market(
            &mut bytes,
            2,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
        )
        .unwrap();
        let mut m = HotLazyMarket::load(&mut bytes, &[1; 32]).unwrap();
        let q = hybrid_engine::Q64;
        m.claim_seat(0, &[7; 32]).unwrap();
        m.claim_seat(1, &[8; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 150, [0, 0]).unwrap();
        m.credit(0, 1, 1, &[8; 32], 50, [150, 0]).unwrap();
        m.credit(1, 0, 1, &[7; 32], 300, [200, 0]).unwrap();
        m.credit(1, 1, 1, &[8; 32], 200, [200, 300]).unwrap();
        for (bid, i, qty, p, sqrt) in [
            (true, 0, 100, q, q),
            (true, 0, 50, 4 * q, 2 * q),
            (true, 1, 50, 4 * q, 2 * q),
            (false, 0, 100, 16 * q, 4 * q),
            (false, 0, 50, 9 * q, 3 * q),
            (false, 1, 50, 9 * q, 3 * q),
        ] {
            m.place(bid, i, 1, &[7 + i as u8; 32], qty, p, sqrt)
                .unwrap();
        }
        assert_eq!(
            m.execute(false, 150, 1717, [200, 500]).unwrap(),
            (1717, [50, 2217], vec![1, 2])
        );
        assert_eq!(
            m.execute(true, 150, 450, [50, 2217]).unwrap(),
            (450, [200, 1767], vec![3, 4])
        );
        // A corrupted global or per-seat reserve must reject before
        // touching the bitmap or any other field.
        for off in [
            192,
            200,
            272,
            280,
            m.pending_offset(0, 0),
            m.pending_offset(1, 1),
        ] {
            let old = get_u64(m.data, off);
            put_u64(m.data, off, old.checked_add(1).unwrap());
            let corrupt = m.data.to_vec();
            assert!(m.claim(1, 0, 1, &[7; 32], [200, 1767]).is_err());
            assert_eq!(m.data, &corrupt[..]);
            put_u64(m.data, off, old);
        }
        let before = m.data.to_vec();
        assert!(m.execute(false, 1, 100, [200, 1767]).is_err()); // all slots occupied
        assert!(m.debit(1, 0, 1, &[7; 32], 1, [200, 1767]).is_err()); // reserved proceeds
        assert!(m.claim(1, 0, 1, &[8; 32], [200, 1767]).is_err());
        assert!(m.claim(1, 0, 1, &[7; 32], [199, 1767]).is_err()); // other vault below floor
        assert_eq!(m.data, &before[..]);
        // Cancel remaining resting orders while historical claims persist.
        m.cancel(false, 0, 1, &[7; 32], 4).unwrap();
        m.cancel(true, 0, 1, &[7; 32], 1).unwrap();
        let mut v = [200u64, 1767];
        for (id, i, asset, payout) in [
            (4, 0, 0, 50),
            (2, 0, 1, 800),
            (3, 1, 0, 49),
            (1, 1, 1, 450),
            (3, 0, 0, 50),
            (1, 0, 1, 450),
        ] {
            let owner = [7 + i as u8; 32];
            // Independent byte oracle: only the three exact reserve
            // counters and the claimed bitmap may differ.
            let e = (0..HOT_LAZY_EPOCHS)
                .map(|s| m.epoch(s))
                .find(|e| get_u64(m.data, *e) == id)
                .unwrap();
            let r = m.row(e, usize::from(i));
            let side = usize::from(m.data[e + 8]);
            let spent = get_u64(m.data, r + 56);
            let mut expected = m.data.to_vec();
            for (off, n) in [
                (192 + usize::from(asset) * 8, payout),
                (272 + side * 8, spent),
                (m.pending_offset(usize::from(i), side), spent),
            ] {
                let after = get_u64(&expected, off) - n;
                put_u64(&mut expected, off, after);
            }
            let bits = get_u64(&expected, e + 48) | (1u64 << i);
            put_u64(&mut expected, e + 48, bits);
            let (a, p, f) = m.claim(id, i, 1, &owner, v).unwrap();
            assert_eq!(m.data, &expected[..]);
            m.validate_journal().unwrap();
            assert_eq!((a, p), (asset, payout));
            v[a as usize] -= p;
            assert_eq!(v, f);
            let before = m.data.to_vec();
            assert!(m.claim(id, i, 1, &owner, v).is_err());
            assert_eq!(m.data, &before[..]);
        }
        assert_eq!(v, [51, 67]); // released all credits; resting refunds + fees
        assert_eq!(get_u64(m.data, 272), 0);
        assert_eq!(get_u64(m.data, 280), 0);
        m.place(false, 0, 1, &[7; 32], 50, 9 * q, 3 * q).unwrap();
        let (_, floors, ids) = m.execute(false, 50, 454, v).unwrap();
        assert_eq!(ids, vec![5]);
        assert_eq!(floors, [1, 521]);
        assert!(m.claim(1, 0, 1, &[7; 32], floors).is_err()); // recycled slot, old epoch
        assert_eq!(
            m.claim(5, 0, 1, &[7; 32], floors).unwrap(),
            (1, 450, [1, 71])
        );
    }

    fn fixture() -> Vec<u8> {
        let mut b = vec![0; HEADER + 2 * SEAT];
        b[..8].copy_from_slice(&MAGIC);
        b[8] = 2;
        b[12..14].copy_from_slice(&2u16.to_le_bytes());
        b[16..48].fill(1);
        for (i, v) in [(48, 2), (80, 3), (112, 4), (144, 5), (224, 6)] {
            b[i..i + 32].fill(v);
        }
        for (i, v) in [
            (176, 20),
            (184, 100),
            (192, 7),
            (200, 11),
            (208, 2),
            (216, 3),
            (256, 5),
            (264, 9),
            (272, 13),
            (280, 17),
        ] {
            put_u64(&mut b, i, v);
        }
        b[HEADER..HEADER + 32].fill(7);
        put_u64(&mut b, HEADER + 32, 1);
        put_u64(&mut b, HEADER + 40, 20);
        put_u64(&mut b, HEADER + 56, 100);
        b[HEADER + SEAT..HEADER + SEAT + 32].fill(8);
        put_u64(&mut b, HEADER + SEAT + 32, 2);
        b
    }
    #[test]
    fn signed_layout_init_claim_credit_and_replay() {
        let mut b = vec![0; HEADER + 2 * SEAT];
        let keys = [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]];
        initialize(&mut b, keys, 254, [6, 9]).unwrap();
        let before = b.clone();
        assert!(initialize(&mut b, keys, 254, [6, 9]).is_err());
        assert_eq!(b, before);
        let mut market = HotMarket::load(&mut b, &[1; 32]).unwrap();
        market.claim_seat(0, &[7; 32]).unwrap();
        assert!(market.claim_seat(1, &[7; 32]).is_err());
        assert!(market.claim_seat(0, &[8; 32]).is_err());
        market.claim_seat(1, &[8; 32]).unwrap();
        assert!(market.credit(1, 0, 2, &[7; 32], 100, [0, 0]).is_err());
        assert_eq!(market.credit(1, 0, 1, &[7; 32], 100, [0, 0]), Ok([0, 100]));
        assert_eq!(
            market
                .debit(1, 0, 1, &[7; 32], 100, [0, 100])
                .unwrap()
                .floor_after,
            [0, 0]
        );
    }
    #[test]
    fn fast_prefix_matches_original_exactly() {
        use super::super::lazy_pro_rata::allocate_ask;
        let mut rng = 0x97e5c10fda31b429u64;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        for len in 1..=32 {
            for trial in 0..256 {
                let weights: Vec<u64> = (0..len)
                    .map(|_| {
                        if trial % 2 == 0 {
                            1 + next() % 1000000
                        } else {
                            1 + next() / (len as u64 + 1)
                        }
                    })
                    .collect();
                let total = weights.iter().sum::<u64>();
                let fill = if trial % 3 == 0 {
                    total
                } else {
                    1 + next() % total
                };
                let proceeds = if trial % 2 == 0 {
                    1 + next() % 1000000000
                } else {
                    next().max(1)
                };
                let fee = next();
                assert_eq!(
                    allocate_ask_fast(&weights, fill, proceeds, fee),
                    allocate_ask(&weights, fill, proceeds, fee)
                );
            }
        }
        for (w, f, p, q) in [
            (vec![], 1, 1, 0),
            (vec![0], 1, 1, 0),
            (vec![1], 2, 1, 0),
            (vec![1], 0, 1, 0),
            (vec![1], 1, 0, 0),
            (vec![u64::MAX, 1], 1, 1, 0),
            (vec![u64::MAX], u64::MAX, u64::MAX, u64::MAX),
            (vec![u64::MAX - 1, 1], u64::MAX, u64::MAX, u64::MAX),
            (vec![1; 33], 1, 1, 0),
        ] {
            assert_eq!(allocate_ask_fast(&w, f, p, q), allocate_ask(&w, f, p, q));
        }
    }
    #[test]
    fn two_sided_bid_credit_partial_cancel_and_ask_coexistence() {
        let mut b = vec![0; HEADER + 2 * (SEAT + 2 * ORDER)];
        initialize_two_sided(
            &mut b,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
        )
        .unwrap();
        let mut m = HotMarket::load(&mut b, &[1; 32]).unwrap();
        m.claim_seat(0, &[7; 32]).unwrap();
        m.claim_seat(1, &[8; 32]).unwrap();
        m.credit(1, 0, 1, &[7; 32], 100, [0, 0]).unwrap();
        m.credit(1, 1, 1, &[8; 32], 200, [0, 100]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 20, [0, 300]).unwrap();
        let q = hybrid_engine::Q64;
        m.place_bid(0, 1, &[7; 32], 100, q, q).unwrap();
        m.place_bid(1, 1, &[8; 32], 200, q, q).unwrap();
        assert!(m.place_ask(0, 1, &[7; 32], 20, q, q).is_err());
        m.place_ask(0, 1, &[7; 32], 20, 4 * q, 2 * q).unwrap();
        assert!(m.execute_bid(150, 151, [20, 300]).is_err());
        assert_eq!(m.execute_bid(150, 150, [20, 300]), Ok((150, [170, 150])));
        assert_eq!(get_u64(m.data, HEADER + 40), 50);
        assert_eq!(get_u64(m.data, HEADER + SEAT + 40), 99);
        assert_eq!(get_u64(m.data, HEADER + 64), 50);
        assert_eq!(get_u64(m.data, HEADER + SEAT + 64), 100);
        assert_eq!(get_u64(m.data, 208), 1);
        assert_eq!(get_u64(m.data, HEADER + 48), 20);
        m.cancel_bid(0, 1, &[7; 32], 1).unwrap();
        assert_eq!(get_u64(m.data, HEADER + 56), 50);
        assert_eq!(get_u64(m.data, HEADER + 64), 0);
        assert_eq!(m.execute_bid(100, 100, [170, 150]), Ok((100, [270, 50])));
        assert_eq!(get_u64(m.data, HEADER + SEAT + 40), 198);
        assert_eq!(get_u64(m.data, 208), 2);
    }
    #[test]
    fn multi_price_ask_and_bid_priority_limits_and_atomicity() {
        for bid in [false, true] {
            let mut b = vec![0; HEADER + 3 * (SEAT + 2 * ORDER)];
            initialize_multi_price(
                &mut b,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
            )
            .unwrap();
            let mut m = HotMarket::load(&mut b, &[1; 32]).unwrap();
            let q = hybrid_engine::Q64;
            // Seat 0 is worse-priced and older. Seats 2 then 1 are the
            // best tick in sequence order, irrespective of seat index.
            let (best, worse, bs, ws) = if bid {
                (4 * q, q, 2 * q, q)
            } else {
                (q, 4 * q, q, 2 * q)
            };
            let mut vaults = [0u64; 2];
            for i in 0..3u16 {
                let owner = [7 + i as u8; 32];
                m.claim_seat(i, &owner).unwrap();
                let qty = if i == 0 { 100 } else { 50 };
                let price = if i == 0 { worse } else { best };
                let asset = usize::from(bid);
                let deposit = if bid {
                    hybrid_engine::quote_for_base_at_price(qty, price).unwrap()
                } else {
                    qty
                };
                m.credit(asset as u8, i, 1, &owner, deposit, vaults)
                    .unwrap();
                vaults[asset] += deposit;
            }
            for i in [0u16, 2, 1] {
                let owner = [7 + i as u8; 32];
                let (qty, price, sqrt) = if i == 0 {
                    (100, worse, ws)
                } else {
                    (50, best, bs)
                };
                if bid {
                    m.place_bid(i, 1, &owner, qty, price, sqrt).unwrap();
                } else {
                    m.place_ask(i, 1, &owner, qty, price, sqrt).unwrap();
                }
            }
            let before = m.data.to_vec();
            let bad_limit = if bid { 451 } else { 302 };
            let invalid = if bid {
                m.execute_bid(150, bad_limit, vaults)
            } else {
                m.execute_ask(150, bad_limit, vaults)
            };
            assert!(invalid.is_err());
            assert_eq!(m.data, &before[..]);
            let invalid = if bid {
                m.execute_bid(201, 1, vaults)
            } else {
                m.execute_ask(201, u64::MAX, vaults)
            };
            assert!(invalid.is_err());
            assert_eq!(m.data, &before[..]);
            let valid = if bid {
                m.execute_bid(150, 450, vaults)
            } else {
                m.execute_ask(150, 303, vaults)
            };
            assert_eq!(
                valid,
                if bid {
                    Ok((450, [150, 50]))
                } else {
                    Ok((303, [50, 303]))
                }
            );
            let offset = |m: &HotMarket<'_>, i| if bid { m.bid_order(i) } else { m.order(i) };
            assert_eq!(get_u64(m.data, offset(&m, 0) + 32), 50);
            assert_eq!(get_u64(m.data, offset(&m, 1) + 32), 0);
            assert_eq!(get_u64(m.data, offset(&m, 2) + 32), 0);
            assert_eq!(
                get_u64(m.data, if bid { 208 } else { 216 }),
                if bid { 1 } else { 3 }
            );
            if bid {
                assert_eq!(get_u64(m.data, HEADER + 64), 50);
                m.cancel_bid(0, 1, &[7; 32], 1).unwrap();
            } else {
                assert_eq!(get_u64(m.data, HEADER + 48), 50);
                m.cancel_ask(0, 1, &[7; 32], 1).unwrap();
            }
        }
    }

    #[test]
    fn multi_order_same_maker_cross_tick_cumulative_credit_and_cancel() {
        for bid in [false, true] {
            let mut b = vec![0; HEADER + 2 * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER)];
            initialize_multi_order(
                &mut b,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
            )
            .unwrap();
            let mut m = HotMarket::load(&mut b, &[1; 32]).unwrap();
            let q = hybrid_engine::Q64;
            m.claim_seat(0, &[7; 32]).unwrap();
            m.claim_seat(1, &[8; 32]).unwrap();
            let mut vaults = if bid { [0, 500] } else { [200, 0] };
            m.credit(
                u8::from(bid),
                0,
                1,
                &[7; 32],
                if bid { 500 } else { 200 },
                [0, 0],
            )
            .unwrap();
            let (best, worse, bs, ws) = if bid {
                (4 * q, q, 2 * q, q)
            } else {
                (q, 4 * q, q, 2 * q)
            };
            for (price, sqrt) in [(worse, ws), (best, bs)] {
                if bid {
                    m.place_bid(0, 1, &[7; 32], 100, price, sqrt).unwrap();
                } else {
                    m.place_ask(0, 1, &[7; 32], 100, price, sqrt).unwrap();
                }
            }
            let before = m.data.to_vec();
            let denied = if bid {
                m.place_bid(0, 1, &[7; 32], 1, best, bs)
            } else {
                m.place_ask(0, 1, &[7; 32], 1, best, bs)
            };
            assert!(denied.is_err());
            assert_eq!(m.data, &before[..]);
            let denied = if bid {
                m.cancel_bid(1, 1, &[8; 32], 1)
            } else {
                m.cancel_ask(1, 1, &[8; 32], 1)
            };
            assert!(denied.is_err());
            assert_eq!(m.data, &before[..]);
            let lock_offset = HEADER + if bid { 64 } else { 48 };
            let original = get_u64(m.data, lock_offset);
            put_u64(m.data, lock_offset, original - 1);
            let corrupted = m.data.to_vec();
            let denied = if bid {
                m.execute_bid(150, 450, vaults)
            } else {
                m.execute_ask(150, 303, vaults)
            };
            assert!(denied.is_err());
            assert_eq!(m.data, &corrupted[..]);
            put_u64(m.data, lock_offset, original);
            let denied = if bid {
                m.execute_bid(150, 451, vaults)
            } else {
                m.execute_ask(150, 302, vaults)
            };
            assert!(denied.is_err());
            assert_eq!(m.data, &before[..]);
            let valid = if bid {
                m.execute_bid(150, 450, vaults)
            } else {
                m.execute_ask(150, 303, vaults)
            };
            assert_eq!(
                valid,
                if bid {
                    Ok((450, [150, 50]))
                } else {
                    Ok((303, [50, 303]))
                }
            );
            assert_eq!(get_u64(m.data, m.order_offset(bid, 0) + 32), 50);
            assert_eq!(get_u64(m.data, m.order_offset(bid, 1) + 32), 0);
            assert_eq!(get_u64(m.data, lock_offset), 50);
            if bid {
                assert_eq!(get_u64(m.data, HEADER + 40), 149);
                m.cancel_bid(0, 1, &[7; 32], 1).unwrap();
                assert_eq!(get_u64(m.data, HEADER + 56), 50);
                m.place_bid(0, 1, &[7; 32], 50, q, q).unwrap();
                assert!(m.cancel_bid(0, 1, &[7; 32], 1).is_err());
                vaults = [150, 50];
            } else {
                assert_eq!(get_u64(m.data, HEADER + 56), 300);
                m.cancel_ask(0, 1, &[7; 32], 1).unwrap();
                assert_eq!(get_u64(m.data, HEADER + 40), 50);
                m.place_ask(0, 1, &[7; 32], 50, q, q).unwrap();
                assert!(m.cancel_ask(0, 1, &[7; 32], 1).is_err());
                vaults = [50, 303];
            }
            assert_eq!(get_u64(m.data, m.order_offset(bid, 0) + 40), 3);
            assert!(if bid {
                m.execute_bid(50, 50, vaults).is_ok()
            } else {
                m.execute_ask(50, 50, vaults).is_ok()
            });
        }
    }

    #[test]
    fn lazy_plan_cross_tick_reconciles_direct_and_reserves_without_writes() {
        use crate::lazy_reserve::LazyReserve;
        for bid in [false, true] {
            let mut b = vec![0; HEADER + 2 * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER)];
            initialize_multi_order(
                &mut b,
                [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
                254,
                [6, 6],
            )
            .unwrap();
            let mut m = HotMarket::load(&mut b, &[1; 32]).unwrap();
            let q = hybrid_engine::Q64;
            m.claim_seat(0, &[7; 32]).unwrap();
            m.claim_seat(1, &[8; 32]).unwrap();
            let asset = u8::from(bid);
            let (a, balance) = if bid { (300, 200) } else { (150, 50) };
            let mut vaults = [0u64; 2];
            m.credit(asset, 0, 1, &[7; 32], a, vaults).unwrap();
            vaults[asset as usize] = a;
            m.credit(asset, 1, 1, &[8; 32], balance, vaults).unwrap();
            vaults[asset as usize] += balance;
            let (best, worse, bs, ws) = if bid {
                (4 * q, q, 2 * q, q)
            } else {
                (q, 4 * q, q, 2 * q)
            };
            for (i, qty, price, sqrt) in [(0, 100, worse, ws), (0, 50, best, bs), (1, 50, best, bs)]
            {
                let owner = [7 + i as u8; 32];
                if bid {
                    m.place_bid(i, 1, &owner, qty, price, sqrt).unwrap();
                } else {
                    m.place_ask(i, 1, &owner, qty, price, sqrt).unwrap();
                }
            }
            let before = m.data.to_vec();
            let limit = if bid { 450 } else { 303 };
            let plan = m.plan_lazy_execution(bid, 150, limit, vaults).unwrap();
            // Compare all fills, including partial/dust allocations,
            // exact limits, failures and complete eager scratch bytes.
            for fill in [0, 1, 2, 49, 50, 51, 99, 100, 101, 149, 150, 199, 200, 201] {
                for l in [0, 1, limit, u64::MAX] {
                    let oracle = m.plan_lazy_execution(bid, fill, l, vaults);
                    let single =
                        HotMarket::plan_lazy_owned(m.data.to_vec(), &[1; 32], bid, fill, l, vaults);
                    assert_eq!(single, oracle, "bid={bid} fill={fill} limit={l}");
                }
            }
            assert_eq!(
                HotMarket::plan_lazy_owned(m.data.to_vec(), &[1; 32], bid, 150, limit, vaults)
                    .unwrap(),
                plan
            );
            assert_eq!(m.data, &before[..]);
            assert_eq!(plan.ticks.len(), 2);
            assert_eq!(plan.ticks[0].price_x64, best);
            assert_eq!(plan.ticks[1].price_x64, worse);
            assert_eq!(
                plan.ticks[0]
                    .claims
                    .iter()
                    .map(|c| c.index)
                    .collect::<Vec<_>>(),
                vec![0, 1]
            );
            assert_eq!(plan.ticks[1].claims[0].index, 0);
            assert_eq!(
                plan.totals,
                if bid {
                    [0, 149, 450, 0, 1, 0]
                } else {
                    [150, 0, 0, 300, 0, 3]
                }
            );
            let mut reserve = LazyReserve::new(1, [1; 32], [9; 32]).unwrap();
            for (i, tick) in plan.ticks.iter().enumerate() {
                reserve.reserve_execution(i as u64, tick.totals).unwrap();
            }
            let custody = if bid { (0, 50) } else { (50, 0) };
            assert_eq!(
                reserve.vault_floor(custody.0, custody.1).unwrap(),
                (plan.floors[0], plan.floors[1])
            );
            // Reverse tick and roster claim order, never release fees.
            for tick in plan.ticks.iter().rev() {
                for claim in tick.claims.iter().rev() {
                    reserve.release_claim(claim.totals).unwrap();
                }
            }
            assert_eq!(
                [
                    reserve.maker_base_debit,
                    reserve.maker_quote_debit,
                    reserve.maker_base_credit,
                    reserve.maker_quote_credit
                ],
                [0; 4]
            );
            assert_eq!(
                reserve.vault_floor(custody.0, custody.1).unwrap(),
                if bid { (1, 50) } else { (50, 3) }
            );
            assert!(m.plan_lazy_execution(bid, 201, limit, vaults).is_err());
            assert_eq!(m.data, &before[..]);
        }
    }

    #[test]
    fn legacy_layout_still_rejects_multiple_ticks() {
        let mut b = vec![0; HEADER + 2 * (SEAT + 2 * ORDER)];
        initialize_two_sided(
            &mut b,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
        )
        .unwrap();
        let mut m = HotMarket::load(&mut b, &[1; 32]).unwrap();
        let q = hybrid_engine::Q64;
        m.claim_seat(0, &[7; 32]).unwrap();
        m.claim_seat(1, &[8; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 100, [0, 0]).unwrap();
        m.credit(0, 1, 1, &[8; 32], 100, [100, 0]).unwrap();
        m.place_ask(0, 1, &[7; 32], 100, q, q).unwrap();
        assert!(m.place_ask(1, 1, &[8; 32], 100, 4 * q, 2 * q).is_err());
    }

    #[test]
    fn trade_roster_rounding_cancel_and_coverage() {
        let mut b = vec![0; HEADER + 2 * (SEAT + ORDER)];
        initialize_trading(
            &mut b,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
        )
        .unwrap();
        let mut m = HotMarket::load(&mut b, &[1; 32]).unwrap();
        m.claim_seat(0, &[7; 32]).unwrap();
        m.claim_seat(1, &[8; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 100, [0, 0]).unwrap();
        m.credit(0, 1, 1, &[8; 32], 200, [100, 0]).unwrap();
        let q = hybrid_engine::Q64;
        m.place_ask(1, 1, &[8; 32], 200, q, q).unwrap();
        m.place_ask(0, 1, &[7; 32], 100, q, q).unwrap();
        assert!(m.cancel_ask(0, 1, &[7; 32], 1).is_err());
        assert!(m.execute_ask(150, 150, [300, 0]).is_err());
        assert_eq!(m.execute_ask(150, 151, [300, 0]), Ok((151, [150, 151])));
        assert_eq!(get_u64(m.data, HEADER + 48), 50);
        assert_eq!(get_u64(m.data, HEADER + SEAT + 48), 100);
        assert_eq!(get_u64(m.data, HEADER + 56), 50);
        assert_eq!(get_u64(m.data, HEADER + SEAT + 56), 100);
        m.cancel_ask(0, 1, &[7; 32], 2).unwrap();
        assert_eq!(get_u64(m.data, HEADER + 40), 50);
        assert_eq!(get_u64(m.data, HEADER + 48), 0);
        assert_eq!(m.execute_ask(100, 101, [150, 151]), Ok((101, [50, 252])));
    }
    #[test]
    fn only_two_counters_change_and_all_liabilities_remain() {
        let mut b = fixture();
        let mut expected = b.clone();
        put_u64(&mut expected, 184, 0);
        put_u64(&mut expected, HEADER + 56, 0);
        let p = HotMarket::load(&mut b, &[1; 32])
            .unwrap()
            .debit(1, 0, 1, &[7; 32], 100, [34, 123])
            .unwrap();
        assert_eq!(p.floor_before, [34, 123]);
        assert_eq!(p.floor_after, [34, 23]);
        assert_eq!(b, expected);
    }
    #[test]
    fn reject_stale_hints_owner_substitution_overdraw_and_bad_coverage() {
        let mut b = fixture();
        let before = b.clone();
        for (i, g, o, n, v) in [
            (0, 2, 7, 100, [34, 123]),
            (1, 2, 7, 100, [34, 123]),
            (0, 1, 8, 100, [34, 123]),
            (0, 1, 7, 101, [34, 123]),
            (0, 1, 7, 100, [33, 123]),
            (0, 1, 7, 100, [34, 122]),
            (2, 1, 7, 100, [34, 123]),
        ] {
            assert!(HotMarket::load(&mut b, &[1; 32])
                .unwrap()
                .debit(1, i, g, &[o; 32], n, v)
                .is_err());
            assert_eq!(b, before);
        }
        assert!(HotMarket::load(&mut b, &[2; 32]).is_err());
        b[288] = 1;
        assert!(HotMarket::load(&mut b, &[1; 32]).is_err());
    }
}
