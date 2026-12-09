//! Native indexed record storage, layout 7. Not a trading authorization.
//! Layout-6 validation and dispatch stay unchanged until indexed financial
//! transitions and funded rent/rollback tests are implemented.
use super::*;

pub const LAYOUT: u8 = 7;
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
    u32::MAX >> (32 - slots)
}

fn mask_at(section: usize) -> usize {
    MASK_OFFSET + section * 4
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
            || data[296] != LAYOUT
            || data[16..48] != *market
            || *market == [0; 32]
            || data[SPONSOR_OFFSET..SQRT_OFFSET] == [0; 32]
            || data[SPONSOR_OFFSET..SQRT_OFFSET] == *market
            || data[14..16] != [0; 2]
            || data[297..304] != [0; 7]
            || data[312..320] != [0; 8]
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
    let (section, offset, present) = view.locate(record, index)?;
    let width = WIDTHS[section];
    if let Some(value) = row {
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
    Ok(next)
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
