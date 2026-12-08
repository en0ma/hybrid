//! Test-only lossless epoch-owner dictionary experiment. Not an account ABI.
use super::*;

// Preserve generation, sequence, weight, spent, payout, and fee. Only the
// repeated 32-byte owner is omitted; the canonical seat index supplies it.
// Layout-6 seats are never recycled. This assumption must remain enforced
// by any future live implementation, or an independent owner commitment
// must be stored. No compact bytes are accepted by the program.
const COMPACT_ROW: usize = HOT_LAZY_ROW - 32;
const RESEARCH_TAG: u8 = 0x86;

fn geometry(data: &[u8], tag: u8) -> Result<(usize, usize, usize), StateError> {
    if data.len() < HEADER || data[296] != tag {
        return Err(StateError::Corrupt);
    }
    let count = usize::from(get_u16(data, 12));
    if !(1..=8).contains(&count) {
        return Err(StateError::Corrupt);
    }
    let start = HEADER + count * (SEAT + 2 * MULTI_ORDER_SLOTS * ORDER + 16);
    let saved = count * HOT_LAZY_EPOCHS * 32;
    Ok((count, start, saved))
}

fn pack(data: &[u8]) -> Result<Vec<u8>, StateError> {
    let (count, start, saved) = geometry(data, 6)?;
    if data.len() != hot_passive_bytes(count)? {
        return Err(StateError::Corrupt);
    }
    let market: [u8; 32] = data[16..48].try_into().unwrap();
    let mut checked = data.to_vec();
    HotPassiveMarket::load(&mut checked, &market)?;
    let mut out = Vec::with_capacity(data.len() - saved);
    out.extend_from_slice(&data[..start]);
    out[296] = RESEARCH_TAG;
    let mut offset = start;
    for _ in 0..HOT_LAZY_EPOCHS {
        out.extend_from_slice(&data[offset..offset + HOT_LAZY_EPOCH_HEADER]);
        offset += HOT_LAZY_EPOCH_HEADER;
        for i in 0..count {
            let row = &data[offset..offset + HOT_LAZY_ROW];
            if !hot_all_zero(row) {
                let seat = HEADER + i * SEAT;
                if row[..32] != data[seat..seat + 32] {
                    return Err(StateError::Corrupt);
                }
            }
            out.extend_from_slice(&row[32..]);
            offset += HOT_LAZY_ROW;
        }
    }
    out.extend_from_slice(&data[offset..]);
    Ok(out)
}

fn unpack(data: &[u8]) -> Result<Vec<u8>, StateError> {
    let (count, start, saved) = geometry(data, RESEARCH_TAG)?;
    if data.len() != hot_passive_bytes(count)? - saved {
        return Err(StateError::Corrupt);
    }
    let mut out = Vec::with_capacity(data.len() + saved);
    out.extend_from_slice(&data[..start]);
    out[296] = 6;
    let mut offset = start;
    for _ in 0..HOT_LAZY_EPOCHS {
        out.extend_from_slice(&data[offset..offset + HOT_LAZY_EPOCH_HEADER]);
        offset += HOT_LAZY_EPOCH_HEADER;
        for i in 0..count {
            let row = &data[offset..offset + COMPACT_ROW];
            if hot_all_zero(row) {
                out.extend_from_slice(&[0; 32]);
            } else {
                let seat = HEADER + i * SEAT;
                out.extend_from_slice(&data[seat..seat + 32]);
            }
            out.extend_from_slice(row);
            offset += COMPACT_ROW;
        }
    }
    out.extend_from_slice(&data[offset..]);
    let market: [u8; 32] = out[16..48].try_into().unwrap();
    HotPassiveMarket::load(&mut out, &market)?;
    Ok(out)
}

