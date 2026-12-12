//! Native indexed record storage, layout 7. Not a trading authorization.
//! Layout-6 validation and dispatch stay unchanged until indexed financial
//! transitions and funded rent/rollback tests are implemented.
use super::*;

pub const LAYOUT: u8 = 7;
/// Explicit candidate with epoch-derived pending debits, no pending rows.
pub const DERIVED_PENDING_LAYOUT: u8 = 8;
pub const SPONSOR_OFFSET: usize = HEADER;
pub const SQRT_OFFSET: usize = SPONSOR_OFFSET + 32;
const MASK_OFFSET: usize = SQRT_OFFSET + 16;
const SECTIONS: usize = 9;
pub const INDEXED_HEADER_BYTES: usize = MASK_OFFSET + SECTIONS * 4;
pub const MAX_INDEXED_BYTES: usize = 6032 + INDEXED_HEADER_BYTES - HEADER - 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    Seat,
    Order,
    Pending,
    Epoch,
    EpochRow(usize),
    Range,
}

impl Record {
    fn section(self) -> Result<usize, StateError> {
        match self {
            Self::Seat => Ok(0),
            Self::Order => Ok(1),
            Self::Pending => Ok(2),
            Self::Epoch => Ok(3),
            Self::EpochRow(slot) if slot < HOT_LAZY_EPOCHS => Ok(4 + slot),
            Self::EpochRow(_) => Err(StateError::Corrupt),
            Self::Range => Ok(8),
        }
    }
}

const WIDTHS: [usize; SECTIONS] = [
    SEAT,
    ORDER,
    16,
    HOT_LAZY_EPOCH_HEADER,
    HOT_LAZY_ROW,
    HOT_LAZY_ROW,
    HOT_LAZY_ROW,
    HOT_LAZY_ROW,
    HOT_PASSIVE_ROW,
];

fn slots(section: usize, count: usize) -> usize {
    match section {
        1 => count * 2 * MULTI_ORDER_SLOTS,
        3 => HOT_LAZY_EPOCHS,
        _ => count,
    }
}

fn mask_limit(slots: usize) -> u32 {
    if slots == 0 {
        0
    } else {
        u32::MAX >> (32 - slots)
    }
}

fn mask_at(section: usize) -> usize {
    MASK_OFFSET + section * 4
}

/// Initialize an exact empty layout-7 market directly, without a
/// temporary fixed-layout account. The processor must authenticate all
/// keys, signer flags, vault authority, decimals and rent separately.
pub fn initialize_indexed(
    data: &mut [u8],
    count: usize,
    keys: [[u8; 32]; 6],
    sponsor: &[u8; 32],
    bump: u8,
    decimals: [u8; 2],
    sqrt: u128,
) -> Result<(), StateError> {
    if data.len() != INDEXED_HEADER_BYTES
        || !hot_all_zero(data)
        || !(1..=8).contains(&count)
        || sqrt == 0
        || keys.contains(&[0; 32])
        || *sponsor == [0; 32]
        || keys.contains(sponsor)
        || keys
            .iter()
            .enumerate()
            .any(|(i, key)| keys[i + 1..].contains(key))
    {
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
    put_u64(data, 288, 1);
    data[296] = LAYOUT;
    put_u64(data, 304, 1);
    data[SPONSOR_OFFSET..SQRT_OFFSET].copy_from_slice(sponsor);
    put_u128(data, SQRT_OFFSET, sqrt);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RentPlan {
    pub top_up: u64,
    pub refund: u64,
    pub market_after: u64,
    pub sponsor_after: u64,
}

/// Runtime observations, not instruction arguments. The processor must
/// obtain rent minima from the runtime Rent sysvar and balances/signer
/// status from distinct authenticated writable accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RentObservation {
    pub market_lamports: u64,
    pub sponsor_lamports: u64,
    pub old_minimum: u64,
    pub new_minimum: u64,
    pub growth_cap: u64,
    pub sponsor_signed: bool,
}

/// Plan rent movement between two already reconciled indexed states.
/// Sponsor identity cannot change, and unsolicited lamports stay in
/// the market. Never expose this as an arbitrary state replacement:
/// the next bytes must come from an authorized protocol transition.
/// No CPI, lamport mutation or runtime resize is performed here.
pub fn plan_rent(
    old: &[u8],
    next: &[u8],
    market: &[u8; 32],
    sponsor: &[u8; 32],
    observation: RentObservation,
) -> Result<RentPlan, StateError> {
    let before = IndexedMarket::load(old, market)?;
    let after = IndexedMarket::load(next, market)?;
    before.validate_ordinary()?;
    after.validate_ordinary()?;
    plan_reconciled_rent(&before, &after, sponsor, observation)
}

// Private helper: callers must already have reconciled both states.
// No external caller can supply an unvalidated view to this helper.
fn plan_reconciled_rent(
    before: &IndexedMarket<'_>,
    after: &IndexedMarket<'_>,
    sponsor: &[u8; 32],
    observation: RentObservation,
) -> Result<RentPlan, StateError> {
    let old = before.data;
    let next = after.data;
    if before.sponsor() != sponsor
        || after.sponsor() != sponsor
        || old[..176] != next[..176]
        || old[224..256] != next[224..256]
        || old[296] != next[296]
    {
        return Err(StateError::Corrupt);
    }
    plan_rent_amounts(old.len(), next.len(), observation)
}

fn plan_rent_amounts(
    old_len: usize,
    new_len: usize,
    observation: RentObservation,
) -> Result<RentPlan, StateError> {
    if (old_len < new_len && observation.old_minimum > observation.new_minimum)
        || (old_len > new_len && observation.old_minimum < observation.new_minimum)
        || (old_len == new_len && observation.old_minimum != observation.new_minimum)
    {
        return Err(StateError::Corrupt);
    }
    let surplus = observation
        .market_lamports
        .checked_sub(observation.old_minimum)
        .ok_or(StateError::Unauthorized)?;
    let market_after = observation
        .new_minimum
        .checked_add(surplus)
        .ok_or(StateError::Corrupt)?;
    let top_up = market_after.saturating_sub(observation.market_lamports);
    let refund = observation.market_lamports.saturating_sub(market_after);
    if top_up > observation.growth_cap || (top_up != 0 && !observation.sponsor_signed) {
        return Err(StateError::Unauthorized);
    }
    let sponsor_after = observation
        .sponsor_lamports
        .checked_sub(top_up)
        .ok_or(StateError::Unauthorized)?
        .checked_add(refund)
        .ok_or(StateError::Corrupt)?;
    Ok(RentPlan {
        top_up,
        refund,
        market_after,
        sponsor_after,
    })
}

/// An authenticated market binding and exact structural geometry, not a
/// proof of journal, order, pool or token-vault solvency. The caller must
/// authenticate program ownership and the financial state separately.
pub struct IndexedMarket<'a> {
    data: &'a [u8],
    count: usize,
    masks: [u32; SECTIONS],
    starts: [usize; SECTIONS],
}

impl<'a> IndexedMarket<'a> {
    pub fn load(data: &'a [u8], market: &[u8; 32]) -> Result<Self, StateError> {
        if data.len() < INDEXED_HEADER_BYTES
            || data.len() > MAX_INDEXED_BYTES
            || data[..8] != MAGIC
            || data[8] != 2
            || !matches!(data[296], LAYOUT | DERIVED_PENDING_LAYOUT)
            || data[16..48] != *market
            || *market == [0; 32]
            || data[SPONSOR_OFFSET..SQRT_OFFSET] == [0; 32]
            || data[SPONSOR_OFFSET..SQRT_OFFSET] == *market
            || data[14..16] != [0; 2]
            || data[297..304] != [0; 7]
            || data[312..320] != [0; 8]
            || data[48..80] == data[80..112]
            || data[112..144] == data[144..176]
            || [48, 80, 112, 144, 224]
                .iter()
                .any(|i| data[*i..*i + 32] == [0; 32])
            || get_u64(data, 288) == 0
            || get_u64(data, 304) == 0
            || get_u128(data, SQRT_OFFSET) == 0
        {
            return Err(StateError::Corrupt);
        }
        let count = usize::from(get_u16(data, 12));
        if !(1..=8).contains(&count) {
            return Err(StateError::Corrupt);
        }
        let mut masks = [0; SECTIONS];
        let mut starts = [0; SECTIONS];
        let mut end = INDEXED_HEADER_BYTES;
        for section in 0..SECTIONS {
            let offset = mask_at(section);
            let mask = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
            if mask & !mask_limit(slots(section, count)) != 0 {
                return Err(StateError::Corrupt);
            }
            masks[section] = mask;
            starts[section] = end;
            end += mask.count_ones() as usize * WIDTHS[section];
        }
        if data[296] == DERIVED_PENDING_LAYOUT && masks[2] != 0 {
            return Err(StateError::Corrupt);
        }
        if end != data.len() {
            return Err(StateError::BufferSize);
        }
        for slot in 0..HOT_LAZY_EPOCHS {
            if masks[3] & (1 << slot) == 0 && masks[4 + slot] != 0 {
                return Err(StateError::Corrupt);
            }
        }
        Ok(Self {
            data,
            count,
            masks,
            starts,
        })
    }

    pub fn sponsor(&self) -> &[u8] {
        &self.data[SPONSOR_OFFSET..SQRT_OFFSET]
    }

    pub fn seat_count(&self) -> usize {
        self.count
    }

    pub fn sqrt_price(&self) -> u128 {
        get_u128(self.data, SQRT_OFFSET)
    }

    fn locate(&self, record: Record, index: usize) -> Result<(usize, usize, bool), StateError> {
        let section = record.section()?;
        if index >= slots(section, self.count) {
            return Err(StateError::Corrupt);
        }
        let bit = 1u32 << index;
        let rank = (self.masks[section] & (bit - 1)).count_ones() as usize;
        Ok((
            section,
            self.starts[section] + rank * WIDTHS[section],
            self.masks[section] & bit != 0,
        ))
    }

    /// Direct mask/rank lookup: no allocation, whole-market decode or
    /// scan of earlier records. Missing logical rows represent zeroes.
    pub fn row(&self, record: Record, index: usize) -> Result<Option<&'a [u8]>, StateError> {
        let (section, offset, present) = self.locate(record, index)?;
        if !present {
            return Ok(None);
        }
        let row = &self.data[offset..offset + WIDTHS[section]];
        if hot_all_zero(row) {
            return Err(StateError::Corrupt);
        }
        Ok(Some(row))
    }

    /// Reconcile immutable epoch rosters, claim bits and pending debits
    /// against the persisted aggregate counters without a layout-6 copy.
    /// Also validate the LP liability ledger. Ordinary order and seat
    /// balance transitions require their own reconciliation before dispatch.
    pub fn validate_liabilities(&self) -> Result<u8, StateError> {
        self.validate_liabilities_and_pending()
            .map(|(slots, _)| slots)
    }

    fn validate_liabilities_and_pending(&self) -> Result<(u8, [[u64; 2]; 8]), StateError> {
        // Standalone liability callers do not reconcile ordinary locks.
        // Retain their structural checks for all occupied seat/order rows.
        for section in 0..2 {
            let start = self.starts[section];
            let width = WIDTHS[section];
            let end = start + self.masks[section].count_ones() as usize * width;
            if self.data[start..end].chunks_exact(width).any(hot_all_zero) {
                return Err(StateError::Corrupt);
            }
        }
        self.reconcile_journal_and_pending()
    }

    // Every occupied journal, pending and range row is visited via row(),
    // which rejects all-zero present records. The structural loader has
    // already rejected orphan rosters. Ordinary callers additionally
    // reconcile every occupied seat and order, so no separate all-row scan
    // is required.
    fn reconcile_journal(&self) -> Result<u8, StateError> {
        self.reconcile_journal_and_pending().map(|(slots, _)| slots)
    }

    fn reconcile_journal_and_pending(&self) -> Result<(u8, [[u64; 2]; 8]), StateError> {
        let mut reusable = 0u8;
        let mut ids = [0u64; HOT_LAZY_EPOCHS];
        let mut credits = [0u64; 2];
        let mut debits = [0u64; 2];
        let mut pending = [[0u64; 2]; 8];
        let next_id = get_u64(self.data, 304);
        let next_sequence = get_u64(self.data, 288);
        for (slot, id_slot) in ids.iter_mut().enumerate() {
            let Some(epoch) = self.row(Record::Epoch, slot)? else {
                reusable |= 1 << slot;
                continue;
            };
            let id = get_u64(epoch, 0);
            let side = usize::from(epoch[8]);
            let claimed = get_u64(epoch, 48);
            let roster = u64::from(self.masks[4 + slot]);
            if id == 0
                || id >= next_id
                || side > 1
                || epoch[9..16] != [0; 7]
                || get_u64(epoch, 56) != 0
                || roster == 0
                || claimed & !roster != 0
            {
                return Err(StateError::Corrupt);
            }
            *id_slot = id;
            let price = get_u128(epoch, 16);
            let sqrt = get_u128(epoch, 32);
            let mut first = true;
            let mut epoch_debit = 0u64;
            let mut epoch_credit = 0u64;
            let mut occupied = self.masks[4 + slot];
            // Geometry was checked by load(). Walk the packed roster in
            // order, rather than redoing mask/rank lookup for each row.
            // Nonzero owner, generation, spent and payout below also
            // prove that neither the roster row nor its seat is all zero.
            let start = self.starts[4 + slot];
            let end = start + occupied.count_ones() as usize * HOT_LAZY_ROW;
            for row in self.data[start..end].as_chunks::<HOT_LAZY_ROW>().0 {
                let i = occupied.trailing_zeros() as usize;
                occupied &= occupied - 1;
                let bit = 1u32 << i;
                let seat_mask = self.masks[0];
                if seat_mask & bit == 0 {
                    return Err(StateError::Corrupt);
                }
                let seat_offset =
                    self.starts[0] + (seat_mask & (bit - 1)).count_ones() as usize * SEAT;
                let seat = &self.data[seat_offset..seat_offset + SEAT];
                let amounts = &mut pending[i];
                let generation = get_u64(row, 32);
                let sequence = get_u64(row, 40);
                let weight = get_u64(row, 48);
                let spent = get_u64(row, 56);
                let payout = get_u64(row, 64);
                let fee = get_u64(row, 72);
                if first || sequence == 0 || weight == 0 {
                    hot_validate_row(AskEntry {
                        price_x64: price,
                        sqrt_price_x64: sqrt,
                        base_qty: weight,
                        sequence,
                    })?;
                    first = false;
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
                if claimed & (1 << i) == 0 {
                    checked_accumulate(&mut epoch_debit, spent)?;
                    checked_accumulate(&mut epoch_credit, payout)?;
                    checked_accumulate(&mut amounts[side], spent)?;
                }
            }
            // As in the M86 journal scan, checked nonnegative sums can
            // be folded once per epoch without changing overflow behavior.
            checked_accumulate(&mut debits[side], epoch_debit)?;
            checked_accumulate(&mut credits[1 - side], epoch_credit)?;
            if claimed == roster {
                reusable |= 1 << slot;
            }
        }
        for (i, id) in ids.iter().enumerate() {
            if *id != 0 && ids[..i].contains(id) {
                return Err(StateError::Corrupt);
            }
        }
        if credits != [get_u64(self.data, 192), get_u64(self.data, 200)]
            || debits != [get_u64(self.data, 272), get_u64(self.data, 280)]
        {
            return Err(StateError::Corrupt);
        }
        // Layout 7 independently compares persisted seat debit rows.
        // Layout 8 has no such rows; the checked roster sums must still
        // match both persisted aggregate liability counters above.
        if self.data[296] == LAYOUT {
            for (i, expected) in pending.iter().enumerate().take(self.count) {
                let actual = self
                    .row(Record::Pending, i)?
                    .map_or([0, 0], |row| [get_u64(row, 0), get_u64(row, 8)]);
                if *expected != actual {
                    return Err(StateError::Corrupt);
                }
            }
        }
        self.validate_pool()?;
        Ok((reusable, pending))
    }

    fn validate_pool(&self) -> Result<(), StateError> {
        use hybrid_engine::range_position::RangePosition;
        let mut total_liquidity = 0u128;
        let mut totals = [0u64; 2];
        let mut occupied = self.masks[SECTIONS - 1];
        while occupied != 0 {
            let i = occupied.trailing_zeros() as usize;
            occupied &= occupied - 1;
            let row = self.row(Record::Range, i)?.ok_or(StateError::Corrupt)?;
            let seat = self.row(Record::Seat, i)?.ok_or(StateError::Corrupt)?;
            if seat[..32] == [0; 32] || get_u64(seat, 32) == 0 {
                return Err(StateError::Corrupt);
            }
            let range = RangePosition {
                lower_sqrt_price_x64: get_u128(row, 0),
                upper_sqrt_price_x64: get_u128(row, 16),
                liquidity: get_u128(row, 32),
            };
            range.validate().map_err(|_| StateError::Corrupt)?;
            total_liquidity = total_liquidity
                .checked_add(range.liquidity)
                .ok_or(StateError::Corrupt)?;
            checked_accumulate(&mut totals[0], get_u64(row, 48))?;
            checked_accumulate(&mut totals[0], get_u64(row, 64))?;
            checked_accumulate(&mut totals[1], get_u64(row, 56))?;
            checked_accumulate(&mut totals[1], get_u64(row, 72))?;
        }
        if totals != [get_u64(self.data, 256), get_u64(self.data, 264)] {
            return Err(StateError::Corrupt);
        }
        Ok(())
    }

    fn floors(&self) -> Result<[u64; 2], StateError> {
        Ok([
            HotLazyMarket::checked_floor(self.data, 0)?,
            HotLazyMarket::checked_floor(self.data, 1)?,
        ])
    }

    /// Reconcile ordinary custody and resting locks independently of the
    /// historical pending ledger. Pending spent collateral is NOT part of
    /// ordinary custody and can never be cancelled or withdrawn.
    pub fn validate_active(&self) -> Result<(), StateError> {
        let mut totals = [0u64; 2];
        let mut owners = [[0u8; 32]; 8];
        let mut locks = [[0u64; 2]; 8];
        let mut recorded_locks = [[0u64; 2]; 8];
        let mut sequences = [0u64; 32];
        let mut prices = [[0u128; 2]; 16];
        let mut best_ask = None;
        let mut best_bid = None;
        let mut occupied_seats = self.masks[0];
        while occupied_seats != 0 {
            let i = occupied_seats.trailing_zeros() as usize;
            occupied_seats &= occupied_seats - 1;
            let owner = &mut owners[i];
            let seat = self.row(Record::Seat, i)?.ok_or(StateError::Corrupt)?;
            if seat[..32] == [0; 32] || get_u64(seat, 32) != 1 {
                return Err(StateError::Corrupt);
            }
            owner.copy_from_slice(&seat[..32]);
            for (asset, total) in totals.iter_mut().enumerate() {
                checked_accumulate(total, get_u64(seat, 40 + asset * 16))?;
                let locked = get_u64(seat, 48 + asset * 16);
                recorded_locks[i][asset] = locked;
                checked_accumulate(total, locked)?;
            }
        }
        for (i, owner) in owners.iter().enumerate().take(self.count) {
            if *owner != [0; 32] && owners[..i].contains(owner) {
                return Err(StateError::Corrupt);
            }
        }
        let per_side = self.count * MULTI_ORDER_SLOTS;
        let next_sequence = get_u64(self.data, 288);
        let mut occupied = self.masks[1];
        let mut seen = 0;
        while occupied != 0 {
            let i = occupied.trailing_zeros() as usize;
            occupied &= occupied - 1;
            let row = self.row(Record::Order, i)?.ok_or(StateError::Corrupt)?;
            let side = i / per_side;
            let seat = (i % per_side) / MULTI_ORDER_SLOTS;
            let price = get_u128(row, 0);
            let qty = get_u64(row, 32);
            let sequence = get_u64(row, 40);
            if owners[seat] == [0; 32]
                || sequence >= next_sequence
                || sequences[..seen].contains(&sequence)
            {
                return Err(StateError::Corrupt);
            }
            hot_validate_row(AskEntry {
                price_x64: price,
                sqrt_price_x64: get_u128(row, 16),
                base_qty: qty,
                sequence,
            })?;
            sequences[seen] = sequence;
            seen += 1;
            let pair = &mut prices[side * self.count + seat];
            if pair.contains(&price) {
                return Err(StateError::Corrupt);
            }
            pair[i % MULTI_ORDER_SLOTS] = price;
            let lock = order_lock(side, qty, price)?;
            checked_accumulate(&mut locks[seat][side], lock)?;
            if side == 0 {
                best_ask = Some(best_ask.map_or(price, |p: u128| p.min(price)));
            } else {
                best_bid = Some(best_bid.map_or(price, |p: u128| p.max(price)));
            }
        }
        if matches!((best_ask, best_bid), (Some(ask), Some(bid)) if bid >= ask) {
            return Err(StateError::Corrupt);
        }
        if locks != recorded_locks {
            return Err(StateError::Corrupt);
        }
        if totals != [get_u64(self.data, 176), get_u64(self.data, 184)] {
            return Err(StateError::Corrupt);
        }
        Ok(())
    }

    fn authenticated_seat(&self, identity: SeatIdentity) -> Result<usize, StateError> {
        let i = usize::from(identity.index);
        if i >= self.count || identity.generation == 0 {
            return Err(StateError::Corrupt);
        }
        let row = self.row(Record::Seat, i)?.ok_or(StateError::InvalidOwner)?;
        if identity.owner == [0; 32]
            || row[..32] != identity.owner
            || get_u64(row, 32) != identity.generation
        {
            return Err(StateError::InvalidOwner);
        }
        Ok(self.locate(Record::Seat, i)?.1)
    }

    fn validate_ordinary(&self) -> Result<(), StateError> {
        self.reconcile_journal()?;
        self.validate_active()
    }

    /// Explicit exhaustive structural validation for import and audit.
    /// Hot row lookup does not substitute this for financial validation.
    pub fn validate_rows(&self) -> Result<(), StateError> {
        for section in 0..SECTIONS {
            let start = self.starts[section];
            let width = WIDTHS[section];
            let end = start + self.masks[section].count_ones() as usize * width;
            if self.data[start..end].chunks_exact(width).any(hot_all_zero) {
                return Err(StateError::Corrupt);
            }
        }
        Ok(())
    }
}

