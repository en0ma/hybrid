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