pub(super) fn assert_round_trip(data: &[u8]) {
    assert_sparse_round_trip(data);
    assert_whole_market_round_trip(data);
    let packed = pack(data).unwrap();
    let count = usize::from(get_u16(data, 12));
    assert_eq!(data.len() - packed.len(), count * HOT_LAZY_EPOCHS * 32);
    assert_eq!(unpack(&packed).unwrap(), data);
    let mut unsupported = packed.clone();
    let market: [u8; 32] = data[16..48].try_into().unwrap();
    assert!(HotPassiveMarket::load(&mut unsupported, &market).is_err());
    assert!(unpack(&packed[..packed.len() - 1]).is_err());
}

#[test]
fn compact_epoch_empty_and_authenticated_live_roster() {
    let q = hybrid_engine::Q64;
    for count in [1, 2, 4, 8] {
        let mut data = vec![0; hot_passive_bytes(count).unwrap()];
        initialize_passive_market(
            &mut data,
            count,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        assert_round_trip(&data);
        let mut m = HotPassiveMarket::load(&mut data, &[1; 32]).unwrap();
        m.claim_seat(0, &[7; 32]).unwrap();
        m.credit(0, 0, 1, &[7; 32], 100, [0, 0]).unwrap();
        m.place(false, 0, 1, &[7; 32], 100, q, q).unwrap();
        let (_, floors, ids) = m.execute_active(false, 100, 101, [100, 0]).unwrap();
        assert_eq!(ids, vec![1]);
        assert_round_trip(m.data);
        let mut corrupt = m.data.to_vec();
        let (_, start, _) = geometry(&corrupt, 6).unwrap();
        corrupt[start + HOT_LAZY_EPOCH_HEADER] ^= 1;
        assert!(pack(&corrupt).is_err());
        let mut compact = pack(m.data).unwrap();
        compact[start + HOT_LAZY_EPOCH_HEADER] ^= 1;
        assert!(unpack(&compact).is_err());
        m.claim(1, 0, 1, &[7; 32], floors).unwrap();
        assert_round_trip(m.data);
    }
}

/* Sparse epoch experiment, independent of the owner dictionary.
 * Retains every nonzero row byte, including the authenticated owner,
 * and every nonempty header, even if all of its claims have been paid.
 * Omits only canonical zero slots/rows. No production decoder.
 */
const SPARSE_TAG: u8 = 0x87;

fn sparse_pack(data: &[u8]) -> Result<Vec<u8>, StateError> {
    let (count, start, _) = geometry(data, 6)?;
    if data.len() != hot_passive_bytes(count)? {
        return Err(StateError::Corrupt);
    }
    let market: [u8; 32] = data[16..48].try_into().unwrap();
    let mut checked = data.to_vec();
    HotPassiveMarket::load(&mut checked, &market)?;
    let mut out = data[..start].to_vec();
    out[296] = SPARSE_TAG;
    out.push(0);
    let epoch_bytes = HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW;
    for slot in 0..HOT_LAZY_EPOCHS {
        let offset = start + slot * epoch_bytes;
        let epoch = &data[offset..offset + epoch_bytes];
        if hot_all_zero(epoch) {
            continue;
        }
        out[start] |= 1 << slot;
        out.extend_from_slice(&epoch[..HOT_LAZY_EPOCH_HEADER]);
        let mask = out.len();
        out.push(0);
        for i in 0..count {
            let r = HOT_LAZY_EPOCH_HEADER + i * HOT_LAZY_ROW;
            let row = &epoch[r..r + HOT_LAZY_ROW];
            if !hot_all_zero(row) {
                out[mask] |= 1 << i;
                out.extend_from_slice(row);
            }
        }
    }
    out.extend_from_slice(&data[start + HOT_LAZY_EPOCHS * epoch_bytes..]);
    Ok(out)
}

fn take<'a>(input: &mut &'a [u8], len: usize) -> Result<&'a [u8], StateError> {
    let (head, tail) = input.split_at_checked(len).ok_or(StateError::Corrupt)?;
    *input = tail;
    Ok(head)
}