fn checked_accumulate(total: &mut u64, amount: u64) -> Result<(), StateError> {
    *total = total.checked_add(amount).ok_or(StateError::Corrupt)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatIdentity {
    pub index: u16,
    pub generation: u64,
    pub owner: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollateralChange {
    pub seat: SeatIdentity,
    pub asset: u8,
    pub amount: u64,
    pub deposit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderRequest {
    pub seat: SeatIdentity,
    pub bid: bool,
    pub qty: u64,
    pub price: u128,
    pub sqrt: u128,
}

fn order_lock(side: usize, qty: u64, price: u128) -> Result<u64, StateError> {
    let lock = if side == 1 {
        hybrid_engine::quote_for_base_at_price(qty, price).map_err(|_| StateError::InvalidAsk)?
    } else {
        qty
    };
    if lock == 0 {
        return Err(StateError::InvalidAsk);
    }
    Ok(lock)
}

/// Register a previously unused seat. The caller must authenticate the
/// signer and fund growth before persisting the returned exact length.
pub fn register_seat(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    index: u16,
    owner: &[u8; 32],
) -> Result<usize, StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let index = usize::from(index);
    if index >= view.count || *owner == [0; 32] {
        return Err(StateError::Corrupt);
    }
    if view.row(Record::Seat, index)?.is_some() {
        return Err(StateError::InvalidOwner);
    }
    let mut occupied = view.masks[0];
    while occupied != 0 {
        let i = occupied.trailing_zeros() as usize;
        occupied &= occupied - 1;
        let row = view.row(Record::Seat, i)?.ok_or(StateError::Corrupt)?;
        if row[..32] == *owner {
            return Err(StateError::InvalidOwner);
        }
    }
    let mut row = [0; SEAT];
    row[..32].copy_from_slice(owner);
    put_u64(&mut row, 32, 1);
    let mut cursor = EditCursor::new(&view);
    cursor.edit(data, Record::Seat, index, Some(&row))
}

/// State-only deposit or withdrawal. Both actual pre-CPI vaults and
/// projected post-CPI floors must cover all liabilities. Only free
/// collateral can be withdrawn; pending and resting locks are untouched.
pub fn transfer_collateral(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    change: CollateralChange,
    vaults: [u64; 2],
) -> Result<[u64; 2], StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    if change.asset > 1 || change.amount == 0 {
        return Err(StateError::Corrupt);
    }
    let seat = view.authenticated_seat(change.seat)?;
    let asset = usize::from(change.asset);
    let free_offset = seat + 40 + asset * 16;
    let total_offset = 176 + asset * 8;
    let free = get_u64(view.data, free_offset);
    let total = get_u64(view.data, total_offset);
    let mut floors = view.floors()?;
    if vaults[0] < floors[0] || vaults[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let (free, total, floor, projected) = if change.deposit {
        (
            free.checked_add(change.amount).ok_or(StateError::Corrupt)?,
            total
                .checked_add(change.amount)
                .ok_or(StateError::Corrupt)?,
            floors[asset]
                .checked_add(change.amount)
                .ok_or(StateError::Corrupt)?,
            vaults[asset]
                .checked_add(change.amount)
                .ok_or(StateError::Corrupt)?,
        )
    } else {
        (
            free.checked_sub(change.amount)
                .ok_or(StateError::Unauthorized)?,
            total
                .checked_sub(change.amount)
                .ok_or(StateError::Corrupt)?,
            floors[asset]
                .checked_sub(change.amount)
                .ok_or(StateError::Corrupt)?,
            vaults[asset]
                .checked_sub(change.amount)
                .ok_or(StateError::Unauthorized)?,
        )
    };
    if projected < floor {
        return Err(StateError::Unauthorized);
    }
    floors[asset] = floor;
    put_u64(data, free_offset, free);
    put_u64(data, total_offset, total);
    Ok(floors)
}

/// Place a checked resting order in the same logical slot as layout 6.
/// All fallible validation and space checks precede any seat mutation.
pub fn place_order(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: OrderRequest,
) -> Result<usize, StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let seat = view.authenticated_seat(request.seat)?;
    let seq = get_u64(view.data, 288);
    AskEntry {
        price_x64: request.price,
        sqrt_price_x64: request.sqrt,
        base_qty: request.qty,
        sequence: seq,
    }
    .validate()?;
    let next_sequence = seq.checked_add(1).ok_or(StateError::Corrupt)?;
    let side = usize::from(request.bid);
    let per_side = view.count * MULTI_ORDER_SLOTS;
    let start = side * per_side + usize::from(request.seat.index) * MULTI_ORDER_SLOTS;
    let mut target = None;
    for i in start..start + MULTI_ORDER_SLOTS {
        match view.row(Record::Order, i)? {
            Some(row) if get_u128(row, 0) == request.price => {
                return Err(StateError::InvalidAsk);
            }
            None if target.is_none() => target = Some(i),
            _ => {}
        }
    }
    let target = target.ok_or(StateError::Full)?;
    let opposite = (1 - side) * per_side;
    let mut occupied = view.masks[1] & (mask_limit(per_side) << opposite);
    while occupied != 0 {
        let i = occupied.trailing_zeros() as usize;
        occupied &= occupied - 1;
        let row = view.row(Record::Order, i)?.ok_or(StateError::Corrupt)?;
        let price = get_u128(row, 0);
        if (request.bid && price <= request.price) || (!request.bid && price >= request.price) {
            return Err(StateError::InvalidAsk);
        }
    }
    let lock = order_lock(side, request.qty, request.price)?;
    let free_offset = seat + 40 + side * 16;
    let free = get_u64(view.data, free_offset)
        .checked_sub(lock)
        .ok_or(StateError::Unauthorized)?;
    let locked = get_u64(view.data, free_offset + 8)
        .checked_add(lock)
        .ok_or(StateError::Corrupt)?;
    let mut row = [0; ORDER];
    put_u128(&mut row, 0, request.price);
    put_u128(&mut row, 16, request.sqrt);
    put_u64(&mut row, 32, request.qty);
    put_u64(&mut row, 40, seq);
    // Insertion is after all seat records, so their offsets are stable.
    let mut cursor = EditCursor::new(&view);
    let next_used = cursor.edit(data, Record::Order, target, Some(&row))?;
    put_u64(data, free_offset, free);
    put_u64(data, free_offset + 8, locked);
    put_u64(data, 288, next_sequence);
    Ok(next_used)
}

/// Cancel only the authenticated resting sequence. Pending historical
/// obligations stay in their own ledger, including for the same maker.
pub fn cancel_order(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    identity: SeatIdentity,
    bid: bool,
    sequence: u64,
) -> Result<usize, StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let seat = view.authenticated_seat(identity)?;
    if sequence == 0 {
        return Err(StateError::NotFound);
    }
    let side = usize::from(bid);
    let start =
        side * view.count * MULTI_ORDER_SLOTS + usize::from(identity.index) * MULTI_ORDER_SLOTS;
    let mut target = None;
    for i in start..start + MULTI_ORDER_SLOTS {
        if let Some(row) = view.row(Record::Order, i)? {
            if get_u64(row, 40) == sequence {
                target = Some((i, order_lock(side, get_u64(row, 32), get_u128(row, 0))?));
                break;
            }
        }
    }
    let (target, lock) = target.ok_or(StateError::NotFound)?;
    let free_offset = seat + 40 + side * 16;
    let free = get_u64(view.data, free_offset)
        .checked_add(lock)
        .ok_or(StateError::Corrupt)?;
    let locked = get_u64(view.data, free_offset + 8)
        .checked_sub(lock)
        .ok_or(StateError::Corrupt)?;
    let mut cursor = EditCursor::new(&view);
    let next_used = cursor.edit(data, Record::Order, target, None)?;
    put_u64(data, free_offset, free);
    put_u64(data, free_offset + 8, locked);
    Ok(next_used)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveRequest {
    pub bid: bool,
    pub fill: u64,
    pub limit: u64,
    pub vaults: [u64; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveResult {
    pub used: usize,
    pub quote: u64,
    pub floors: [u64; 2],
    pub epochs: Vec<u64>,
}

// Stage only compact bytes, not a reconstructed layout-6 account.
// All edits and validations occur on disposable caller-owned scratch.
// The actual state and logical length do not change on any failure.
/// State-only active matching and lazy epoch sealing. The caller must
/// authenticate the taker, mints, vaults and token transfers, and fund any
/// account growth before persisting the exact returned length.
pub fn execute_active(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: ActiveRequest,
    scratch: &mut [u8],
) -> Result<ActiveResult, StateError> {
    let (result, ()) = stage_active_inner(
        data.get(..used).ok_or(StateError::BufferSize)?,
        market,
        request,
        scratch,
        |_, _| Ok(()),
    )?;
    commit_active_stage(data, used, scratch, result.used)?;
    Ok(result)
}

/// Actual runtime observations; the minimum function must be derived
/// from the runtime Rent sysvar, not from instruction arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveRentObservation {
    pub sponsor: [u8; 32],
    pub market_lamports: u64,
    pub sponsor_lamports: u64,
    pub growth_cap: u64,
    pub sponsor_signed: bool,
}

/// Match, reconcile and plan rent before committing any account bytes.
/// Both financial checks are identical to the standalone active path.
/// A rent error leaves data unchanged (scratch remains disposable).
pub fn execute_active_with_rent(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: ActiveRequest,
    scratch: &mut [u8],
    observation: ActiveRentObservation,
    rent_minimum: impl Fn(usize) -> u64,
) -> Result<(ActiveResult, RentPlan), StateError> {
    let (result, plan) = stage_active_with_rent(
        data.get(..used).ok_or(StateError::BufferSize)?,
        market,
        request,
        scratch,
        observation,
        rent_minimum,
    )?;
    commit_active_stage(data, used, scratch, result.used)?;
    Ok((result, plan))
}

/// Produce an exact reconciled next-state prefix and rent plan directly
/// from immutable account bytes. The caller must discard scratch on any
/// error and apply only scratch[..result.used] on success. No input copy
/// or capacity-sized output account is required; all existing financial
/// and growth checks run before returning success.
pub fn stage_active_with_rent(
    data: &[u8],
    market: &[u8; 32],
    request: ActiveRequest,
    scratch: &mut [u8],
    observation: ActiveRentObservation,
    rent_minimum: impl Fn(usize) -> u64,
) -> Result<(ActiveResult, RentPlan), StateError> {
    stage_active_inner(data, market, request, scratch, |before, after| {
        plan_reconciled_rent(
            before,
            after,
            &observation.sponsor,
            RentObservation {
                market_lamports: observation.market_lamports,
                sponsor_lamports: observation.sponsor_lamports,
                old_minimum: rent_minimum(before.data.len()),
                new_minimum: rent_minimum(after.data.len()),
                growth_cap: observation.growth_cap,
                sponsor_signed: observation.sponsor_signed,
            },
        )
    })
}

fn commit_active_stage(
    data: &mut [u8],
    used: usize,
    scratch: &[u8],
    next: usize,
) -> Result<(), StateError> {
    if next > data.len() {
        return Err(StateError::BufferSize);
    }
    data[..next].copy_from_slice(&scratch[..next]);
    if next < used {
        data[next..used].fill(0);
    }
    Ok(())
}

fn stage_active_inner<T>(
    data: &[u8],
    market: &[u8; 32],
    request: ActiveRequest,
    scratch: &mut [u8],
    before_write: impl FnOnce(&IndexedMarket<'_>, &IndexedMarket<'_>) -> Result<T, StateError>,
) -> Result<(ActiveResult, T), StateError> {
    let used = data.len();
    let view = IndexedMarket::load(data, market)?;
    let (reusable, mut derived_pending) = view.reconcile_journal_and_pending()?;
    let derived = view.data[296] == DERIVED_PENDING_LAYOUT;
    view.validate_active()?;
    if request.fill == 0 || request.limit == 0 {
        return Err(StateError::Corrupt);
    }
    let side = usize::from(request.bid);
    let asset = 1 - side;
    let per_side = view.count * MULTI_ORDER_SLOTS;
    let order_mask = view.masks[1];
    let mut occupied_orders = order_mask & (mask_limit(per_side) << (side * per_side));
    let count = occupied_orders.count_ones() as usize;
    let mut orders = Vec::with_capacity(count);
    // The requested side is a contiguous packed subrange. Active
    // validation above has already authenticated every occupied order.
    // Skip the opposite-side prefix once, then decode exact row slices.
    let preceding = (order_mask & mask_limit(side * per_side)).count_ones() as usize;
    let offset = view.starts[1] + preceding * ORDER;
    for row in view.data[offset..offset + count * ORDER]
        .as_chunks::<ORDER>()
        .0
    {
        let i = occupied_orders.trailing_zeros() as usize;
        occupied_orders &= occupied_orders - 1;
        orders.push((AskEntry::decode_from(row), i));
    }
    if orders.is_empty() {
        return Err(StateError::NotFound);
    }
    orders.sort_unstable_by(|a, b| {
        let price = if request.bid {
            b.0.price_x64.cmp(&a.0.price_x64)
        } else {
            a.0.price_x64.cmp(&b.0.price_x64)
        };
        price.then_with(|| a.0.sequence.cmp(&b.0.sequence))
    });
    if orders.windows(2).any(|rows| {
        rows[0].0.price_x64 == rows[1].0.price_x64
            && rows[0].0.sqrt_price_x64 != rows[1].0.sqrt_price_x64
    }) {
        return Err(StateError::Corrupt);
    }
    let before = view.floors()?;
    if request.vaults[0] < before[0] || request.vaults[1] < before[1] {
        return Err(StateError::Unauthorized);
    }
    scratch
        .get_mut(..used)
        .ok_or(StateError::BufferSize)?
        .copy_from_slice(view.data);
    let mut cursor = EditCursor::new(&view);
    let mut free_slots = (0..HOT_LAZY_EPOCHS).filter(|slot| reusable & (1 << slot) != 0);
    let mut next_id = get_u64(view.data, 304);
    let mut remaining = request.fill;
    let mut gross = 0u64;
    let mut fees = 0u64;
    let mut spent_total = 0u64;
    let mut payout_total = 0u64;
    let mut immediate_credits = [0u64; 8];
    let mut epochs = Vec::with_capacity(HOT_LAZY_EPOCHS);
    let mut start = 0;
    while start < orders.len() && remaining > 0 {
        let price = orders[start].0.price_x64;
        let mut end = start + 1;
        while end < orders.len() && orders[end].0.price_x64 == price {
            end += 1;
        }
        let tick = &orders[start..end];
        let mut weights = [0u64; 8];
        let mut capacity = 0u64;
        for (weight, (row, _)) in weights.iter_mut().zip(tick) {
            *weight = row.base_qty;
            checked_accumulate(&mut capacity, *weight)?;
        }
        let filled = remaining.min(capacity);
        let quote = hybrid_engine::quote_for_base_at_price(filled, price)
            .map_err(|_| StateError::InvalidAsk)?;
        if quote == 0 {
            return Err(StateError::InvalidAsk);
        }
        let fee = if request.bid {
            filled / 100
        } else {
            quote / 100
        };
        checked_accumulate(&mut gross, quote)?;
        checked_accumulate(&mut fees, fee)?;
        let slot = free_slots.next().ok_or(StateError::Full)?;
        let id = next_id;
        next_id = next_id.checked_add(1).ok_or(StateError::Corrupt)?;
        epochs.push(id);
        // Reuse only a fully reconciled, empty or completely paid slot.
        let mut occupied = cursor.masks[4 + slot];
        while occupied != 0 {
            let i = occupied.trailing_zeros() as usize;
            cursor.edit(scratch, Record::EpochRow(slot), i, None)?;
            occupied &= occupied - 1;
        }
        let mut epoch = [0; HOT_LAZY_EPOCH_HEADER];
        put_u64(&mut epoch, 0, id);
        epoch[8] = side as u8;
        put_u128(&mut epoch, 16, price);
        put_u128(&mut epoch, 32, tick[0].0.sqrt_price_x64);
        cursor.edit(scratch, Record::Epoch, slot, Some(&epoch))?;
        // Normalized [base filled, spent asset, credited asset, fee].
        let mut allocations = [[0u64; 4]; 8];
        if request.bid {
            let bid_allocations = crate::lazy_pro_rata::allocate_bid_at_price(
                &weights[..tick.len()],
                filled,
                price,
                fee,
            )
            .map_err(|_| StateError::InvalidAsk)?;
            for (out, allocation) in allocations.iter_mut().zip(bid_allocations) {
                *out = [
                    allocation
                        .base_proceeds
                        .checked_add(allocation.base_fee)
                        .ok_or(StateError::Corrupt)?,
                    allocation.quote_spent,
                    allocation.base_proceeds,
                    allocation.base_fee,
                ];
            }
        } else {
            #[cfg(not(feature = "hot-ask-prefix-fast"))]
            let ask_allocations =
                crate::lazy_pro_rata::allocate_ask(&weights[..tick.len()], filled, quote, fee)
                    .map_err(|_| StateError::InvalidAsk)?;
            #[cfg(feature = "hot-ask-prefix-fast")]
            let ask_allocations = allocate_ask_fast(&weights[..tick.len()], filled, quote, fee)
                .map_err(|_| StateError::InvalidAsk)?;
            for (out, allocation) in allocations.iter_mut().zip(ask_allocations) {
                *out = [
                    allocation.base_fill,
                    allocation.base_fill,
                    allocation.quote_proceeds,
                    allocation.quote_fee,
                ];
            }
        }
        let mut actual = [0u64; 4];
        let mut roster_mask = 0u32;
        let mut filled_orders = 0u32;
        let mut rosters = [[0u8; HOT_LAZY_ROW]; 8];
        for ((order, logical), allocation) in tick.iter().zip(allocations) {
            for (total, value) in actual.iter_mut().zip(allocation) {
                checked_accumulate(total, value)?;
            }
            let [base, spent, payout, charged] = allocation;
            if base == 0 && spent == 0 && payout == 0 && charged == 0 {
                continue;
            }
            if spent == 0 || payout == 0 {
                return Err(StateError::InvalidAsk);
            }
            let i = (*logical % per_side) / MULTI_ORDER_SLOTS;
            let left = order
                .base_qty
                .checked_sub(base)
                .ok_or(StateError::Corrupt)?;
            let lock = order_lock(side, order.base_qty, price)?;
            let next_lock = if left == 0 {
                0
            } else {
                order_lock(side, left, price)?
            };
            let released = lock.checked_sub(next_lock).ok_or(StateError::Corrupt)?;
            let surplus = released.checked_sub(spent).ok_or(StateError::Corrupt)?;
            let staged = cursor.view(scratch)?;
            let seat = staged.row(Record::Seat, i)?.ok_or(StateError::Corrupt)?;
            let mut new_seat: [u8; SEAT] = seat.try_into().map_err(|_| StateError::Corrupt)?;
            let free_offset = 40 + side * 16;
            let new_free = get_u64(seat, free_offset)
                .checked_add(surplus)
                .ok_or(StateError::Corrupt)?;
            let new_locked = get_u64(seat, free_offset + 8)
                .checked_sub(released)
                .ok_or(StateError::Corrupt)?;
            // Preserve the existing eager oracle's overflow rejection
            // even though lazy proceeds never enter ordinary custody.
            checked_accumulate(&mut immediate_credits[i], payout)?;
            get_u64(seat, 40 + asset * 16)
                .checked_add(immediate_credits[i])
                .ok_or(StateError::Corrupt)?;
            put_u64(&mut new_seat, free_offset, new_free);
            put_u64(&mut new_seat, free_offset + 8, new_locked);
            let mut pending = [0u8; 16];
            if derived {
                checked_accumulate(&mut derived_pending[i][side], spent)?;
            } else {
                if let Some(row) = staged.row(Record::Pending, i)? {
                    pending.copy_from_slice(row);
                }
                let amount = get_u64(&pending, side * 8)
                    .checked_add(spent)
                    .ok_or(StateError::Corrupt)?;
                put_u64(&mut pending, side * 8, amount);
            }
            let mut roster = [0u8; HOT_LAZY_ROW];
            roster[..40].copy_from_slice(&seat[..40]);
            for (j, value) in [order.sequence, order.base_qty, spent, payout, charged]
                .into_iter()
                .enumerate()
            {
                put_u64(&mut roster, 40 + j * 8, value);
            }
            let mut new_order = [0u8; ORDER];
            if left != 0 {
                let row = staged
                    .row(Record::Order, *logical)?
                    .ok_or(StateError::Corrupt)?;
                new_order.copy_from_slice(row);
                put_u64(&mut new_order, 32, left);
            }
            cursor.edit(scratch, Record::Seat, i, Some(&new_seat))?;
            if derived && left == 0 {
                // No pending-row insertions in layout 8. Defer removal
                // until the tick is complete, before roster growth.
                filled_orders |= 1u32 << *logical;
            } else {
                cursor.edit(
                    scratch,
                    Record::Order,
                    *logical,
                    (left != 0).then_some(&new_order[..]),
                )?;
            }
            if !derived {
                cursor.edit(scratch, Record::Pending, i, Some(&pending))?;
            }
            if roster_mask & (1 << i) != 0 {
                return Err(StateError::Corrupt);
            }
            roster_mask |= 1 << i;
            rosters[i] = roster;
            checked_accumulate(&mut spent_total, spent)?;
            checked_accumulate(&mut payout_total, payout)?;
        }
        cursor.remove_orders(scratch, filled_orders)?;
        cursor.insert_roster(scratch, slot, roster_mask, &rosters)?;
        let expected = if request.bid {
            [filled, quote, filled - fee, fee]
        } else {
            [filled, filled, quote, fee]
        };
        if actual != expected {
            return Err(StateError::Corrupt);
        }
        remaining -= filled;
        start = end;
    }
    if remaining != 0 {
        return Err(StateError::InvalidAsk);
    }
    let quote = if request.bid {
        if gross < request.limit {
            return Err(StateError::Unauthorized);
        }
        gross
    } else {
        let total = gross.checked_add(fees).ok_or(StateError::Corrupt)?;
        if total > request.limit {
            return Err(StateError::Unauthorized);
        }
        total
    };
    let total_offset = 176 + side * 8;
    let credit_offset = 192 + asset * 8;
    let debit_offset = 272 + side * 8;
    let fee_offset = 208 + asset * 8;
    let total = get_u64(scratch, total_offset)
        .checked_sub(spent_total)
        .ok_or(StateError::Unauthorized)?;
    get_u64(scratch, 176 + asset * 8)
        .checked_add(payout_total)
        .ok_or(StateError::Corrupt)?;
    let credit = get_u64(scratch, credit_offset)
        .checked_add(payout_total)
        .ok_or(StateError::Corrupt)?;
    let debit = get_u64(scratch, debit_offset)
        .checked_add(spent_total)
        .ok_or(StateError::Corrupt)?;
    let protocol_fee = get_u64(scratch, fee_offset)
        .checked_add(fees)
        .ok_or(StateError::Corrupt)?;
    put_u64(scratch, total_offset, total);
    put_u64(scratch, credit_offset, credit);
    put_u64(scratch, debit_offset, debit);
    put_u64(scratch, fee_offset, protocol_fee);
    put_u64(scratch, 304, next_id);
    let next = cursor.used;
    let after = IndexedMarket::load(&scratch[..next], market)?;
    after.validate_ordinary()?;
    let floors = after.floors()?;
    let mut projected = request.vaults;
    let output = if request.bid { quote } else { request.fill };
    let input = if request.bid { request.fill } else { quote };
    projected[side] = projected[side]
        .checked_sub(output)
        .ok_or(StateError::Unauthorized)?;
    projected[asset] = projected[asset]
        .checked_add(input)
        .ok_or(StateError::Corrupt)?;
    if projected[0] < floors[0] || projected[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let prepared = before_write(&view, &after)?;
    Ok((
        ActiveResult {
            used: next,
            quote,
            floors,
            epochs,
        },
        prepared,
    ))
}

/// Convert ordinary free custody into a funded passive range.
pub fn open_range(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    identity: SeatIdentity,
    range: hybrid_engine::range_position::RangePosition,
    vaults: [u64; 2],
) -> Result<(usize, [u64; 2]), StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let seat = view.authenticated_seat(identity)?;
    let index = usize::from(identity.index);
    if view.row(Record::Range, index)?.is_some() {
        return Err(StateError::Full);
    }
    let (base, quote) = range
        .required_deposit(view.sqrt_price())
        .map_err(|_| StateError::InvalidAsk)?;
    if base == 0 && quote == 0 {
        return Err(StateError::InvalidAsk);
    }
    let floors = view.floors()?;
    if vaults[0] < floors[0] || vaults[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let amounts = [base, quote];
    let mut free = [0; 2];
    let mut custody = [0; 2];
    let mut pool = [0; 2];
    let mut liquidity = range.liquidity;
    for i in 0..view.count {
        if let Some(row) = view.row(Record::Range, i)? {
            liquidity = liquidity
                .checked_add(get_u128(row, 32))
                .ok_or(StateError::Corrupt)?;
        }
    }
    for (a, amount) in amounts.into_iter().enumerate() {
        free[a] = get_u64(view.data, seat + 40 + a * 16)
            .checked_sub(amount)
            .ok_or(StateError::Unauthorized)?;
        custody[a] = get_u64(view.data, 176 + a * 8)
            .checked_sub(amount)
            .ok_or(StateError::Unauthorized)?;
        pool[a] = get_u64(view.data, 256 + a * 8)
            .checked_add(amount)
            .ok_or(StateError::Corrupt)?;
    }
    let mut row = [0; HOT_PASSIVE_ROW];
    put_u128(&mut row, 0, range.lower_sqrt_price_x64);
    put_u128(&mut row, 16, range.upper_sqrt_price_x64);
    put_u128(&mut row, 32, range.liquidity);
    put_u64(&mut row, 48, base);
    put_u64(&mut row, 56, quote);
    let next = edit_row(data, used, market, Record::Range, index, Some(&row))?;
    for a in 0..2 {
        put_u64(data, seat + 40 + a * 16, free[a]);
        put_u64(data, 176 + a * 8, custody[a]);
        put_u64(data, 256 + a * 8, pool[a]);
    }
    Ok((next, amounts))
}

/// Return the range's current principal and attributed fees to free
/// custody. No external token payout is authorized by redemption.
pub fn redeem_range(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    identity: SeatIdentity,
    vaults: [u64; 2],
) -> Result<(usize, [u64; 2]), StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let seat = view.authenticated_seat(identity)?;
    let index = usize::from(identity.index);
    let row = view
        .row(Record::Range, index)?
        .ok_or(StateError::NotFound)?;
    let floors = view.floors()?;
    if vaults[0] < floors[0] || vaults[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let mut amounts = [0; 2];
    let mut free = [0; 2];
    let mut custody = [0; 2];
    let mut pool = [0; 2];
    for (a, amount) in amounts.iter_mut().enumerate() {
        *amount = get_u64(row, 48 + a * 8)
            .checked_add(get_u64(row, 64 + a * 8))
            .ok_or(StateError::Corrupt)?;
        free[a] = get_u64(view.data, seat + 40 + a * 16)
            .checked_add(*amount)
            .ok_or(StateError::Corrupt)?;
        custody[a] = get_u64(view.data, 176 + a * 8)
            .checked_add(*amount)
            .ok_or(StateError::Corrupt)?;
        pool[a] = get_u64(view.data, 256 + a * 8)
            .checked_sub(*amount)
            .ok_or(StateError::Corrupt)?;
    }
    let next = edit_row(data, used, market, Record::Range, index, None)?;
    for a in 0..2 {
        put_u64(data, seat + 40 + a * 16, free[a]);
        put_u64(data, 176 + a * 8, custody[a]);
        put_u64(data, 256 + a * 8, pool[a]);
    }
    Ok((next, amounts))
}

impl IndexedMarket<'_> {
    fn active_edge(&self, buy: bool) -> Result<(Option<u128>, u64), StateError> {
        let spot =
            hybrid_engine::spot_price_x64(self.sqrt_price()).map_err(|_| StateError::InvalidAsk)?;
        let rows = self.count * MULTI_ORDER_SLOTS;
        let start = if buy { 0 } else { rows };
        let mut best: Option<u128> = None;
        let mut eligible = 0u64;
        for i in start..start + rows {
            let Some(row) = self.row(Record::Order, i)? else {
                continue;
            };
            let price = get_u128(row, 0);
            best = Some(match best {
                None => price,
                Some(old) if buy => old.min(price),
                Some(old) => old.max(price),
            });
            if (buy && price <= spot) || (!buy && price >= spot) {
                checked_accumulate(&mut eligible, get_u64(row, 32))?;
            }
        }
        Ok((best, eligible))
    }

    // Materialize only the at-most-eight occupied passive positions for
    // the existing segmented pricing engine, never the entire market.
    fn passive_book(
        &self,
    ) -> Result<(crate::passive_segments::SegmentedPool, Vec<usize>), StateError> {
        use crate::passive::PassivePool;
        use crate::passive_segments::{RangeClaim, SegmentedPool};
        use hybrid_engine::range_position::RangePosition;
        let mut pool = PassivePool::default();
        let mut positions = Vec::with_capacity(self.count);
        let mut offsets = Vec::with_capacity(self.count);
        for i in 0..self.count {
            let Some(row) = self.row(Record::Range, i)? else {
                continue;
            };
            let p = RangeClaim {
                range: RangePosition {
                    lower_sqrt_price_x64: get_u128(row, 0),
                    upper_sqrt_price_x64: get_u128(row, 16),
                    liquidity: get_u128(row, 32),
                },
                base: get_u64(row, 48),
                quote: get_u64(row, 56),
                base_fees: get_u64(row, 64),
                quote_fees: get_u64(row, 72),
            };
            pool.total_liquidity = pool
                .total_liquidity
                .checked_add(p.range.liquidity)
                .ok_or(StateError::Corrupt)?;
            checked_accumulate(&mut pool.base_reserve, p.base)?;
            checked_accumulate(&mut pool.quote_reserve, p.quote)?;
            checked_accumulate(&mut pool.accrued_base_fees, p.base_fees)?;
            checked_accumulate(&mut pool.accrued_quote_fees, p.quote_fees)?;
            positions.push(p);
            offsets.push(self.locate(Record::Range, i)?.1);
        }
        let book = SegmentedPool { pool, positions };
        book.verify().map_err(|_| StateError::Corrupt)?;
        Ok((book, offsets))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveRequest {
    pub buy: bool,
    pub gross: u64,
    pub min_out: u64,
    pub vaults: [u64; 2],
}

/// Standalone passive execution cannot bypass any active order on the
/// executable side. This is a state-only transition.
pub fn swap_passive(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: PassiveRequest,
) -> Result<(crate::passive_execution::PricedSegment, [u64; 2]), StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    if view.active_edge(request.buy)?.0.is_some() {
        return Err(StateError::InvalidAsk);
    }
    passive_segment(data, used, market, request)
}

// Private segment helper, only reached through guarded standalone or
// mixed execution. Prepare all fallible calculations before mutation.
fn passive_segment(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: PassiveRequest,
) -> Result<(crate::passive_execution::PricedSegment, [u64; 2]), StateError> {
    use crate::passive_execution::{apply_priced_segment, Direction};
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let old = view.floors()?;
    if request.vaults[0] < old[0] || request.vaults[1] < old[1] {
        return Err(StateError::Unauthorized);
    }
    let (mut book, offsets) = view.passive_book()?;
    let mut sqrt = view.sqrt_price();
    let result = apply_priced_segment(
        &mut book,
        &mut sqrt,
        if request.buy {
            Direction::BuyBase
        } else {
            Direction::SellBase
        },
        request.gross,
        100,
        request.min_out,
    )
    .map_err(|_| StateError::InvalidAsk)?;
    let input = usize::from(request.buy);
    let output = 1 - input;
    let totals = [
        book.pool
            .base_reserve
            .checked_add(book.pool.accrued_base_fees)
            .ok_or(StateError::Corrupt)?,
        book.pool
            .quote_reserve
            .checked_add(book.pool.accrued_quote_fees)
            .ok_or(StateError::Corrupt)?,
    ];
    let mut floors = [0; 2];
    for (a, floor) in floors.iter_mut().enumerate() {
        *floor = old[a]
            .checked_sub(get_u64(view.data, 256 + a * 8))
            .and_then(|n| n.checked_add(totals[a]))
            .ok_or(StateError::Corrupt)?;
    }
    let mut projected = request.vaults;
    projected[input] = projected[input]
        .checked_add(request.gross)
        .ok_or(StateError::Corrupt)?;
    projected[output] = projected[output]
        .checked_sub(result.output)
        .ok_or(StateError::Unauthorized)?;
    if floors[input]
        != old[input]
            .checked_add(request.gross)
            .ok_or(StateError::Corrupt)?
        || floors[output]
            != old[output]
                .checked_sub(result.output)
                .ok_or(StateError::Corrupt)?
        || projected[0] < floors[0]
        || projected[1] < floors[1]
    {
        return Err(StateError::Unauthorized);
    }
    // Existing engine preserves the position ordering and count.
    // No fallible calculations or changes of geometry remain.
    put_u128(data, SQRT_OFFSET, sqrt);
    for (offset, p) in offsets.into_iter().zip(book.positions) {
        for (j, value) in [p.base, p.quote, p.base_fees, p.quote_fees]
            .into_iter()
            .enumerate()
        {
            put_u64(data, offset + 48 + j * 8, value);
        }
    }
    put_u64(data, 256, totals[0]);
    put_u64(data, 264, totals[1]);
    Ok((result, floors))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixedRequest<'a> {
    pub buy: bool,
    pub legs: &'a [HotMixedLeg],
    pub max_input: u64,
    pub min_output: u64,
    pub vaults: [u64; 2],
}

/// Atomically replay a bounded mixed route against compact scratch.
/// Two caller-owned buffers are reused across all legs. No layout-6
/// reconstruction or intermediate token CPI. The future processor
/// must authenticate and settle the aggregate external amounts.
pub fn execute_mixed(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: MixedRequest<'_>,
    scratch: &mut [u8],
    transition: &mut [u8],
) -> Result<(usize, HotMixedResult), StateError> {
    if request.legs.len() < 2
        || request.legs.len() > 4
        || request.max_input == 0
        || request.min_output == 0
        || !request
            .legs
            .iter()
            .any(|l| matches!(l, HotMixedLeg::Active { .. }))
        || !request
            .legs
            .iter()
            .any(|l| matches!(l, HotMixedLeg::Passive { .. }))
    {
        return Err(StateError::InvalidAsk);
    }
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_ordinary()?;
    let old = view.floors()?;
    if request.vaults[0] < old[0] || request.vaults[1] < old[1] {
        return Err(StateError::Unauthorized);
    }
    scratch
        .get_mut(..used)
        .ok_or(StateError::BufferSize)?
        .copy_from_slice(view.data);
    let mut next = used;
    let input = usize::from(request.buy);
    let output = 1 - input;
    let mut projected = request.vaults;
    let mut total_in = 0u64;
    let mut total_out = 0u64;
    let mut epochs = Vec::with_capacity(HOT_LAZY_EPOCHS);
    for leg in request.legs {
        let view = IndexedMarket::load(&scratch[..next], market)?;
        let (best, eligible) = view.active_edge(request.buy)?;
        let (spent, received, floors) = match *leg {
            HotMixedLeg::Active { base } => {
                if base == 0 || base > eligible {
                    return Err(StateError::InvalidAsk);
                }
                let result = execute_active(
                    scratch,
                    next,
                    market,
                    ActiveRequest {
                        bid: !request.buy,
                        fill: base,
                        limit: if request.buy { u64::MAX } else { 1 },
                        vaults: projected,
                    },
                    transition,
                )?;
                next = result.used;
                epochs.extend(result.epochs);
                if request.buy {
                    (result.quote, base, result.floors)
                } else {
                    (base, result.quote, result.floors)
                }
            }
            HotMixedLeg::Passive { gross } => {
                if gross == 0 || eligible != 0 {
                    return Err(StateError::InvalidAsk);
                }
                let (priced, floors) = passive_segment(
                    scratch,
                    next,
                    market,
                    PassiveRequest {
                        buy: request.buy,
                        gross,
                        min_out: 1,
                        vaults: projected,
                    },
                )?;
                let view = IndexedMarket::load(&scratch[..next], market)?;
                let end = hybrid_engine::spot_price_x64(view.sqrt_price())
                    .map_err(|_| StateError::InvalidAsk)?;
                if best.is_some_and(|p| if request.buy { end > p } else { end < p }) {
                    return Err(StateError::InvalidAsk);
                }
                (gross, priced.output, floors)
            }
        };
        checked_accumulate(&mut total_in, spent)?;
        checked_accumulate(&mut total_out, received)?;
        if total_in > request.max_input {
            return Err(StateError::Unauthorized);
        }
        projected[input] = projected[input]
            .checked_add(spent)
            .ok_or(StateError::Corrupt)?;
        projected[output] = projected[output]
            .checked_sub(received)
            .ok_or(StateError::Unauthorized)?;
        if projected[0] < floors[0] || projected[1] < floors[1] {
            return Err(StateError::Unauthorized);
        }
    }
    if total_out < request.min_output {
        return Err(StateError::Unauthorized);
    }
    let view = IndexedMarket::load(&scratch[..next], market)?;
    view.validate_ordinary()?;
    let floors = view.floors()?;
    if floors[input]
        != old[input]
            .checked_add(total_in)
            .ok_or(StateError::Corrupt)?
        || floors[output]
            != old[output]
                .checked_sub(total_out)
                .ok_or(StateError::Corrupt)?
        || projected[0] < floors[0]
        || projected[1] < floors[1]
    {
        return Err(StateError::Corrupt);
    }
    if next > data.len() {
        return Err(StateError::BufferSize);
    }
    data[..next].copy_from_slice(&scratch[..next]);
    if next < used {
        data[next..used].fill(0);
    }
    Ok((
        next,
        HotMixedResult {
            input: total_in,
            output: total_out,
            floors,
            epochs,
        },
    ))
}

/// Direct indexed claim transition. This does not perform token CPIs,
/// authenticate signer flags, or resize the account; it is a state
/// transition for a future authenticated processor. The exclusive
/// buffer must be persisted at the returned logical length.
/// Historical roster rows remain intact for replay detection. Only
/// the pending row, claim bitmap and matching counters change.
pub fn claim(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: HotBatchClaim,
    vaults: [u64; 2],
) -> Result<(usize, HotBatchPayout), StateError> {
    // The batch transition authenticates the complete indexed header itself.
    // Dispatch on the bounded layout byte without loading the same view twice.
    if data.get(..used).and_then(|bytes| bytes.get(296)) == Some(&DERIVED_PENDING_LAYOUT) {
        let mut payouts = [HotBatchPayout {
            asset: 0,
            amount: 0,
            floors: [0, 0],
        }];
        let next = claim_batch(data, used, market, &[request], vaults, &mut payouts)?;
        return Ok((next, payouts[0]));
    }
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    view.validate_liabilities()?;
    let index = usize::from(request.index);
    if index >= view.count || request.epoch == 0 || request.generation == 0 {
        return Err(StateError::Corrupt);
    }
    let mut found = None;
    for slot in 0..HOT_LAZY_EPOCHS {
        if let Some(epoch) = view.row(Record::Epoch, slot)? {
            if get_u64(epoch, 0) == request.epoch {
                found = Some((slot, epoch));
                break;
            }
        }
    }
    let (slot, epoch) = found.ok_or(StateError::NotFound)?;
    let row = view
        .row(Record::EpochRow(slot), index)?
        .ok_or(StateError::InvalidOwner)?;
    let claimed = get_u64(epoch, 48);
    let bit = 1u64 << index;
    if claimed & bit != 0
        || request.owner == [0; 32]
        || row[..32] != request.owner
        || get_u64(row, 32) != request.generation
    {
        return Err(StateError::InvalidOwner);
    }
    let side = usize::from(epoch[8]);
    let asset = 1 - side;
    let spent = get_u64(row, 56);
    let amount = get_u64(row, 64);
    let mut floors = view.floors()?;
    if vaults[0] < floors[0] || vaults[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let credit_offset = 192 + asset * 8;
    let debit_offset = 272 + side * 8;
    let credit = get_u64(view.data, credit_offset)
        .checked_sub(amount)
        .ok_or(StateError::Corrupt)?;
    let debit = get_u64(view.data, debit_offset)
        .checked_sub(spent)
        .ok_or(StateError::Corrupt)?;
    let pending = view
        .row(Record::Pending, index)?
        .ok_or(StateError::Corrupt)?;
    let mut next_pending: [u8; 16] = pending.try_into().map_err(|_| StateError::Corrupt)?;
    let balance = get_u64(pending, side * 8)
        .checked_sub(spent)
        .ok_or(StateError::Corrupt)?;
    put_u64(&mut next_pending, side * 8, balance);
    floors[asset] = floors[asset]
        .checked_sub(amount)
        .ok_or(StateError::Corrupt)?;
    // Stage all offsets before mutation. Pending is before every epoch,
    // so deletion shifts the epoch header by exactly 16 bytes.
    let (_, pending_offset, _) = view.locate(Record::Pending, index)?;
    let (_, epoch_offset, _) = view.locate(Record::Epoch, slot)?;
    let remove = hot_all_zero(&next_pending);
    let pending_mask = view.masks[2] & !(1u32 << index);
    let (next_used, next_epoch) = if remove {
        (used - 16, epoch_offset - 16)
    } else {
        (used, epoch_offset)
    };
    // No fallible work after this point.
    if remove {
        data.copy_within(pending_offset + 16..used, pending_offset);
        data[next_used..used].fill(0);
        let m = mask_at(2);
        data[m..m + 4].copy_from_slice(&pending_mask.to_le_bytes());
    } else {
        data[pending_offset..pending_offset + 16].copy_from_slice(&next_pending);
    }
    put_u64(data, credit_offset, credit);
    put_u64(data, debit_offset, debit);
    put_u64(data, next_epoch + 48, claimed | bit);
    Ok((
        next_used,
        HotBatchPayout {
            asset: asset as u8,
            amount,
            floors,
        },
    ))
}

/// Atomic indexed batch claims, without decoding or copying the market.
/// Plan on the original immutable view, accumulating bounded per-seat
/// debits, per-epoch claim masks and per-asset credits. No writes until
/// every row and both vault floors have passed. Historical rows remain
/// intact. The caller must authenticate all signers and destinations and
/// perform the actual token transfers atomically.
pub fn claim_batch(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    requests: &[HotBatchClaim],
    vaults: [u64; 2],
    payouts: &mut [HotBatchPayout],
) -> Result<usize, StateError> {
    claim_batch_inner(data, used, market, requests, vaults, payouts, |_, _| Ok(()))
        .map(|(len, ())| len)
}

/// Runtime account observations, not instruction data. A batch can
/// only shrink, so no growth cap or sponsor signature is required.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClaimRentObservation {
    pub sponsor: [u8; 32],
    pub market_lamports: u64,
    pub sponsor_lamports: u64,
}

/// Atomically apply a batch and calculate its rent refund. The caller
/// supplies the actual Rent sysvar minimum function and authenticated
/// account observations. Unlike general rent planning, this operation
/// cannot accept arbitrary next-state bytes. Ordinary custody and the
/// journal are reconciled before writes; only claim bits, checked
/// counters and pending compaction change. Rent errors leave the
/// market and payout outputs unchanged.
#[allow(clippy::too_many_arguments)]
pub fn claim_batch_with_rent(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    requests: &[HotBatchClaim],
    vaults: [u64; 2],
    payouts: &mut [HotBatchPayout],
    observation: ClaimRentObservation,
    rent_minimum: impl Fn(usize) -> u64,
) -> Result<(usize, RentPlan), StateError> {
    // M86-style scalar accounting for a fixed-length derived claim.
    // The generic batch route remains the reference for multiple claims
    // and for layouts whose pending section can shrink.
    if requests.len() == 1
        && payouts.len() == 1
        && data.get(..used).and_then(|bytes| bytes.get(296)) == Some(&DERIVED_PENDING_LAYOUT)
    {
        let (payout, plan) = claim_derived_one_with_rent(
            data,
            used,
            market,
            requests[0],
            vaults,
            observation,
            rent_minimum,
        )?;
        payouts[0] = payout;
        return Ok((used, plan));
    }
    claim_batch_inner(
        data,
        used,
        market,
        requests,
        vaults,
        payouts,
        |view, next_len| {
            view.validate_active()?;
            if view.sponsor() != observation.sponsor || next_len > used {
                return Err(StateError::Corrupt);
            }
            plan_rent_amounts(
                used,
                next_len,
                RentObservation {
                    market_lamports: observation.market_lamports,
                    sponsor_lamports: observation.sponsor_lamports,
                    old_minimum: rent_minimum(used),
                    new_minimum: rent_minimum(next_len),
                    growth_cap: 0,
                    sponsor_signed: false,
                },
            )
        },
    )
}

// A derived claim only modifies one claim mask and two aggregate
// counters. Reconcile all liabilities and active locks before writing;
// the exact unchanged geometry proves the rent plan cannot resize.
fn claim_derived_one_with_rent(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    request: HotBatchClaim,
    vaults: [u64; 2],
    observation: ClaimRentObservation,
    rent_minimum: impl Fn(usize) -> u64,
) -> Result<(HotBatchPayout, RentPlan), StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    if view.data[296] != DERIVED_PENDING_LAYOUT || view.sponsor() != observation.sponsor {
        return Err(StateError::Corrupt);
    }
    // Active validation subsumes the occupied seat/order zero-row scan
    // performed by standalone liability validation.
    let (_, pending) = view.reconcile_journal_and_pending()?;
    view.validate_active()?;
    let index = usize::from(request.index);
    if index >= view.count || request.epoch == 0 || request.generation == 0 {
        return Err(StateError::Corrupt);
    }
    let mut found = None;
    for slot in 0..HOT_LAZY_EPOCHS {
        if let Some(epoch) = view.row(Record::Epoch, slot)? {
            if get_u64(epoch, 0) == request.epoch {
                found = Some((slot, epoch));
                break;
            }
        }
    }
    let (slot, epoch) = found.ok_or(StateError::NotFound)?;
    let row = view
        .row(Record::EpochRow(slot), index)?
        .ok_or(StateError::InvalidOwner)?;
    let bit = 1u64 << index;
    let claimed = get_u64(epoch, 48);
    if claimed & bit != 0
        || request.owner == [0; 32]
        || row[..32] != request.owner
        || get_u64(row, 32) != request.generation
    {
        return Err(StateError::InvalidOwner);
    }
    let side = usize::from(epoch[8]);
    let spent = get_u64(row, 56);
    let amount = get_u64(row, 64);
    pending[index][side]
        .checked_sub(spent)
        .ok_or(StateError::Corrupt)?;
    let epoch_offset = view.locate(Record::Epoch, slot)?.1;
    let mut floors = view.floors()?;
    if vaults[0] < floors[0] || vaults[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let minimum = rent_minimum(used);
    let plan = plan_rent_amounts(
        used,
        used,
        RentObservation {
            market_lamports: observation.market_lamports,
            sponsor_lamports: observation.sponsor_lamports,
            old_minimum: minimum,
            new_minimum: minimum,
            growth_cap: 0,
            sponsor_signed: false,
        },
    )?;
    // Dispatch once on the authenticated journal side, as in M86.
    let payout = match side {
        0 => claim_derived_accounting::<0>(
            data,
            epoch_offset,
            claimed | bit,
            spent,
            amount,
            &mut floors,
        ),
        1 => claim_derived_accounting::<1>(
            data,
            epoch_offset,
            claimed | bit,
            spent,
            amount,
            &mut floors,
        ),
        _ => Err(StateError::Corrupt),
    }?;
    Ok((payout, plan))
}

#[inline]
fn claim_derived_accounting<const SIDE: usize>(
    data: &mut [u8],
    epoch_offset: usize,
    claimed: u64,
    spent: u64,
    amount: u64,
    floors: &mut [u64; 2],
) -> Result<HotBatchPayout, StateError> {
    let asset = 1 - SIDE;
    let credit_offset = 192 + asset * 8;
    let debit_offset = 272 + SIDE * 8;
    let credit = get_u64(data, credit_offset)
        .checked_sub(amount)
        .ok_or(StateError::Corrupt)?;
    let debit = get_u64(data, debit_offset)
        .checked_sub(spent)
        .ok_or(StateError::Corrupt)?;
    floors[asset] = floors[asset]
        .checked_sub(amount)
        .ok_or(StateError::Corrupt)?;
    // Every fallible check precedes the first write.
    put_u64(data, credit_offset, credit);
    put_u64(data, debit_offset, debit);
    put_u64(data, epoch_offset + 48, claimed);
    Ok(HotBatchPayout {
        asset: asset as u8,
        amount,
        floors: *floors,
    })
}

fn claim_batch_inner<T>(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    requests: &[HotBatchClaim],
    vaults: [u64; 2],
    payouts: &mut [HotBatchPayout],
    before_write: impl FnOnce(&IndexedMarket<'_>, usize) -> Result<T, StateError>,
) -> Result<(usize, T), StateError> {
    if requests.is_empty()
        || requests.len() > HOT_BATCH_CLAIM_MAX
        || payouts.len() != requests.len()
    {
        return Err(StateError::Corrupt);
    }
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    let (_, mut pending) = view.validate_liabilities_and_pending()?;
    let derived = view.data[296] == DERIVED_PENDING_LAYOUT;
    let mut floors = view.floors()?;
    if vaults[0] < floors[0] || vaults[1] < floors[1] {
        return Err(StateError::Unauthorized);
    }
    let mut credits = [get_u64(view.data, 192), get_u64(view.data, 200)];
    let mut debits = [get_u64(view.data, 272), get_u64(view.data, 280)];
    let mut claimed = [0u64; HOT_LAZY_EPOCHS];
    let mut epoch_offsets = [0usize; HOT_LAZY_EPOCHS];
    let mut ids = [0u64; HOT_LAZY_EPOCHS];
    let mut sides = [0usize; HOT_LAZY_EPOCHS];
    let pending_mask = view.masks[2];
    let mut changed_epochs = 0u32;
    let mut next_mask = pending_mask;
    for (slot, id) in ids.iter_mut().enumerate() {
        if let Some(epoch) = view.row(Record::Epoch, slot)? {
            *id = get_u64(epoch, 0);
            claimed[slot] = get_u64(epoch, 48);
            sides[slot] = usize::from(epoch[8]);
            epoch_offsets[slot] = view.locate(Record::Epoch, slot)?.1;
        }
    }
    let mut staged = [HotBatchPayout {
        asset: 0,
        amount: 0,
        floors: [0, 0],
    }; HOT_BATCH_CLAIM_MAX];
    for (j, request) in requests.iter().enumerate() {
        let index = usize::from(request.index);
        if index >= view.count || request.epoch == 0 || request.generation == 0 {
            return Err(StateError::Corrupt);
        }
        let slot = ids
            .iter()
            .position(|id| *id == request.epoch)
            .ok_or(StateError::NotFound)?;
        let row = view
            .row(Record::EpochRow(slot), index)?
            .ok_or(StateError::InvalidOwner)?;
        let bit = 1u64 << index;
        if claimed[slot] & bit != 0
            || request.owner == [0; 32]
            || row[..32] != request.owner
            || get_u64(row, 32) != request.generation
        {
            return Err(StateError::InvalidOwner);
        }
        let side = sides[slot];
        let asset = 1 - side;
        let spent = get_u64(row, 56);
        let amount = get_u64(row, 64);
        credits[asset] = credits[asset]
            .checked_sub(amount)
            .ok_or(StateError::Corrupt)?;
        debits[side] = debits[side].checked_sub(spent).ok_or(StateError::Corrupt)?;
        pending[index][side] = pending[index][side]
            .checked_sub(spent)
            .ok_or(StateError::Corrupt)?;
        floors[asset] = floors[asset]
            .checked_sub(amount)
            .ok_or(StateError::Corrupt)?;
        claimed[slot] |= bit;
        changed_epochs |= 1 << slot;
        if pending[index] == [0, 0] {
            next_mask &= !(1u32 << index);
        }
        staged[j] = HotBatchPayout {
            asset: asset as u8,
            amount,
            floors,
        };
    }
    // Offsets are from the validated pre-state. First update epoch bits
    // at their original positions, then compact the pending section once.
    // Every deletion is before every epoch; the whole suffix moves as
    // one contiguous region. There is no fallible work after this point.
    let pending_start = view.starts[2];
    let pending_end = view.starts[3];
    let removed = (pending_mask & !next_mask).count_ones() as usize * 16;
    let next_used = used - removed;
    let prepared = before_write(&view, next_used)?;
    for (slot, bits) in claimed.iter().enumerate() {
        if changed_epochs & (1 << slot) != 0 {
            put_u64(data, epoch_offsets[slot] + 48, *bits);
        }
    }
    if !derived {
        let mut dest = pending_start;
        for (i, amounts) in pending.iter().enumerate() {
            if next_mask & (1 << i) != 0 {
                put_u64(data, dest, amounts[0]);
                put_u64(data, dest + 8, amounts[1]);
                dest += 16;
            }
        }
        data.copy_within(pending_end..used, dest);
        data[next_used..used].fill(0);
        let m = mask_at(2);
        data[m..m + 4].copy_from_slice(&next_mask.to_le_bytes());
    }
    for asset in 0..2 {
        put_u64(data, 192 + asset * 8, credits[asset]);
        put_u64(data, 272 + asset * 8, debits[asset]);
    }
    payouts.copy_from_slice(&staged[..requests.len()]);
    Ok((next_used, prepared))
}

/// Storage edit only, for exclusively owned transition scratch or an
/// already resized account in a future authenticated transaction. 'used'
/// is the exact logical length; capacity tail is disposable. All errors
/// leave the buffer unchanged. A new row shifts only the packed suffix;
/// replacement of an existing row changes only that row. No implicit
/// rent transfer, CPI, owner check or financial authorization.
pub fn edit_row(
    data: &mut [u8],
    used: usize,
    market: &[u8; 32],
    record: Record,
    index: usize,
    row: Option<&[u8]>,
) -> Result<usize, StateError> {
    let view = IndexedMarket::load(data.get(..used).ok_or(StateError::BufferSize)?, market)?;
    let mut cursor = EditCursor::new(&view);
    cursor.edit(data, record, index, row)
}

// Private, transition-scoped geometry. Never construct from instruction
// data or persist it. Starts/masks are copied from a fully checked view
// and updated after each successful packed edit. The scratch buffer is
// exclusively owned by the transition; all shape mutations go through
// edit(). The final financial proof still reloads the serialized bytes.
struct EditCursor {
    count: usize,
    masks: [u32; SECTIONS],
    starts: [usize; SECTIONS],
    used: usize,
}

impl EditCursor {
    fn new(view: &IndexedMarket<'_>) -> Self {
        Self {
            count: view.count,
            masks: view.masks,
            starts: view.starts,
            used: view.data.len(),
        }
    }

    fn view<'a>(&self, data: &'a [u8]) -> Result<IndexedMarket<'a>, StateError> {
        Ok(IndexedMarket {
            data: data.get(..self.used).ok_or(StateError::BufferSize)?,
            count: self.count,
            masks: self.masks,
            starts: self.starts,
        })
    }

    // Private staged transition only. All occupied orders were validated
    // before staging; partial fills preserve their nonzero records.
    // Compact the order section once, then move the entire suffix once.
    fn remove_orders(&mut self, data: &mut [u8], remove: u32) -> Result<(), StateError> {
        if remove == 0 {
            return Ok(());
        }
        let mask = self.masks[1];
        if remove & !mask != 0 || self.used > data.len() {
            return Err(StateError::Corrupt);
        }
        let start = self.starts[1];
        let end = self.starts[2];
        let width = remove.count_ones() as usize * ORDER;
        let next = self.used - width;
        let mut occupied = mask;
        let mut src = start;
        let mut dest = start;
        while occupied != 0 {
            let bit = 1u32 << occupied.trailing_zeros();
            occupied &= occupied - 1;
            if remove & bit == 0 {
                if src != dest {
                    data.copy_within(src..src + ORDER, dest);
                }
                dest += ORDER;
            }
            src += ORDER;
        }
        data.copy_within(end..self.used, dest);
        data[next..self.used].fill(0);
        let mask = mask & !remove;
        let m = mask_at(1);
        data[m..m + 4].copy_from_slice(&mask.to_le_bytes());
        self.masks[1] = mask;
        for start in &mut self.starts[2..] {
            *start -= width;
        }
        self.used = next;
        Ok(())
    }

    // Insert a complete newly allocated epoch roster in rank order.
    // Only the private staged active transition calls this helper.
    fn insert_roster(
        &mut self,
        data: &mut [u8],
        slot: usize,
        mask: u32,
        rows: &[[u8; HOT_LAZY_ROW]; 8],
    ) -> Result<(), StateError> {
        if slot >= HOT_LAZY_EPOCHS
            || mask == 0
            || mask & !mask_limit(self.count) != 0
            || self.masks[3] & (1 << slot) == 0
            || self.masks[4 + slot] != 0
        {
            return Err(StateError::Corrupt);
        }
        let section = 4 + slot;
        let width = HOT_LAZY_ROW * mask.count_ones() as usize;
        let next = self.used.checked_add(width).ok_or(StateError::Full)?;
        if next > data.len() || next > MAX_INDEXED_BYTES {
            return Err(StateError::BufferSize);
        }
        for (i, row) in rows.iter().enumerate() {
            if mask & (1 << i) != 0 && hot_all_zero(row) {
                return Err(StateError::Corrupt);
            }
        }
        let start = self.starts[section];
        data.copy_within(start..self.used, start + width);
        let mut offset = start;
        for (i, row) in rows.iter().enumerate() {
            if mask & (1 << i) != 0 {
                data[offset..offset + HOT_LAZY_ROW].copy_from_slice(row);
                offset += HOT_LAZY_ROW;
            }
        }
        let m = mask_at(section);
        data[m..m + 4].copy_from_slice(&mask.to_le_bytes());
        self.masks[section] = mask;
        for start in &mut self.starts[section + 1..] {
            *start += width;
        }
        self.used = next;
        Ok(())
    }

    fn edit(
        &mut self,
        data: &mut [u8],
        record: Record,
        index: usize,
        row: Option<&[u8]>,
    ) -> Result<usize, StateError> {
        let used = self.used;
        let view = self.view(data)?;
        let (section, offset, present) = view.locate(record, index)?;
        let width = WIDTHS[section];
        if let Some(value) = row {
            if record == Record::Pending && view.data[296] == DERIVED_PENDING_LAYOUT {
                return Err(StateError::Corrupt);
            }
            if value.len() != width || hot_all_zero(value) {
                return Err(StateError::Corrupt);
            }
            if let Record::EpochRow(slot) = record {
                if view.masks[3] & (1 << slot) == 0 {
                    return Err(StateError::Corrupt);
                }
            }
        } else if record == Record::Epoch && view.masks[4 + index] != 0 {
            return Err(StateError::Corrupt);
        }
        // Reject an already corrupt target instead of silently repairing it.
        view.row(record, index)?;
        let mask = view.masks[section];
        let bit = 1u32 << index;
        let next = match (present, row.is_some()) {
            (false, true) => used.checked_add(width).ok_or(StateError::Full)?,
            (true, false) => used - width,
            _ => used,
        };
        if next > data.len() || next > MAX_INDEXED_BYTES {
            return Err(StateError::BufferSize);
        }
        // Nothing fallible follows the first write.
        match (present, row) {
            (true, Some(value)) => data[offset..offset + width].copy_from_slice(value),
            (false, Some(value)) => {
                data.copy_within(offset..used, offset + width);
                data[offset..offset + width].copy_from_slice(value);
            }
            (true, None) => {
                data.copy_within(offset + width..used, offset);
                data[next..used].fill(0);
            }
            (false, None) => return Ok(used),
        }
        let mask = if row.is_some() {
            mask | bit
        } else {
            mask & !bit
        };
        let m = mask_at(section);
        data[m..m + 4].copy_from_slice(&mask.to_le_bytes());
        self.masks[section] = mask;
        if next != used {
            for start in &mut self.starts[section + 1..] {
                if next > used {
                    *start += width;
                } else {
                    *start -= width;
                }
            }
            self.used = next;
        }
        Ok(next)
    }
}

/// Reference import for parity tests and future explicit migration
/// tooling. Not an instruction and never used by direct row access.
/// Output is scratch and may be modified on error.
pub fn import_fixed(
    fixed: &mut [u8],
    market: &[u8; 32],
    sponsor: &[u8; 32],
    output: &mut [u8],
) -> Result<usize, StateError> {
    let count = HotPassiveMarket::load(fixed, market)?.seat_count_for_batch();
    if !(1..=8).contains(&count) || *sponsor == [0; 32] || sponsor == market {
        return Err(StateError::Corrupt);
    }
    let head = output
        .get_mut(..INDEXED_HEADER_BYTES)
        .ok_or(StateError::BufferSize)?;
    head.fill(0);
    head[..HEADER].copy_from_slice(&fixed[..HEADER]);
    head[296] = LAYOUT;
    head[SPONSOR_OFFSET..SQRT_OFFSET].copy_from_slice(sponsor);
    let suffix = hot_lazy_bytes(count)?;
    head[SQRT_OFFSET..MASK_OFFSET].copy_from_slice(&fixed[suffix..suffix + 16]);
    let orders = HEADER + count * SEAT;
    let pending = orders + count * 2 * MULTI_ORDER_SLOTS * ORDER;
    let epochs = pending + count * 16;
    let epoch_width = HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW;
    let mut used = INDEXED_HEADER_BYTES;
    for (record, start, width, rows, stride) in [
        (Record::Seat, HEADER, SEAT, count, SEAT),
        (
            Record::Order,
            orders,
            ORDER,
            count * 2 * MULTI_ORDER_SLOTS,
            ORDER,
        ),
        (Record::Pending, pending, 16, count, 16),
        (
            Record::Epoch,
            epochs,
            HOT_LAZY_EPOCH_HEADER,
            HOT_LAZY_EPOCHS,
            epoch_width,
        ),
        (
            Record::Range,
            suffix + 16,
            HOT_PASSIVE_ROW,
            count,
            HOT_PASSIVE_ROW,
        ),
    ] {
        for i in 0..rows {
            let row = &fixed[start + i * stride..start + i * stride + width];
            if !hot_all_zero(row) {
                used = edit_row(output, used, market, record, i, Some(row))?;
            }
        }
    }
    for slot in 0..HOT_LAZY_EPOCHS {
        for i in 0..count {
            let start = epochs + slot * epoch_width + HOT_LAZY_EPOCH_HEADER + i * HOT_LAZY_ROW;
            let row = &fixed[start..start + HOT_LAZY_ROW];
            if !hot_all_zero(row) {
                used = edit_row(output, used, market, Record::EpochRow(slot), i, Some(row))?;
            }
        }
    }
    IndexedMarket::load(&output[..used], market)?.validate_rows()?;
    Ok(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKET: [u8; 32] = [1; 32];
    const SPONSOR: [u8; 32] = [99; 32];

    fn fixture(count: usize) -> Vec<u8> {
        let mut fixed = vec![0; hot_passive_bytes(count).unwrap()];
        initialize_passive_market(
            &mut fixed,
            count,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            hybrid_engine::Q64,
        )
        .unwrap();
        fixed
    }

    fn check(fixed: &mut [u8]) -> usize {
        let mut bytes = vec![0; MAX_INDEXED_BYTES];
        let used = import_fixed(fixed, &MARKET, &SPONSOR, &mut bytes).unwrap();
        let view = IndexedMarket::load(&bytes[..used], &MARKET).unwrap();
        assert_eq!(view.sponsor(), &SPONSOR);
        let n = view.seat_count();
        let orders = HEADER + n * SEAT;
        let pending = orders + n * 2 * MULTI_ORDER_SLOTS * ORDER;
        let epochs = pending + n * 16;
        let stride = HOT_LAZY_EPOCH_HEADER + n * HOT_LAZY_ROW;
        let suffix = hot_lazy_bytes(n).unwrap();
        assert_eq!(view.sqrt_price(), get_u128(fixed, suffix));
        let mut sections = vec![
            (Record::Seat, HEADER, SEAT, n, SEAT),
            (Record::Order, orders, ORDER, n * 4, ORDER),
            (Record::Pending, pending, 16, n, 16),
            (Record::Epoch, epochs, HOT_LAZY_EPOCH_HEADER, 4, stride),
            (
                Record::Range,
                suffix + 16,
                HOT_PASSIVE_ROW,
                n,
                HOT_PASSIVE_ROW,
            ),
        ];
        for slot in 0..4 {
            sections.push((
                Record::EpochRow(slot),
                epochs + slot * stride + HOT_LAZY_EPOCH_HEADER,
                HOT_LAZY_ROW,
                n,
                HOT_LAZY_ROW,
            ));
        }
        for (record, start, width, count, stride) in sections {
            for i in 0..count {
                let row = &fixed[start + i * stride..start + i * stride + width];
                assert_eq!(
                    view.row(record, i).unwrap(),
                    (!hot_all_zero(row)).then_some(row)
                );
            }
        }
        used
    }

    // Test-only reference conversion. No runtime migration or
    // conversion instruction is exposed.
    fn derived_reference(data: &[u8]) -> Vec<u8> {
        let view = IndexedMarket::load(data, &MARKET).unwrap();
        view.validate_ordinary().unwrap();
        let mut compact = data.to_vec();
        compact.drain(view.starts[2]..view.starts[3]);
        compact[296] = DERIVED_PENDING_LAYOUT;
        let m = mask_at(2);
        compact[m..m + 4].fill(0);
        IndexedMarket::load(&compact, &MARKET)
            .unwrap()
            .validate_ordinary()
            .unwrap();
        compact
    }

    #[test]
    fn derived_pending_eight_maker_matches_layout_seven() {
        let q = hybrid_engine::Q64;
        let mut fixed = fixture(8);
        let mut vaults = [0, 0];
        {
            let mut m = HotPassiveMarket::load(&mut fixed, &MARKET).unwrap();
            for i in 0..8u16 {
                let owner = [7 + i as u8; 32];
                m.claim_seat(i, &owner).unwrap();
                m.credit(0, i, 1, &owner, 100, vaults).unwrap();
                vaults[0] += 100;
                m.place(false, i, 1, &owner, 100, q, q).unwrap();
            }
        }
        let mut legacy = vec![0; MAX_INDEXED_BYTES];
        let used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut legacy).unwrap();
        let mut derived = derived_reference(&legacy[..used]);
        derived.resize(MAX_INDEXED_BYTES, 0);
        let request = ActiveRequest {
            bid: false,
            fill: 800,
            limit: 808,
            vaults,
        };
        let mut scratch = vec![0; MAX_INDEXED_BYTES];
        let old = execute_active(&mut legacy, used, &MARKET, request, &mut scratch).unwrap();
        let new = execute_active(&mut derived, used, &MARKET, request, &mut scratch).unwrap();
        assert_eq!(old.used, new.used + 128);
        assert_eq!(new.used + 330, 2014);
        assert_eq!(
            (old.quote, old.floors, old.epochs),
            (new.quote, new.floors, new.epochs)
        );
        assert_eq!(&derived[..new.used], derived_reference(&legacy[..old.used]));
        let requests: Vec<_> = (0..8u16)
            .map(|index| HotBatchClaim {
                epoch: 1,
                index,
                generation: 1,
                owner: [7 + index as u8; 32],
            })
            .collect();
        let mut a = [HotBatchPayout {
            asset: 0,
            amount: 0,
            floors: [0, 0],
        }; 8];
        let mut b = a;
        let len = claim_batch(
            &mut legacy,
            old.used,
            &MARKET,
            &requests,
            old.floors,
            &mut a,
        )
        .unwrap();
        let compact_len = claim_batch(
            &mut derived,
            new.used,
            &MARKET,
            &requests,
            new.floors,
            &mut b,
        )
        .unwrap();
        assert_eq!(a, b);
        assert_eq!(compact_len, new.used);
        assert_eq!(len, compact_len);
        assert_eq!(&derived[..compact_len], derived_reference(&legacy[..len]));
        let original = derived.clone();
        assert_eq!(
            claim(&mut derived, compact_len, &MARKET, requests[0], b[7].floors),
            Err(StateError::InvalidOwner)
        );
        assert_eq!(derived, original);
        // Derived layout cannot accept a persisted pending row or mask.
        assert_eq!(
            edit_row(
                &mut derived,
                compact_len,
                &MARKET,
                Record::Pending,
                0,
                Some(&[1; 16])
            ),
            Err(StateError::Corrupt)
        );
        assert_eq!(derived, original);
        let mut wrong = original.clone();
        wrong[mask_at(2)] = 1;
        assert!(IndexedMarket::load(&wrong[..compact_len], &MARKET).is_err());
    }

    #[test]
    fn indexed_storage_matches_actual_eight_maker_lifecycle() {
        let q = hybrid_engine::Q64;
        for n in [1usize, 8] {
            let mut fixed = fixture(n);
            assert_eq!(check(&mut fixed), INDEXED_HEADER_BYTES);
            let mut vaults = [0, 0];
            {
                let mut market = HotPassiveMarket::load(&mut fixed, &MARKET).unwrap();
                for i in 0..n as u16 {
                    let owner = [7 + i as u8; 32];
                    market.claim_seat(i, &owner).unwrap();
                    market.credit(0, i, 1, &owner, 100, vaults).unwrap();
                    vaults[0] += 100;
                    market.place(false, i, 1, &owner, 100, q, q).unwrap();
                }
            }
            let resting = check(&mut fixed);
            assert_eq!(resting, INDEXED_HEADER_BYTES + n * (SEAT + ORDER));
            {
                let mut market = HotPassiveMarket::load(&mut fixed, &MARKET).unwrap();
                let fill = 100 * n as u64;
                let (_, floors, ids) = market
                    .execute_active(false, fill, fill + fill / 100, vaults)
                    .unwrap();
                assert_eq!(ids, vec![1]);
                vaults = floors;
            }
            let pending = check(&mut fixed);
            assert!(pending > resting);
            {
                let mut market = HotPassiveMarket::load(&mut fixed, &MARKET).unwrap();
                for i in 0..n as u16 {
                    let owner = [7 + i as u8; 32];
                    let (_, _, floors) = market.claim(1, i, 1, &owner, vaults).unwrap();
                    vaults = floors;
                }
            }
            assert!(check(&mut fixed) < pending);
        }
    }

    #[test]
    fn indexed_claim_matches_fixed_bytes_and_rejects_replay() {
        let q = hybrid_engine::Q64;
        let mut fixed = fixture(8);
        let mut vaults = [0, 0];
        {
            let mut m = HotPassiveMarket::load(&mut fixed, &MARKET).unwrap();
            for i in 0..4u16 {
                let owner = [7 + i as u8; 32];
                m.claim_seat(i, &owner).unwrap();
                for asset in 0..2u8 {
                    m.credit(asset, i, 1, &owner, 2000, vaults).unwrap();
                    vaults[usize::from(asset)] += 2000;
                }
            }
            m.open_range(
                3,
                1,
                &[10; 32],
                hybrid_engine::range_position::RangePosition {
                    lower_sqrt_price_x64: q / 2,
                    upper_sqrt_price_x64: q * 2,
                    liquidity: 1000,
                },
                vaults,
            )
            .unwrap();
            m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
            m.place(false, 2, 1, &[9; 32], 100, q, q).unwrap();
            let (_, floors, ids) = m.execute_active(false, 200, 202, vaults).unwrap();
            assert_eq!(ids, vec![1]);
            vaults = floors;
            m.place(true, 0, 1, &[7; 32], 100, q, q).unwrap();
            let (_, floors, ids) = m.execute_active(true, 100, 100, vaults).unwrap();
            assert_eq!(ids, vec![2]);
            vaults = floors;
        }
        let mut indexed = vec![0; MAX_INDEXED_BYTES];
        let mut used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut indexed).unwrap();
        let initial = indexed.clone();
        let requests = [
            HotBatchClaim {
                epoch: 1,
                index: 0,
                generation: 1,
                owner: [7; 32],
            },
            HotBatchClaim {
                epoch: 2,
                index: 0,
                generation: 1,
                owner: [7; 32],
            },
            HotBatchClaim {
                epoch: 1,
                index: 2,
                generation: 1,
                owner: [9; 32],
            },
        ];
        let wrong = HotBatchClaim {
            owner: [8; 32],
            ..requests[0]
        };
        let mut batch = indexed.clone();
        let sentinel = HotBatchPayout {
            asset: 255,
            amount: u64::MAX,
            floors: [u64::MAX; 2],
        };
        let mut payouts = [sentinel; 3];
        let mut invalid = requests;
        invalid[2] = requests[0];
        assert_eq!(
            claim_batch(&mut batch, used, &MARKET, &invalid, vaults, &mut payouts),
            Err(StateError::InvalidOwner)
        );
        assert_eq!(batch, initial);
        assert_eq!(payouts, [sentinel; 3]);
        invalid[2] = wrong;
        assert_eq!(
            claim_batch(&mut batch, used, &MARKET, &invalid, vaults, &mut payouts),
            Err(StateError::InvalidOwner)
        );
        assert_eq!(batch, initial);
        assert_eq!(payouts, [sentinel; 3]);
        let batch_len =
            claim_batch(&mut batch, used, &MARKET, &requests, vaults, &mut payouts).unwrap();
        let mut batch_reference = fixed.clone();
        let reference_payouts = HotPassiveMarket::load(&mut batch_reference, &MARKET)
            .unwrap()
            .claim_batch(&requests, vaults)
            .unwrap();
        assert_eq!(payouts.as_slice(), reference_payouts.as_slice());
        let mut expected_batch = vec![0; MAX_INDEXED_BYTES];
        let expected_batch_len =
            import_fixed(&mut batch_reference, &MARKET, &SPONSOR, &mut expected_batch).unwrap();
        assert_eq!(batch_len, expected_batch_len);
        assert_eq!(&batch[..batch_len], &expected_batch[..expected_batch_len]);
        assert!(batch[batch_len..used].iter().all(|byte| *byte == 0));

        let minimum = |len: usize| 1000 + len as u64 * 10;
        let observed = ClaimRentObservation {
            sponsor: SPONSOR,
            market_lamports: minimum(used) + 37,
            sponsor_lamports: 100,
        };
        let expected_rent = plan_rent(
            &initial[..used],
            &batch[..batch_len],
            &MARKET,
            &SPONSOR,
            RentObservation {
                market_lamports: observed.market_lamports,
                sponsor_lamports: observed.sponsor_lamports,
                old_minimum: minimum(used),
                new_minimum: minimum(batch_len),
                growth_cap: 0,
                sponsor_signed: false,
            },
        )
        .unwrap();
        let mut with_rent = initial.clone();
        let mut rent_payouts = [sentinel; 3];
        for observation in [
            ClaimRentObservation {
                sponsor: [98; 32],
                ..observed
            },
            ClaimRentObservation {
                market_lamports: minimum(used) - 1,
                ..observed
            },
            ClaimRentObservation {
                sponsor_lamports: u64::MAX,
                ..observed
            },
        ] {
            assert!(claim_batch_with_rent(
                &mut with_rent,
                used,
                &MARKET,
                &requests,
                vaults,
                &mut rent_payouts,
                observation,
                minimum,
            )
            .is_err());
            assert_eq!(with_rent, initial);
            assert_eq!(rent_payouts, [sentinel; 3]);
        }
        assert_eq!(
            claim_batch_with_rent(
                &mut with_rent,
                used,
                &MARKET,
                &requests,
                vaults,
                &mut rent_payouts,
                observed,
                minimum,
            )
            .unwrap(),
            (batch_len, expected_rent)
        );
        assert_eq!(with_rent, batch);
        assert_eq!(rent_payouts, payouts);

        // The mixed-asset, multi-epoch fixture also contains a live LP.
        let mut derived = derived_reference(&initial[..used]);
        let derived_len = derived.len();
        let before_derived = derived.clone();
        // Compare specialized rent-aware serial claims with the general
        // batch reference at every step, across both assets and a live LP.
        let mut specialized = before_derived.clone();
        let mut general = before_derived.clone();
        let mut serial_vaults = vaults;
        let derived_observation = ClaimRentObservation {
            market_lamports: minimum(derived_len) + 37,
            ..observed
        };
        for request in requests {
            let mut actual = [sentinel];
            let mut expected = [sentinel];
            let before = specialized.clone();
            let wrong_sponsor = ClaimRentObservation {
                sponsor: [98; 32],
                ..derived_observation
            };
            assert!(claim_batch_with_rent(
                &mut specialized,
                derived_len,
                &MARKET,
                &[request],
                serial_vaults,
                &mut actual,
                wrong_sponsor,
                minimum,
            )
            .is_err());
            assert_eq!(specialized, before);
            assert_eq!(actual, [sentinel]);
            let (len, plan) = claim_batch_with_rent(
                &mut specialized,
                derived_len,
                &MARKET,
                &[request],
                serial_vaults,
                &mut actual,
                derived_observation,
                minimum,
            )
            .unwrap();
            let expected_len = claim_batch(
                &mut general,
                derived_len,
                &MARKET,
                &[request],
                serial_vaults,
                &mut expected,
            )
            .unwrap();
            assert_eq!(len, expected_len);
            assert_eq!(specialized, general);
            assert_eq!(actual, expected);
            assert_eq!(plan.top_up, 0);
            assert_eq!(plan.refund, 0);
            assert_eq!(plan.market_after, derived_observation.market_lamports);
            assert_eq!(plan.sponsor_after, derived_observation.sponsor_lamports);
            serial_vaults[usize::from(actual[0].asset)] -= actual[0].amount;
            let before = specialized.clone();
            let mut replay = [sentinel];
            assert_eq!(
                claim_batch_with_rent(
                    &mut specialized,
                    derived_len,
                    &MARKET,
                    &[request],
                    serial_vaults,
                    &mut replay,
                    derived_observation,
                    minimum,
                ),
                Err(StateError::InvalidOwner)
            );
            assert_eq!(specialized, before);
            assert_eq!(replay, [sentinel]);
        }
        let mut derived_payouts = [sentinel; 3];
        assert_eq!(
            claim_batch(
                &mut derived,
                derived_len,
                &MARKET,
                &invalid,
                vaults,
                &mut derived_payouts
            ),
            Err(StateError::InvalidOwner)
        );
        assert_eq!(derived, before_derived);
        assert_eq!(derived_payouts, [sentinel; 3]);
        let compact_len = claim_batch(
            &mut derived,
            derived_len,
            &MARKET,
            &requests,
            vaults,
            &mut derived_payouts,
        )
        .unwrap();
        assert_eq!(compact_len, derived_len);
        assert_eq!(derived_payouts, payouts);
        assert_eq!(derived, derived_reference(&batch[..batch_len]));

        assert_eq!(
            claim(&mut indexed, used, &MARKET, wrong, vaults),
            Err(StateError::InvalidOwner)
        );
        assert_eq!(
            claim(&mut indexed, used, &MARKET, requests[0], [0, 0]),
            Err(StateError::Unauthorized)
        );
        assert_eq!(indexed, initial);
        // Corrupt an aggregate liability without touching any roster.
        let mut corrupt = indexed.clone();
        corrupt[192] ^= 1;
        let before = corrupt.clone();
        assert_eq!(
            claim(&mut corrupt, used, &MARKET, requests[0], vaults),
            Err(StateError::Corrupt)
        );
        assert_eq!(corrupt, before);
        for request in requests {
            let (next, payout) = claim(&mut indexed, used, &MARKET, request, vaults).unwrap();
            let mut reference = HotPassiveMarket::load(&mut fixed, &MARKET).unwrap();
            let (asset, amount, floors) = reference
                .claim(
                    request.epoch,
                    request.index,
                    request.generation,
                    &request.owner,
                    vaults,
                )
                .unwrap();
            assert_eq!(
                payout,
                HotBatchPayout {
                    asset,
                    amount,
                    floors,
                }
            );
            vaults[usize::from(asset)] -= amount;
            used = next;
            let mut expected = vec![0; MAX_INDEXED_BYTES];
            let expected_len = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut expected).unwrap();
            assert_eq!(used, expected_len);
            assert_eq!(&indexed[..used], &expected[..used]);
            let before = indexed.clone();
            assert_eq!(
                claim(&mut indexed, used, &MARKET, request, vaults),
                Err(StateError::InvalidOwner)
            );
            assert_eq!(indexed, before);
        }
    }

    #[test]
    fn indexed_ordinary_transitions_match_fixed_and_reject_locked_withdrawal() {
        let q = hybrid_engine::Q64;
        let mut fixed = fixture(8);
        let mut indexed = vec![0; MAX_INDEXED_BYTES];
        let mut used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut indexed).unwrap();
        let mut vaults = [0, 0];
        let ask = SeatIdentity {
            index: 7,
            generation: 1,
            owner: [7; 32],
        };
        let bid = SeatIdentity {
            index: 0,
            generation: 1,
            owner: [8; 32],
        };
        let compare = |fixed: &mut [u8], indexed: &[u8], used: usize| {
            let mut expected = vec![0; MAX_INDEXED_BYTES];
            let len = import_fixed(fixed, &MARKET, &SPONSOR, &mut expected).unwrap();
            assert_eq!(used, len);
            assert_eq!(&indexed[..used], &expected[..len]);
            IndexedMarket::load(&indexed[..used], &MARKET)
                .unwrap()
                .validate_ordinary()
                .unwrap();
        };
        for identity in [ask, bid] {
            used = register_seat(&mut indexed, used, &MARKET, identity.index, &identity.owner)
                .unwrap();
            HotPassiveMarket::load(&mut fixed, &MARKET)
                .unwrap()
                .claim_seat(identity.index, &identity.owner)
                .unwrap();
            compare(&mut fixed, &indexed, used);
            for asset in 0..2u8 {
                let change = CollateralChange {
                    seat: identity,
                    asset,
                    amount: 200,
                    deposit: true,
                };
                let floors =
                    transfer_collateral(&mut indexed, used, &MARKET, change, vaults).unwrap();
                let expected = HotPassiveMarket::load(&mut fixed, &MARKET)
                    .unwrap()
                    .credit(asset, identity.index, 1, &identity.owner, 200, vaults)
                    .unwrap();
                assert_eq!(floors, expected);
                vaults[usize::from(asset)] += 200;
                compare(&mut fixed, &indexed, used);
            }
        }
        let orders = [
            OrderRequest {
                seat: ask,
                bid: false,
                qty: 100,
                price: q * 4,
                sqrt: q * 2,
            },
            OrderRequest {
                seat: bid,
                bid: true,
                qty: 100,
                price: q,
                sqrt: q,
            },
        ];
        for request in orders {
            used = place_order(&mut indexed, used, &MARKET, request).unwrap();
            HotPassiveMarket::load(&mut fixed, &MARKET)
                .unwrap()
                .place(
                    request.bid,
                    request.seat.index,
                    1,
                    &request.seat.owner,
                    request.qty,
                    request.price,
                    request.sqrt,
                )
                .unwrap();
            compare(&mut fixed, &indexed, used);
        }
        let before = indexed.clone();
        let locked = CollateralChange {
            seat: ask,
            asset: 0,
            amount: 101,
            deposit: false,
        };
        assert_eq!(
            transfer_collateral(&mut indexed, used, &MARKET, locked, vaults),
            Err(StateError::Unauthorized)
        );
        assert_eq!(
            place_order(&mut indexed, used, &MARKET, orders[0]),
            Err(StateError::InvalidAsk)
        );
        assert_eq!(
            register_seat(&mut indexed, used, &MARKET, 1, &ask.owner),
            Err(StateError::InvalidOwner)
        );
        assert_eq!(
            cancel_order(&mut indexed, used, &MARKET, ask, false, 2),
            Err(StateError::NotFound)
        );
        assert_eq!(indexed, before);
        for (request, sequence) in orders.into_iter().zip([1, 2]) {
            used = cancel_order(
                &mut indexed,
                used,
                &MARKET,
                request.seat,
                request.bid,
                sequence,
            )
            .unwrap();
            HotPassiveMarket::load(&mut fixed, &MARKET)
                .unwrap()
                .cancel(
                    request.bid,
                    request.seat.index,
                    1,
                    &request.seat.owner,
                    sequence,
                )
                .unwrap();
            compare(&mut fixed, &indexed, used);
        }
        let withdraw = CollateralChange {
            amount: 200,
            ..locked
        };
        let floors = transfer_collateral(&mut indexed, used, &MARKET, withdraw, vaults).unwrap();
        let expected = HotPassiveMarket::load(&mut fixed, &MARKET)
            .unwrap()
            .debit(0, ask.index, 1, &ask.owner, 200, vaults)
            .unwrap();
        assert_eq!(floors, expected.floor_after);
        compare(&mut fixed, &indexed, used);
    }

    #[test]
    fn indexed_ordinary_capacity_errors_preserve_bytes() {
        let q = hybrid_engine::Q64;
        let mut fixed = fixture(8);
        let mut data = vec![0; MAX_INDEXED_BYTES];
        let used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut data).unwrap();
        for layout in [LAYOUT, DERIVED_PENDING_LAYOUT] {
            let mut candidate = data.clone();
            candidate[296] = layout;
            let owner = [7; 32];
            let before = candidate.clone();
            assert!(register_seat(&mut candidate[..used], used, &MARKET, 7, &owner).is_err());
            assert_eq!(candidate, before);
            let len = register_seat(&mut candidate, used, &MARKET, 7, &owner).unwrap();
            let seat = SeatIdentity {
                index: 7,
                generation: 1,
                owner,
            };
            transfer_collateral(
                &mut candidate,
                len,
                &MARKET,
                CollateralChange {
                    seat,
                    asset: 0,
                    amount: 100,
                    deposit: true,
                },
                [0, 0],
            )
            .unwrap();
            let before = candidate.clone();
            let request = OrderRequest {
                seat,
                bid: false,
                qty: 100,
                price: q,
                sqrt: q,
            };
            assert!(place_order(&mut candidate[..len], len, &MARKET, request).is_err());
            assert_eq!(candidate, before);
            let next = place_order(&mut candidate, len, &MARKET, request).unwrap();
            let end = cancel_order(&mut candidate, next, &MARKET, seat, false, 1).unwrap();
            assert_eq!(end, len);
            IndexedMarket::load(&candidate[..end], &MARKET)
                .unwrap()
                .validate_ordinary()
                .unwrap();
        }
    }

    #[test]
    fn indexed_active_partial_and_multitick_fills_match_fixed() {
        let q = hybrid_engine::Q64;
        for bid in [false, true] {
            let mut initial = fixture(8);
            let mut vaults = [0, 0];
            let asset = u8::from(bid);
            {
                let mut m = HotPassiveMarket::load(&mut initial, &MARKET).unwrap();
                for (i, amount) in if bid {
                    [(0, 300), (1, 200)]
                } else {
                    [(0, 150), (1, 50)]
                } {
                    let owner = [7 + i as u8; 32];
                    m.claim_seat(i, &owner).unwrap();
                    m.credit(asset, i, 1, &owner, amount, vaults).unwrap();
                    vaults[usize::from(asset)] += amount;
                }
                let (best, worse, bs, ws) = if bid {
                    (4 * q, q, 2 * q, q)
                } else {
                    (q, 4 * q, q, 2 * q)
                };
                for (i, qty, price, sqrt) in
                    [(0, 100, worse, ws), (0, 50, best, bs), (1, 50, best, bs)]
                {
                    m.place(bid, i, 1, &[7 + i as u8; 32], qty, price, sqrt)
                        .unwrap();
                }
            }
            let mut original = vec![0; MAX_INDEXED_BYTES];
            let used = import_fixed(&mut initial, &MARKET, &SPONSOR, &mut original).unwrap();
            let limit = if bid { 450 } else { 303 };
            for fill in [0, 1, 2, 49, 50, 51, 99, 100, 101, 149, 150, 199, 200, 201] {
                for bound in [0, 1, limit, u64::MAX] {
                    let mut fixed = initial.clone();
                    let mut data = original.clone();
                    let mut scratch = vec![0; MAX_INDEXED_BYTES];
                    let expected = HotPassiveMarket::load(&mut fixed, &MARKET)
                        .unwrap()
                        .execute_active(bid, fill, bound, vaults);
                    let actual = execute_active(
                        &mut data,
                        used,
                        &MARKET,
                        ActiveRequest {
                            bid,
                            fill,
                            limit: bound,
                            vaults,
                        },
                        &mut scratch,
                    );
                    match (expected, actual) {
                        (Ok((quote, floors, epochs)), Ok(result)) => {
                            assert_eq!(
                                (result.quote, result.floors, &result.epochs),
                                (quote, floors, &epochs)
                            );
                            let mut encoded = vec![0; MAX_INDEXED_BYTES];
                            let len =
                                import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut encoded).unwrap();
                            assert_eq!(result.used, len);
                            assert_eq!(&data[..len], &encoded[..len]);
                            let minimum = |n: usize| 1000 + n as u64 * 10;
                            let observed = ActiveRentObservation {
                                sponsor: SPONSOR,
                                market_lamports: minimum(used) + 37,
                                sponsor_lamports: 100_000,
                                growth_cap: 100_000,
                                sponsor_signed: true,
                            };
                            let expected_rent = plan_rent(
                                &original[..used],
                                &data[..len],
                                &MARKET,
                                &SPONSOR,
                                RentObservation {
                                    market_lamports: observed.market_lamports,
                                    sponsor_lamports: observed.sponsor_lamports,
                                    old_minimum: minimum(used),
                                    new_minimum: minimum(len),
                                    growth_cap: observed.growth_cap,
                                    sponsor_signed: true,
                                },
                            )
                            .unwrap();
                            let request = ActiveRequest {
                                bid,
                                fill,
                                limit: bound,
                                vaults,
                            };
                            let mut staged = original.clone();
                            for invalid in [
                                ActiveRentObservation {
                                    sponsor: [98; 32],
                                    ..observed
                                },
                                ActiveRentObservation {
                                    market_lamports: minimum(used) - 1,
                                    ..observed
                                },
                            ] {
                                assert!(execute_active_with_rent(
                                    &mut staged,
                                    used,
                                    &MARKET,
                                    request,
                                    &mut scratch,
                                    invalid,
                                    minimum,
                                )
                                .is_err());
                                assert_eq!(staged, original);
                            }
                            if len > used {
                                for invalid in [
                                    ActiveRentObservation {
                                        growth_cap: 0,
                                        ..observed
                                    },
                                    ActiveRentObservation {
                                        sponsor_signed: false,
                                        ..observed
                                    },
                                ] {
                                    assert!(execute_active_with_rent(
                                        &mut staged,
                                        used,
                                        &MARKET,
                                        request,
                                        &mut scratch,
                                        invalid,
                                        minimum,
                                    )
                                    .is_err());
                                    assert_eq!(staged, original);
                                }
                            }
                            assert_eq!(
                                execute_active_with_rent(
                                    &mut staged,
                                    used,
                                    &MARKET,
                                    request,
                                    &mut scratch,
                                    observed,
                                    minimum,
                                )
                                .unwrap(),
                                (result, expected_rent)
                            );
                            assert_eq!(staged, data);
                            let mut direct = vec![0; MAX_INDEXED_BYTES];
                            let (direct_result, direct_plan) = stage_active_with_rent(
                                &original[..used],
                                &MARKET,
                                request,
                                &mut direct,
                                observed,
                                minimum,
                            )
                            .unwrap();
                            assert_eq!(direct_result.used, len);
                            assert_eq!(direct_plan, expected_rent);
                            assert_eq!(&direct[..len], &data[..len]);
                            assert!(stage_active_with_rent(
                                &original[..used],
                                &MARKET,
                                request,
                                &mut direct,
                                ActiveRentObservation {
                                    sponsor: [98; 32],
                                    ..observed
                                },
                                minimum,
                            )
                            .is_err());
                        }
                        (Err(_), Err(_)) => assert_eq!(data, original),
                        (a, b) => panic!("bid={bid} fill={fill} limit={bound}: {a:?} != {b:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn indexed_passive_and_four_leg_mixed_match_fixed() {
        use hybrid_engine::range_position::RangePosition;
        let q = hybrid_engine::Q64;
        for buy in [false, true] {
            let mut fixed = fixture(8);
            let mut vaults = [0u64; 2];
            let mut indexed = vec![0; MAX_INDEXED_BYTES];
            let mut used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut indexed).unwrap();
            let compare = |fixed: &mut [u8], indexed: &[u8], used: usize| {
                let mut expected = vec![0; MAX_INDEXED_BYTES];
                let len = import_fixed(fixed, &MARKET, &SPONSOR, &mut expected).unwrap();
                assert_eq!(used, len);
                assert_eq!(&indexed[..used], &expected[..len]);
                IndexedMarket::load(&indexed[..used], &MARKET)
                    .unwrap()
                    .validate_ordinary()
                    .unwrap();
            };
            let range = RangePosition {
                lower_sqrt_price_x64: q / 2,
                upper_sqrt_price_x64: q * 2,
                liquidity: 1000,
            };
            for i in 0..8u16 {
                let owner = [7 + i as u8; 32];
                let identity = SeatIdentity {
                    index: i,
                    generation: 1,
                    owner,
                };
                used = register_seat(&mut indexed, used, &MARKET, i, &owner).unwrap();
                HotPassiveMarket::load(&mut fixed, &MARKET)
                    .unwrap()
                    .claim_seat(i, &owner)
                    .unwrap();
                for asset in 0..2u8 {
                    transfer_collateral(
                        &mut indexed,
                        used,
                        &MARKET,
                        CollateralChange {
                            seat: identity,
                            asset,
                            amount: 2000,
                            deposit: true,
                        },
                        vaults,
                    )
                    .unwrap();
                    HotPassiveMarket::load(&mut fixed, &MARKET)
                        .unwrap()
                        .credit(asset, i, 1, &owner, 2000, vaults)
                        .unwrap();
                    vaults[usize::from(asset)] += 2000;
                }
                let (next, amounts) =
                    open_range(&mut indexed, used, &MARKET, identity, range, vaults).unwrap();
                let expected = HotPassiveMarket::load(&mut fixed, &MARKET)
                    .unwrap()
                    .open_range(i, 1, &owner, range, vaults)
                    .unwrap();
                assert_eq!(amounts, expected);
                used = next;
                compare(&mut fixed, &indexed, used);
            }
            let passive = PassiveRequest {
                buy,
                gross: 101,
                min_out: 1,
                vaults,
            };
            // Exercise standalone swapping on independent copies.
            let mut passive_fixed = fixed.clone();
            let mut passive_indexed = indexed.clone();
            let actual = swap_passive(&mut passive_indexed, used, &MARKET, passive).unwrap();
            let expected = HotPassiveMarket::load(&mut passive_fixed, &MARKET)
                .unwrap()
                .swap_passive(buy, 101, 1, vaults)
                .unwrap();
            assert_eq!(actual, expected);
            compare(&mut passive_fixed, &passive_indexed, used);
            let maker = SeatIdentity {
                index: 0,
                generation: 1,
                owner: [7; 32],
            };
            used = place_order(
                &mut indexed,
                used,
                &MARKET,
                OrderRequest {
                    seat: maker,
                    bid: !buy,
                    qty: 100,
                    price: q,
                    sqrt: q,
                },
            )
            .unwrap();
            HotPassiveMarket::load(&mut fixed, &MARKET)
                .unwrap()
                .place(!buy, 0, 1, &[7; 32], 100, q, q)
                .unwrap();
            let legs = [
                HotMixedLeg::Active { base: 100 },
                HotMixedLeg::Passive { gross: 101 },
                HotMixedLeg::Passive { gross: 101 },
                HotMixedLeg::Passive { gross: 101 },
            ];
            let mut scratch = vec![0; MAX_INDEXED_BYTES];
            let mut transition = vec![0; MAX_INDEXED_BYTES];
            let before = indexed.clone();
            assert!(swap_passive(&mut indexed, used, &MARKET, passive).is_err());
            let request = MixedRequest {
                buy,
                legs: &legs,
                max_input: 1000,
                min_output: 1,
                vaults,
            };
            let late = MixedRequest {
                min_output: u64::MAX,
                ..request
            };
            assert!(execute_mixed(
                &mut indexed,
                used,
                &MARKET,
                late,
                &mut scratch,
                &mut transition,
            )
            .is_err());
            assert_eq!(indexed, before);
            let (next, result) = execute_mixed(
                &mut indexed,
                used,
                &MARKET,
                request,
                &mut scratch,
                &mut transition,
            )
            .unwrap();
            let expected = HotPassiveMarket::load(&mut fixed, &MARKET)
                .unwrap()
                .execute_mixed(buy, &legs, 1000, 1, vaults)
                .unwrap();
            assert_eq!(result, expected);
            used = next;
            compare(&mut fixed, &indexed, used);
            let (next, amounts) =
                redeem_range(&mut indexed, used, &MARKET, maker, result.floors).unwrap();
            let expected = HotPassiveMarket::load(&mut fixed, &MARKET)
                .unwrap()
                .redeem(0, 1, &[7; 32], result.floors)
                .unwrap();
            assert_eq!(amounts, expected);
            compare(&mut fixed, &indexed, next);
        }
    }

    #[test]
    fn indexed_initializer_and_rent_plan_preserve_sponsor_and_surplus() {
        let mut fixed = fixture(8);
        let mut old = vec![0; INDEXED_HEADER_BYTES];
        initialize_indexed(
            &mut old,
            8,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            &SPONSOR,
            254,
            [6, 6],
            hybrid_engine::Q64,
        )
        .unwrap();
        let mut expected = vec![0; MAX_INDEXED_BYTES];
        let len = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut expected).unwrap();
        assert_eq!(old, expected[..len]);
        let initial = old.clone();
        assert!(initialize_indexed(
            &mut old,
            8,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            &SPONSOR,
            254,
            [6, 6],
            hybrid_engine::Q64,
        )
        .is_err());
        assert_eq!(old, initial);
        let mut next = vec![0; MAX_INDEXED_BYTES];
        next[..len].copy_from_slice(&old);
        let next_len = register_seat(&mut next, len, &MARKET, 7, &[7; 32]).unwrap();
        let next = &next[..next_len];
        let observation = RentObservation {
            market_lamports: 1037,
            sponsor_lamports: 1000,
            old_minimum: 1000,
            new_minimum: 1200,
            growth_cap: 200,
            sponsor_signed: true,
        };
        let growth = plan_rent(&old, next, &MARKET, &SPONSOR, observation).unwrap();
        assert_eq!(
            growth,
            RentPlan {
                top_up: 200,
                refund: 0,
                market_after: 1237,
                sponsor_after: 800,
            }
        );
        for invalid in [
            RentObservation {
                sponsor_signed: false,
                ..observation
            },
            RentObservation {
                growth_cap: 199,
                ..observation
            },
            RentObservation {
                sponsor_lamports: 199,
                ..observation
            },
            RentObservation {
                market_lamports: 999,
                ..observation
            },
        ] {
            assert_eq!(
                plan_rent(&old, next, &MARKET, &SPONSOR, invalid),
                Err(StateError::Unauthorized)
            );
        }
        let shrink = RentObservation {
            market_lamports: 1237,
            sponsor_lamports: 800,
            old_minimum: 1200,
            new_minimum: 1000,
            growth_cap: 0,
            sponsor_signed: false,
        };
        assert_eq!(
            plan_rent(next, &old, &MARKET, &SPONSOR, shrink).unwrap(),
            RentPlan {
                top_up: 0,
                refund: 200,
                market_after: 1037,
                sponsor_after: 1000,
            }
        );
        assert!(plan_rent(next, &old, &MARKET, &[98; 32], shrink).is_err());
        let mut forged = old.clone();
        forged[SPONSOR_OFFSET..SQRT_OFFSET].fill(98);
        assert!(plan_rent(next, &forged, &MARKET, &SPONSOR, shrink).is_err());
    }

    #[test]
    fn indexed_reconciliation_rejects_zero_present_rows_in_every_section() {
        let mut fixed = fixture(8);
        let mut data = vec![0; MAX_INDEXED_BYTES];
        let used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut data).unwrap();
        let mut used = register_seat(&mut data, used, &MARKET, 7, &[7; 32]).unwrap();
        used = edit_row(
            &mut data,
            used,
            &MARKET,
            Record::Order,
            31,
            Some(&[1; ORDER]),
        )
        .unwrap();
        // Each independent corrupted fixture deliberately contains only
        // the indicated row geometry. All-zero present rows are invalid
        // for both the public liability check and ordinary reconciliation.
        let empty = data.clone();
        for record in [
            Record::Seat,
            Record::Order,
            Record::Pending,
            Record::Epoch,
            Record::EpochRow(0),
            Record::EpochRow(1),
            Record::EpochRow(2),
            Record::EpochRow(3),
            Record::Range,
        ] {
            let mut corrupt = empty.clone();
            let mut len = used;
            // Remove the synthetic order so unrelated invalid order
            // fields cannot hide missing zero-row validation.
            len = edit_row(&mut corrupt, len, &MARKET, Record::Order, 31, None).unwrap();
            let index = if record == Record::Seat { 7 } else { 0 };
            if let Record::EpochRow(slot) = record {
                len = edit_row(
                    &mut corrupt,
                    len,
                    &MARKET,
                    Record::Epoch,
                    slot,
                    Some(&[1; HOT_LAZY_EPOCH_HEADER]),
                )
                .unwrap();
            }
            let width = WIDTHS[record.section().unwrap()];
            len = edit_row(
                &mut corrupt,
                len,
                &MARKET,
                record,
                index,
                Some(&vec![1; width]),
            )
            .unwrap();
            let view = IndexedMarket::load(&corrupt[..len], &MARKET).unwrap();
            let (_, offset, _) = view.locate(record, index).unwrap();
            corrupt[offset..offset + width].fill(0);
            let view = IndexedMarket::load(&corrupt[..len], &MARKET).unwrap();
            assert!(view.validate_liabilities().is_err(), "{record:?}");
            assert!(view.validate_ordinary().is_err(), "{record:?}");
        }
    }

    #[test]
    fn indexed_cursor_geometry_matches_reloaded_edits() {
        let mut fixed = fixture(8);
        let mut cached = vec![0; MAX_INDEXED_BYTES];
        let mut used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut cached).unwrap();
        let mut reference = cached.clone();
        let mut cursor = EditCursor::new(&IndexedMarket::load(&cached[..used], &MARKET).unwrap());
        let edits = [
            (Record::Range, 7, Some(vec![1; HOT_PASSIVE_ROW])),
            (Record::Seat, 7, Some(vec![2; SEAT])),
            (Record::Order, 31, Some(vec![3; ORDER])),
            (Record::Pending, 7, Some(vec![4; 16])),
            (Record::Epoch, 3, Some(vec![5; HOT_LAZY_EPOCH_HEADER])),
            (Record::EpochRow(3), 7, Some(vec![6; HOT_LAZY_ROW])),
            (Record::Seat, 0, Some(vec![7; SEAT])),
            (Record::Epoch, 0, Some(vec![8; HOT_LAZY_EPOCH_HEADER])),
            (Record::EpochRow(0), 0, Some(vec![9; HOT_LAZY_ROW])),
            (Record::Order, 0, Some(vec![10; ORDER])),
            (Record::Epoch, 3, None),
            (Record::Order, 31, Some(vec![11; ORDER])),
            (Record::EpochRow(3), 7, None),
            (Record::Epoch, 3, None),
            (Record::Pending, 7, None),
            (Record::Order, 0, None),
            (Record::Seat, 0, None),
            (Record::Range, 7, None),
            (Record::Order, 32, None),
        ];
        for (record, index, row) in edits {
            let expected = edit_row(&mut reference, used, &MARKET, record, index, row.as_deref());
            let actual = cursor.edit(&mut cached, record, index, row.as_deref());
            assert_eq!(actual, expected);
            assert_eq!(cached, reference);
            if let Ok(next) = actual {
                used = next;
            }
            let reloaded = IndexedMarket::load(&cached[..used], &MARKET).unwrap();
            assert_eq!(cursor.used, used);
            assert_eq!(cursor.masks, reloaded.masks);
            assert_eq!(cursor.starts, reloaded.starts);
        }
    }

    #[test]
    fn mask_limit_covers_empty_prefix_and_full_word() {
        for slots in 0..=32 {
            assert_eq!(mask_limit(slots), ((1u64 << slots) - 1) as u32);
        }
    }

    #[test]
    fn bulk_order_compaction_matches_individual_edits() {
        let mut fixed = fixture(8);
        let mut data = vec![0; MAX_INDEXED_BYTES];
        let mut used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut data).unwrap();
        let orders = [0usize, 2, 5, 9, 16, 23, 31];
        for index in orders {
            used = edit_row(
                &mut data,
                used,
                &MARKET,
                Record::Order,
                index,
                Some(&[index as u8 + 1; ORDER]),
            )
            .unwrap();
        }
        for (record, index, row) in [
            (Record::Epoch, 2, vec![4; HOT_LAZY_EPOCH_HEADER]),
            (Record::EpochRow(2), 7, vec![5; HOT_LAZY_ROW]),
            (Record::Range, 7, vec![6; HOT_PASSIVE_ROW]),
        ] {
            used = edit_row(&mut data, used, &MARKET, record, index, Some(&row)).unwrap();
        }
        for subset in 0..(1u32 << orders.len()) {
            let mut bulk = data.clone();
            let mut reference = data.clone();
            let mut cursor = EditCursor::new(&IndexedMarket::load(&bulk[..used], &MARKET).unwrap());
            let mut expected_len = used;
            let mut remove = 0;
            for (i, index) in orders.iter().copied().enumerate() {
                if subset & (1 << i) != 0 {
                    remove |= 1u32 << index;
                    expected_len = edit_row(
                        &mut reference,
                        expected_len,
                        &MARKET,
                        Record::Order,
                        index,
                        None,
                    )
                    .unwrap();
                }
            }
            cursor.remove_orders(&mut bulk, remove).unwrap();
            assert_eq!(bulk, reference);
            assert_eq!(cursor.used, expected_len);
            let view = IndexedMarket::load(&bulk[..expected_len], &MARKET).unwrap();
            assert_eq!(cursor.starts, view.starts);
            assert_eq!(cursor.masks, view.masks);
            let before = bulk.clone();
            assert_eq!(
                cursor.remove_orders(&mut bulk, 1 << 1),
                Err(StateError::Corrupt)
            );
            assert_eq!(bulk, before);
        }
    }

    #[test]
    fn indexed_storage_rank_edits_and_errors_are_atomic() {
        let mut fixed = fixture(8);
        let mut data = vec![0; MAX_INDEXED_BYTES];
        let used = import_fixed(&mut fixed, &MARKET, &SPONSOR, &mut data).unwrap();
        let first = [7; SEAT];
        let last = [8; SEAT];
        let used = edit_row(&mut data, used, &MARKET, Record::Seat, 7, Some(&last)).unwrap();
        let used = edit_row(&mut data, used, &MARKET, Record::Seat, 0, Some(&first)).unwrap();
        let order = [9; ORDER];
        let used = edit_row(&mut data, used, &MARKET, Record::Order, 31, Some(&order)).unwrap();
        let view = IndexedMarket::load(&data[..used], &MARKET).unwrap();
        assert_eq!(view.row(Record::Seat, 7).unwrap(), Some(&last[..]));
        assert_eq!(view.row(Record::Order, 31).unwrap(), Some(&order[..]));
        assert_eq!(view.row(Record::Seat, 1).unwrap(), None);
        let before = data.clone();
        assert!(edit_row(
            &mut data[..used],
            used,
            &MARKET,
            Record::Seat,
            1,
            Some(&first)
        )
        .is_err());
        assert!(edit_row(
            &mut data,
            used,
            &MARKET,
            Record::EpochRow(0),
            0,
            Some(&[1; HOT_LAZY_ROW])
        )
        .is_err());
        assert!(edit_row(&mut data, used, &[2; 32], Record::Seat, 0, None).is_err());
        assert!(edit_row(&mut data, used, &MARKET, Record::Order, 32, Some(&order)).is_err());
        assert_eq!(data, before);
        let used = edit_row(&mut data, used, &MARKET, Record::Seat, 0, None).unwrap();
        assert_eq!(
            IndexedMarket::load(&data[..used], &MARKET)
                .unwrap()
                .row(Record::Seat, 7)
                .unwrap(),
            Some(&last[..])
        );
        assert!(data[used..used + SEAT].iter().all(|b| *b == 0));
        assert!(IndexedMarket::load(&data[..used + 1], &MARKET).is_err());
    }
}
