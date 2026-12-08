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
            m.place(false, i, 1, &[7 + i as u8; 32], 100, q, q)
                .unwrap();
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