fn sparse_unpack(data: &[u8]) -> Result<Vec<u8>, StateError> {
    let (count, start, _) = geometry(data, SPARSE_TAG)?;
    let full_len = hot_passive_bytes(count)?;
    // At most one slot mask plus four row masks of overhead.
    if data.len() < start + 1 || data.len() > full_len + 1 + HOT_LAZY_EPOCHS {
        return Err(StateError::Corrupt);
    }
    let mut input = &data[start..];
    let slot_mask = usize::from(take(&mut input, 1)?[0]);
    if slot_mask >> HOT_LAZY_EPOCHS != 0 {
        return Err(StateError::Corrupt);
    }
    let epoch_bytes = HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW;
    let mut out = vec![0; full_len];
    out[..start].copy_from_slice(&data[..start]);
    out[296] = 6;
    for slot in 0..HOT_LAZY_EPOCHS {
        if slot_mask & (1 << slot) == 0 {
            continue;
        }
        let offset = start + slot * epoch_bytes;
        let header = take(&mut input, HOT_LAZY_EPOCH_HEADER)?;
        if get_u64(header, 0) == 0 {
            return Err(StateError::Corrupt);
        }
        out[offset..offset + HOT_LAZY_EPOCH_HEADER].copy_from_slice(header);
        let row_mask = usize::from(take(&mut input, 1)?[0]);
        if row_mask == 0 || row_mask >> count != 0 {
            return Err(StateError::Corrupt);
        }
        for i in 0..count {
            if row_mask & (1 << i) == 0 {
                continue;
            }
            let row = take(&mut input, HOT_LAZY_ROW)?;
            if hot_all_zero(row) {
                return Err(StateError::Corrupt);
            }
            let r = offset + HOT_LAZY_EPOCH_HEADER + i * HOT_LAZY_ROW;
            out[r..r + HOT_LAZY_ROW].copy_from_slice(row);
        }
    }
    let suffix = start + HOT_LAZY_EPOCHS * epoch_bytes;
    if input.len() != full_len - suffix {
        return Err(StateError::Corrupt);
    }
    out[suffix..].copy_from_slice(input);
    let market: [u8; 32] = out[16..48].try_into().unwrap();
    HotPassiveMarket::load(&mut out, &market)?;
    // One canonical encoding for every validated state.
    if sparse_pack(&out)? != data {
        return Err(StateError::Corrupt);
    }
    Ok(out)
}

fn assert_sparse_round_trip(data: &[u8]) {
    let packed = sparse_pack(data).unwrap();
    assert_eq!(sparse_unpack(&packed).unwrap(), data);
    let mut unsupported = packed.clone();
    let market: [u8; 32] = data[16..48].try_into().unwrap();
    assert!(HotPassiveMarket::load(&mut unsupported, &market).is_err());
    let (_, start, _) = geometry(data, 6).unwrap();
    let mut bad_mask = packed.clone();
    bad_mask[start] |= 0x80;
    assert!(sparse_unpack(&bad_mask).is_err());
    assert!(sparse_unpack(&packed[..packed.len() - 1]).is_err());
    let mut trailing = packed;
    trailing.push(0);
    assert!(sparse_unpack(&trailing).is_err());
}

