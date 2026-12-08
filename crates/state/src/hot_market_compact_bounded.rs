//! Bounded, caller-buffer codec for the experimental sparse format.
//! Never dispatched by the default program. No heap allocation in the
//! codec itself; output buffers are disposable scratch on error.
use super::*;

pub const MAX_FIXED_BYTES: usize = 6032;
pub const MAX_COMPACT_BYTES: usize = MAX_FIXED_BYTES + 14;
const TAG: u8 = 0x88;

struct Writer<'a> {
    bytes: &'a mut [u8],
    pos: usize,
}
impl Writer<'_> {
    fn push(&mut self, data: &[u8]) -> Result<(), StateError> {
        let end = self
            .pos
            .checked_add(data.len())
            .ok_or(StateError::Corrupt)?;
        self.bytes
            .get_mut(self.pos..end)
            .ok_or(StateError::BufferSize)?
            .copy_from_slice(data);
        self.pos = end;
        Ok(())
    }
    fn rows(&mut self, rows: &[u8], width: usize, count: usize) -> Result<(), StateError> {
        let start = self.pos;
        self.push(&[0; 4][..count.div_ceil(8)])?;
        for (i, row) in rows.chunks_exact(width).enumerate() {
            if !hot_all_zero(row) {
                self.bytes[start + i / 8] |= 1 << (i % 8);
                self.push(row)?;
            }
        }
        Ok(())
    }
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], StateError> {
    let (head, tail) = input.split_at_checked(n).ok_or(StateError::BufferSize)?;
    *input = tail;
    Ok(head)
}

fn read_rows(
    input: &mut &[u8],
    out: &mut [u8],
    width: usize,
    count: usize,
) -> Result<(), StateError> {
    let mask = take(input, count.div_ceil(8))?;
    if !count.is_multiple_of(8) && mask[mask.len() - 1] >> (count % 8) != 0 {
        return Err(StateError::Corrupt);
    }
    for (i, row) in out.chunks_exact_mut(width).enumerate() {
        if mask[i / 8] & (1 << (i % 8)) != 0 {
            let encoded = take(input, width)?;
            if hot_all_zero(encoded) {
                return Err(StateError::Corrupt);
            }
            row.copy_from_slice(encoded);
        }
    }
    Ok(())
}

struct Geometry {
    count: usize,
    seat_end: usize,
    order_end: usize,
    epoch_start: usize,
    epoch_bytes: usize,
    suffix: usize,
    full: usize,
}
fn geometry(data: &[u8], tag: u8) -> Result<Geometry, StateError> {
    if data.len() < HEADER || data[296] != tag {
        return Err(StateError::Corrupt);
    }
    let count = usize::from(get_u16(data, 12));
    if !(1..=8).contains(&count) {
        return Err(StateError::Corrupt);
    }
    let seat_end = HEADER + count * SEAT;
    let order_end = seat_end + count * 2 * MULTI_ORDER_SLOTS * ORDER;
    let epoch_start = order_end + count * 16;
    let epoch_bytes = HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW;
    let suffix = hot_lazy_bytes(count)?;
    let full = hot_passive_bytes(count)?;
    Ok(Geometry {
        count,
        seat_end,
        order_end,
        epoch_start,
        epoch_bytes,
        suffix,
        full,
    })
}