#[test]
fn sparse_epoch_capacity_history_and_exact_footprint() {
    let q = hybrid_engine::Q64;
    let mut data = vec![0; hot_passive_bytes(8).unwrap()];
    initialize_passive_market(
        &mut data,
        8,
        [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
        254,
        [6, 6],
        q,
    )
    .unwrap();
    assert_eq!(data.len(), 6032);
    assert_eq!(sparse_pack(&data).unwrap().len(), 3217);
    let mut m = HotPassiveMarket::load(&mut data, &[1; 32]).unwrap();
    let mut vaults = [0, 0];
    for i in 0..8u16 {
        let owner = [7 + i as u8; 32];
        m.claim_seat(i, &owner).unwrap();
        m.credit(0, i, 1, &owner, 400, vaults).unwrap();
        vaults[0] += 400;
    }
    for epoch in 1..=4u64 {
        for i in 0..8u16 {
            m.place(false, i, 1, &[7 + i as u8; 32], 100, q, q).unwrap();
        }
        let (_, floors, ids) = m.execute_active(false, 800, 808, vaults).unwrap();
        vaults = floors;
        assert_eq!(ids, vec![epoch]);
        assert_eq!(
            sparse_pack(m.data).unwrap().len(),
            3217 + epoch as usize * 705
        );
        assert_sparse_round_trip(m.data);
    }
    // Capacity has not been reduced: all four eight-maker rosters fit.
    // The sparse representation has a five-byte worst-case overhead.
    assert_eq!(sparse_pack(m.data).unwrap().len(), 6037);
    let (_, start, _) = geometry(m.data, 6).unwrap();
    let mut forged = sparse_pack(m.data).unwrap();
    forged[start + 1 + HOT_LAZY_EPOCH_HEADER + 1] ^= 1;
    assert!(sparse_unpack(&forged).is_err());
    // Fully claimed history is deliberately not discarded by compression.
    for i in 0..8u16 {
        let (_, _, floors) = m.claim(1, i, 1, &[7 + i as u8; 32], vaults).unwrap();
        vaults = floors;
    }
    assert_eq!(sparse_pack(m.data).unwrap().len(), 6037);
    let mut restored = sparse_unpack(&sparse_pack(m.data).unwrap()).unwrap();
    let mut restored = HotPassiveMarket::load(&mut restored, &[1; 32]).unwrap();
    assert!(restored.claim(1, 0, 1, &[7; 32], vaults).is_err());
    assert_eq!(HotPassiveMarket::floors(restored.data).unwrap(), vaults);
}

// Whole-market sparse representation. The original byte positions are
// implicit in bounded occupancy bitmaps, not user-provided row indices.
// Unlike the owner dictionary, no nonzero data is ever discarded.
const WHOLE_MARKET_TAG: u8 = 0x88;

fn encode_rows(out: &mut Vec<u8>, rows: &[u8], width: usize, count: usize) {
    assert!(count <= 32 && rows.len() == count * width);
    let mask_start = out.len();
    out.resize(mask_start + count.div_ceil(8), 0);
    for (i, row) in rows.chunks_exact(width).enumerate() {
        if !hot_all_zero(row) {
            out[mask_start + i / 8] |= 1 << (i % 8);
            out.extend_from_slice(row);
        }
    }
}

fn decode_rows(
    input: &mut &[u8],
    out: &mut [u8],
    width: usize,
    count: usize,
) -> Result<(), StateError> {
    assert!(count <= 32 && out.len() == width * count);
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

fn whole_market_pack(data: &[u8]) -> Result<Vec<u8>, StateError> {
    let (count, epoch_start, _) = geometry(data, 6)?;
    // Reuse the existing validated, lossless epoch encoder.
    let epochs = sparse_pack(data)?;
    let seat_end = HEADER + count * SEAT;
    let order_end = seat_end + count * 2 * MULTI_ORDER_SLOTS * ORDER;
    let suffix = hot_lazy_bytes(count)?;
    let passive_bytes = 16 + count * HOT_PASSIVE_ROW;
    let epoch_stream = &epochs[epoch_start..epochs.len() - passive_bytes];
    let mut out = data[..HEADER].to_vec();
    out[296] = WHOLE_MARKET_TAG;
    encode_rows(&mut out, &data[HEADER..seat_end], SEAT, count);
    encode_rows(
        &mut out,
        &data[seat_end..order_end],
        ORDER,
        count * 2 * MULTI_ORDER_SLOTS,
    );
    encode_rows(&mut out, &data[order_end..epoch_start], 16, count);
    let len = u16::try_from(epoch_stream.len()).map_err(|_| StateError::Corrupt)?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(epoch_stream);
    // Always retain the current sqrt price, even with no LP positions.
    out.extend_from_slice(&data[suffix..suffix + 16]);
    encode_rows(&mut out, &data[suffix + 16..], HOT_PASSIVE_ROW, count);
    Ok(out)
}

fn whole_market_unpack(data: &[u8]) -> Result<Vec<u8>, StateError> {
    let (count, epoch_start, _) = geometry(data, WHOLE_MARKET_TAG)?;
    let full_len = hot_passive_bytes(count)?;
    // Seven bytes of row masks at eight seats, two length bytes, and
    // at most five bytes of epoch masks. No unbounded allocations.
    if data.len() > full_len + 14 {
        return Err(StateError::Corrupt);
    }
    let seat_end = HEADER + count * SEAT;
    let order_end = seat_end + count * 2 * MULTI_ORDER_SLOTS * ORDER;
    let mut input = &data[HEADER..];
    let mut sparse = vec![0; epoch_start];
    sparse[..HEADER].copy_from_slice(&data[..HEADER]);
    sparse[296] = SPARSE_TAG;
    decode_rows(&mut input, &mut sparse[HEADER..seat_end], SEAT, count)?;
    decode_rows(
        &mut input,
        &mut sparse[seat_end..order_end],
        ORDER,
        count * 2 * MULTI_ORDER_SLOTS,
    )?;
    decode_rows(&mut input, &mut sparse[order_end..], 16, count)?;
    let epoch_len = usize::from(u16::from_le_bytes(take(&mut input, 2)?.try_into().unwrap()));
    let max_epoch = HOT_LAZY_EPOCHS * (HOT_LAZY_EPOCH_HEADER + count * HOT_LAZY_ROW + 1) + 1;
    if epoch_len == 0 || epoch_len > max_epoch {
        return Err(StateError::Corrupt);
    }
    sparse.extend_from_slice(take(&mut input, epoch_len)?);
    sparse.extend_from_slice(take(&mut input, 16)?);
    let row_start = sparse.len();
    sparse.resize(row_start + count * HOT_PASSIVE_ROW, 0);
    decode_rows(&mut input, &mut sparse[row_start..], HOT_PASSIVE_ROW, count)?;
    if !input.is_empty() {
        return Err(StateError::Corrupt);
    }
    let decoded = sparse_unpack(&sparse)?;
    if whole_market_pack(&decoded)? != data {
        return Err(StateError::Corrupt);
    }
    Ok(decoded)
}

fn assert_whole_market_round_trip(data: &[u8]) {
    let packed = whole_market_pack(data).unwrap();
    assert_eq!(whole_market_unpack(&packed).unwrap(), data);
    let market: [u8; 32] = data[16..48].try_into().unwrap();
    let mut fixed = data.to_vec();
    let mut output = vec![0; fixed.len() + 14];
    let n = compact_storage::encode(&mut fixed, &market, &mut output).unwrap();
    assert_eq!(&output[..n], packed);
    compact_storage::decode(&output[..n], &market, &mut fixed).unwrap();
    assert_eq!(fixed, data);
    assert!(compact_storage::decode(&output[..n], &[99; 32], &mut fixed).is_err());
    assert!(compact_storage::decode(&output[..n - 1], &market, &mut fixed).is_err());
    assert!(compact_storage::decode(&output[..n + 1], &market, &mut fixed).is_err());
    fixed.copy_from_slice(data);
    assert!(compact_storage::encode(&mut fixed, &market, &mut output[..n - 1]).is_err());
    let mut unsupported = packed.clone();
    let market: [u8; 32] = data[16..48].try_into().unwrap();
    assert!(HotPassiveMarket::load(&mut unsupported, &market).is_err());
    assert!(whole_market_unpack(&packed[..packed.len() - 1]).is_err());
    let mut trailing = packed;
    trailing.push(0);
    assert!(whole_market_unpack(&trailing).is_err());
}

#[test]
fn whole_market_sparse_eight_maker_lifecycle_both_sides() {
    let q = hybrid_engine::Q64;
    for bid in [false, true] {
        let mut data = vec![0; hot_passive_bytes(8).unwrap()];
        initialize_passive_market(
            &mut data,
            8,
            [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
            254,
            [6, 6],
            q,
        )
        .unwrap();
        assert_eq!(whole_market_pack(&data).unwrap().len(), 346);
        let mut m = HotPassiveMarket::load(&mut data, &[1; 32]).unwrap();
        let mut vaults = [0u64; 2];
        let asset = usize::from(bid);
        for i in 0..8u16 {
            let owner = [7 + i as u8; 32];
            m.claim_seat(i, &owner).unwrap();
            m.credit(asset as u8, i, 1, &owner, 100, vaults).unwrap();
            vaults[asset] += 100;
            m.place(bid, i, 1, &owner, 100, q, q).unwrap();
        }
        assert_eq!(whole_market_pack(m.data).unwrap().len(), 1306);
        assert_whole_market_round_trip(m.data);
        // Cancel and replace an order, preserving the original slot and
        // monotonic sequence across compression.
        m.cancel(bid, 0, 1, &[7; 32], 1).unwrap();
        assert_whole_market_round_trip(m.data);
        m.place(bid, 0, 1, &[7; 32], 100, q, q).unwrap();
        assert_eq!(whole_market_pack(m.data).unwrap().len(), 1306);
        let (_, floors, ids) = m
            .execute_active(bid, 800, if bid { 800 } else { 808 }, vaults)
            .unwrap();
        assert_eq!(ids, vec![1]);
        vaults = floors;
        assert_eq!(whole_market_pack(m.data).unwrap().len(), 1755);
        assert_whole_market_round_trip(m.data);
        for i in 0..8u16 {
            let (_, _, floors) = m.claim(1, i, 1, &[7 + i as u8; 32], vaults).unwrap();
            vaults = floors;
            assert_whole_market_round_trip(m.data);
        }
        assert_eq!(whole_market_pack(m.data).unwrap().len(), 1627);
        let mut restored = whole_market_unpack(&whole_market_pack(m.data).unwrap()).unwrap();
        let mut loaded = HotPassiveMarket::load(&mut restored, &[1; 32]).unwrap();
        assert!(loaded.claim(1, 0, 1, &[7; 32], vaults).is_err());
        assert_eq!(HotPassiveMarket::floors(loaded.data).unwrap(), vaults);
    }
}

#[test]
fn whole_market_row_masks_reject_noncanonical_inputs() {
    let mut out = [0u8; 48];
    assert!(decode_rows(&mut &[0x80][..], &mut out, 48, 1).is_err());
    assert!(decode_rows(&mut &[1][..], &mut out, 48, 1).is_err());
    let mut redundant = vec![1];
    redundant.extend_from_slice(&[0; 48]);
    assert!(decode_rows(&mut redundant.as_slice(), &mut out, 48, 1).is_err());
    let mut row = [0; 48];
    row[47] = 1;
    let mut encoded = Vec::new();
    encode_rows(&mut encoded, &row, 48, 1);
    let mut input = encoded.as_slice();
    decode_rows(&mut input, &mut out, 48, 1).unwrap();
    assert_eq!(out, row);
    assert!(input.is_empty());
}

// Host-only model of a future versioned account boundary. No AccountView,
// resize syscall, rent transfer, instruction dispatch or CPI is implemented.
// The external market key and rent sponsor are inputs from the account
// context, not values trusted from the compressed bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ResizableFixture {
    market: [u8; 32],
    sponsor: [u8; 32],
    compact: Vec<u8>,
    lamports: u64,
    sponsor_balance: u64,
    vaults: [u64; 2],
}

#[derive(Clone, Copy)]
struct FixtureRent {
    per_byte: u64,
    overhead: u64,
}

impl FixtureRent {
    fn minimum(self, bytes: usize) -> Result<u64, StateError> {
        u64::try_from(bytes)
            .ok()
            .and_then(|n| n.checked_add(self.overhead))
            .and_then(|n| n.checked_mul(self.per_byte))
            .ok_or(StateError::Corrupt)
    }
}

impl ResizableFixture {
    fn load_bound(&self, market: &[u8; 32]) -> Result<Vec<u8>, StateError> {
        if *market != self.market {
            return Err(StateError::InvalidOwner);
        }
        let mut decoded = whole_market_unpack(&self.compact)?;
        HotPassiveMarket::load(&mut decoded, market)?;
        let floor = HotPassiveMarket::floors(&decoded)?;
        if (0..2).any(|a| self.vaults[a] < floor[a]) {
            return Err(StateError::Unauthorized);
        }
        Ok(decoded)
    }

    // Model a single atomic transaction: decode, run the existing state
    // transition, verify observed post-transfer balances, re-encode, plan
    // rent funding, then commit. No fallible steps after the commit point.
    // The callback is test-only; a real dispatcher must use typed opcodes
    // and authenticate the maker, token accounts and signer privileges.
    fn transition(
        &mut self,
        market: &[u8; 32],
        sponsor_signer: Option<&[u8; 32]>,
        rent: FixtureRent,
        max_top_up: u64,
        observed_post_vaults: [u64; 2],
        apply: impl FnOnce(&mut HotPassiveMarket<'_>, [u64; 2]) -> Result<[u64; 2], StateError>,
    ) -> Result<(), StateError> {
        let mut decoded = self.load_bound(market)?;
        if self.lamports != rent.minimum(self.compact.len())? {
            // Surplus donations and rent schedule changes require a
            // separate policy. Never silently transfer their ownership.
            return Err(StateError::Corrupt);
        }
        let before_count = get_u16(&decoded, 12);
        let identity = decoded[16..176].to_vec();
        let authority = decoded[224..256].to_vec();
        let expected_post = {
            let mut state = HotPassiveMarket::load(&mut decoded, market)?;
            apply(&mut state, self.vaults)?
        };
        HotPassiveMarket::load(&mut decoded, market)?;
        if get_u16(&decoded, 12) != before_count
            || decoded[16..176] != identity
            || decoded[224..256] != authority
            || expected_post != observed_post_vaults
        {
            return Err(StateError::Corrupt);
        }
        let floor = HotPassiveMarket::floors(&decoded)?;
        if (0..2).any(|a| observed_post_vaults[a] < floor[a]) {
            return Err(StateError::Unauthorized);
        }
        let next = whole_market_pack(&decoded)?;
        // Full eight-seat layout plus the maximum codec overhead.
        if next.len() > hot_passive_bytes(usize::from(before_count))? + 14
            || next.len().saturating_sub(self.compact.len()) > 10_240
        {
            return Err(StateError::Full);
        }
        let required = rent.minimum(next.len())?;
        let mut sponsor_balance = self.sponsor_balance;
        if required != self.lamports {
            if required > self.lamports {
                if sponsor_signer != Some(&self.sponsor) {
                    return Err(StateError::Unauthorized);
                }
                let delta = required - self.lamports;
                if delta > max_top_up {
                    return Err(StateError::Unauthorized);
                }
                sponsor_balance = sponsor_balance
                    .checked_sub(delta)
                    .ok_or(StateError::Unauthorized)?;
            } else {
                // A maker can always release a claim without the rent
                // sponsor signing. The refund destination is fixed by
                // authenticated account context, never by the caller.
                sponsor_balance = sponsor_balance
                    .checked_add(self.lamports - required)
                    .ok_or(StateError::Corrupt)?;
            }
        }
        self.compact = next;
        self.lamports = required;
        self.sponsor_balance = sponsor_balance;
        self.vaults = observed_post_vaults;
        Ok(())
    }
}

#[test]
fn resize_boundary_matches_fixed_layout_and_rolls_back() {
    let q = hybrid_engine::Q64;
    let market = [1; 32];
    let sponsor = [42; 32];
    // Derived from the pinned offline run's observed rent/size slope;
    // not a claim about rent on a live Solana cluster.
    let rent = FixtureRent {
        per_byte: 5080,
        overhead: 128,
    };
    let mut fixed = vec![0; hot_passive_bytes(8).unwrap()];
    initialize_passive_market(
        &mut fixed,
        8,
        [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
        254,
        [6, 6],
        q,
    )
    .unwrap();
    let compact = whole_market_pack(&fixed).unwrap();
    let mut model = ResizableFixture {
        market,
        sponsor,
        lamports: rent.minimum(compact.len()).unwrap(),
        compact,
        sponsor_balance: 100_000_000,
        vaults: [0, 0],
    };
    let total = model.lamports + model.sponsor_balance;
    assert_eq!(model.lamports, 2_407_920);
    let before = model.clone();
    for (key, payer, cap, observed) in [
        ([9; 32], Some(&sponsor), u64::MAX, [0, 0]),
        (market, None, u64::MAX, [0, 0]),
        (market, Some(&[43; 32]), u64::MAX, [0, 0]),
        (market, Some(&sponsor), 0, [0, 0]),
        (market, Some(&sponsor), u64::MAX, [1, 0]),
    ] {
        assert!(model
            .transition(&key, payer, rent, cap, observed, |m, v| {
                m.claim_seat(0, &[7; 32])?;
                Ok(v)
            })
            .is_err());
        assert_eq!(model, before);
    }
    let mut poor = model.clone();
    poor.sponsor_balance = 0;
    let poor_before = poor.clone();
    assert!(poor
        .transition(&market, Some(&sponsor), rent, u64::MAX, [0, 0], |m, v| {
            m.claim_seat(0, &[7; 32])?;
            Ok(v)
        })
        .is_err());
    assert_eq!(poor, poor_before);

    for i in 0..8u16 {
        let owner = [7 + i as u8; 32];
        let action = |m: &mut HotPassiveMarket<'_>, v: [u64; 2]| {
            m.claim_seat(i, &owner)?;
            m.credit(0, i, 1, &owner, 100, v)?;
            m.place(false, i, 1, &owner, 100, q, q)?;
            Ok([v[0] + 100, v[1]])
        };
        let old = model.vaults;
        let post = action(
            &mut HotPassiveMarket::load(&mut fixed, &market).unwrap(),
            old,
        )
        .unwrap();
        model
            .transition(&market, Some(&sponsor), rent, u64::MAX, post, action)
            .unwrap();
        assert_eq!(model.load_bound(&market).unwrap(), fixed);
        assert_eq!(model.lamports + model.sponsor_balance, total);
    }
    assert_eq!(model.compact.len(), 1306);
    let before = model.clone();
    let trade = |m: &mut HotPassiveMarket<'_>, v: [u64; 2]| {
        let (_, floors, ids) = m.execute_active(false, 800, 808, v)?;
        assert_eq!(ids, vec![1]);
        Ok(floors)
    };
    // An observed transfer mismatch must roll back the entire staged fill.
    assert!(model
        .transition(&market, Some(&sponsor), rent, u64::MAX, [0, 807], trade)
        .is_err());
    assert_eq!(model, before);
    let post = trade(
        &mut HotPassiveMarket::load(&mut fixed, &market).unwrap(),
        model.vaults,
    )
    .unwrap();
    model
        .transition(&market, Some(&sponsor), rent, u64::MAX, post, trade)
        .unwrap();
    assert_eq!(model.load_bound(&market).unwrap(), fixed);
    assert_eq!(model.compact.len(), 1755);
    for i in 0..8u16 {
        let action = |m: &mut HotPassiveMarket<'_>, v: [u64; 2]| {
            let (_, _, floors) = m.claim(1, i, 1, &[7 + i as u8; 32], v)?;
            Ok(floors)
        };
        let post = action(
            &mut HotPassiveMarket::load(&mut fixed, &market).unwrap(),
            model.vaults,
        )
        .unwrap();
        let old_sponsor_balance = model.sponsor_balance;
        model
            .transition(&market, None, rent, 0, post, action)
            .unwrap();
        assert_eq!(model.sponsor_balance - old_sponsor_balance, 16 * 5080);
        assert_eq!(model.load_bound(&market).unwrap(), fixed);
        assert_eq!(model.lamports + model.sponsor_balance, total);
    }
    assert_eq!(model.compact.len(), 1627);
    assert_eq!(model.vaults, [0, 8]);
    let before = model.clone();
    assert!(model
        .transition(&market, Some(&sponsor), rent, 0, [0, 8], |m, v| {
            let (_, _, floors) = m.claim(1, 0, 1, &[7; 32], v)?;
            Ok(floors)
        })
        .is_err());
    assert_eq!(model, before);
}