/// Source is the exclusive fixed-layout scratch, not live account data.
/// Authenticate against the externally supplied market key.
pub fn encode(fixed: &mut [u8], market: &[u8; 32], output: &mut [u8]) -> Result<usize, StateError> {
    let g = geometry(fixed, 6)?;
    if fixed.len() != g.full {
        return Err(StateError::BufferSize);
    }
    HotPassiveMarket::load(fixed, market)?;
    let mut w = Writer {
        bytes: output,
        pos: 0,
    };
    w.push(&fixed[..HEADER])?;
    w.bytes[296] = TAG;
    w.rows(&fixed[HEADER..g.seat_end], SEAT, g.count)?;
    w.rows(
        &fixed[g.seat_end..g.order_end],
        ORDER,
        g.count * 2 * MULTI_ORDER_SLOTS,
    )?;
    w.rows(&fixed[g.order_end..g.epoch_start], 16, g.count)?;
    let length_pos = w.pos;
    w.push(&[0; 2])?;
    let slot_mask = w.pos;
    w.push(&[0])?;
    for slot in 0..HOT_LAZY_EPOCHS {
        let offset = g.epoch_start + slot * g.epoch_bytes;
        let epoch = &fixed[offset..offset + g.epoch_bytes];
        if !hot_all_zero(epoch) {
            w.bytes[slot_mask] |= 1 << slot;
            w.push(&epoch[..HOT_LAZY_EPOCH_HEADER])?;
            w.rows(&epoch[HOT_LAZY_EPOCH_HEADER..], HOT_LAZY_ROW, g.count)?;
        }
    }
    let len = u16::try_from(w.pos - slot_mask).map_err(|_| StateError::Corrupt)?;
    w.bytes[length_pos..length_pos + 2].copy_from_slice(&len.to_le_bytes());
    w.push(&fixed[g.suffix..g.suffix + 16])?;
    w.rows(&fixed[g.suffix + 16..], HOT_PASSIVE_ROW, g.count)?;
    Ok(w.pos)
}

/// Decode directly into one fixed-layout scratch buffer. Exact masks,
/// nonzero present rows, nonempty epoch headers and no trailing data
/// guarantee canonical encoding without another allocation/re-encode.
pub fn decode(compact: &[u8], market: &[u8; 32], fixed: &mut [u8]) -> Result<(), StateError> {
    let g = geometry(compact, TAG)?;
    if compact.len() > g.full + 14 || fixed.len() != g.full {
        return Err(StateError::BufferSize);
    }
    fixed.fill(0);
    fixed[..HEADER].copy_from_slice(&compact[..HEADER]);
    fixed[296] = 6;
    let mut input = &compact[HEADER..];
    read_rows(&mut input, &mut fixed[HEADER..g.seat_end], SEAT, g.count)?;
    read_rows(
        &mut input,
        &mut fixed[g.seat_end..g.order_end],
        ORDER,
        g.count * 2 * MULTI_ORDER_SLOTS,
    )?;
    read_rows(
        &mut input,
        &mut fixed[g.order_end..g.epoch_start],
        16,
        g.count,
    )?;
    let len = usize::from(u16::from_le_bytes(take(&mut input, 2)?.try_into().unwrap()));
    if len == 0 || len > HOT_LAZY_EPOCHS * (g.epoch_bytes + 1) + 1 {
        return Err(StateError::Corrupt);
    }
    let mut epochs = take(&mut input, len)?;
    let mask = usize::from(take(&mut epochs, 1)?[0]);
    if mask >> HOT_LAZY_EPOCHS != 0 {
        return Err(StateError::Corrupt);
    }
    for slot in 0..HOT_LAZY_EPOCHS {
        if mask & (1 << slot) != 0 {
            let offset = g.epoch_start + slot * g.epoch_bytes;
            let header = take(&mut epochs, HOT_LAZY_EPOCH_HEADER)?;
            if get_u64(header, 0) == 0 {
                return Err(StateError::Corrupt);
            }
            fixed[offset..offset + HOT_LAZY_EPOCH_HEADER].copy_from_slice(header);
            read_rows(
                &mut epochs,
                &mut fixed[offset + HOT_LAZY_EPOCH_HEADER..offset + g.epoch_bytes],
                HOT_LAZY_ROW,
                g.count,
            )?;
        }
    }
    if !epochs.is_empty() {
        return Err(StateError::Corrupt);
    }
    fixed[g.suffix..g.suffix + 16].copy_from_slice(take(&mut input, 16)?);
    read_rows(
        &mut input,
        &mut fixed[g.suffix + 16..],
        HOT_PASSIVE_ROW,
        g.count,
    )?;
    if !input.is_empty() {
        return Err(StateError::Corrupt);
    }
    HotPassiveMarket::load(fixed, market)?;
    Ok(())
}
