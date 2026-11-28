//! On-chain-compatible fixed binary frozen-epoch storage.
//!
//! This module is a state primitive, not an executable sealing/withdrawal
//! instruction. A future processor MUST authenticate program ownership,
//! market PDA, signer/seat, epoch derivation, custody and token CPI before
//! using any state transition. Solana's transaction rollback must encompass
//! both claimed-bit changes and SPL transfers.
pub const FROZEN_EPOCH_BYTES: usize = 912;
pub const MAX_FROZEN_MAKERS: u32 = 4096;
pub const FROZEN_EPOCH_MAGIC: [u8; 8] = *b"HYBEPOCH";
pub const FROZEN_EPOCH_VERSION: u8 = 1;
pub const FROZEN_EPOCH_COMPACT_VERSION: u8 = 2;
pub const FROZEN_STATUS_SEALED: u8 = 1;
const REMAINING_TOTALS_OFFSET: usize = 352;
const CLAIM_BITMAP_OFFSET: usize = 400;
const CLAIM_BITMAP_BYTES: usize = 512;

/// V2 retains the complete header and one bit per maker, rounded to a word.
/// The immutable roster determines the exact account size; no extra tail.
pub fn compact_epoch_bytes(maker_count: u32) -> Result<usize, FrozenEpochError> {
    if maker_count == 0 || maker_count > MAX_FROZEN_MAKERS {
        return Err(FrozenEpochError::InvalidState);
    }
    Ok(CLAIM_BITMAP_OFFSET + maker_count.div_ceil(64) as usize * 8)
}

fn epoch_bytes(version: u8, maker_count: u32) -> Result<usize, FrozenEpochError> {
    match version {
        FROZEN_EPOCH_VERSION => Ok(FROZEN_EPOCH_BYTES),
        FROZEN_EPOCH_COMPACT_VERSION => compact_epoch_bytes(maker_count),
        _ => Err(FrozenEpochError::InvalidState),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrozenEpochError {
    BufferSize,
    InvalidState,
    InvalidSeat,
    AlreadyClaimed,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrozenEpochHeader {
    pub bump: u8,
    /// 0 = ask, 1 = bid.
    pub side: u8,
    pub market: [u8; 32],
    /// Protocol-authorized epoch sealer, not proof of having sealed correctly.
    pub authority: [u8; 32],
    pub program: [u8; 32],
    pub genesis: [u8; 32],
    pub epoch_id: u64,
    pub tick_sqrt_price_x64: u128,
    pub commitment: [u8; 32],
    pub claim_root: [u8; 32],
    pub maker_count: u32,
    /// baseDebit, baseCredit, quoteDebit, quoteCredit, baseFee, quoteFee.
    pub totals: [u64; 6],
    pub base_vault: [u8; 32],
    pub quote_vault: [u8; 32],
}

impl FrozenEpochHeader {
    #[inline(never)]
    pub fn validate(&self) -> Result<(), FrozenEpochError> {
        if self.side > 1
            || self.maker_count == 0
            || self.maker_count > MAX_FROZEN_MAKERS
            || self.tick_sqrt_price_x64 == 0
            || [
                &self.market,
                &self.authority,
                &self.program,
                &self.genesis,
                &self.commitment,
                &self.claim_root,
                &self.base_vault,
                &self.quote_vault,
            ]
            .contains(&&[0; 32])
            || self.base_vault == self.quote_vault
        {
            return Err(FrozenEpochError::InvalidState);
        }
        let [base_debit, base_credit, quote_debit, quote_credit, base_fee, quote_fee] = self.totals;
        if (self.side == 0
            && (base_debit == 0 || base_credit != 0 || quote_debit != 0 || base_fee != 0))
            || (self.side == 1
                && (base_credit == 0 || base_debit != 0 || quote_credit != 0 || quote_fee != 0))
        {
            return Err(FrozenEpochError::InvalidState);
        }
        Ok(())
    }

    /// Initialize a *new* zero-filled, rent-exempt account supplied by the
    /// caller. Ownership/PDA/sealer authorization must be checked upstream.
    pub fn initialize(&self, data: &mut [u8]) -> Result<(), FrozenEpochError> {
        self.initialize_version(data, FROZEN_EPOCH_VERSION)
    }

    /// Initialize canonical roster-sized V2 storage without changing the
    /// commitment or claim proof domain.
    pub fn initialize_compact(&self, data: &mut [u8]) -> Result<(), FrozenEpochError> {
        self.initialize_version(data, FROZEN_EPOCH_COMPACT_VERSION)
    }

    #[inline(never)]
    fn initialize_version(&self, data: &mut [u8], version: u8) -> Result<(), FrozenEpochError> {
        if data.len() != epoch_bytes(version, self.maker_count)? {
            return Err(FrozenEpochError::BufferSize);
        }
        self.validate()?;
        if data.iter().any(|byte| *byte != 0) {
            return Err(FrozenEpochError::InvalidState);
        }
        // All bytes were verified zero above. Use a fixed-size prefix
        // to share the same field stores for both layouts without repeated
        // dynamic slice-bound checks; leave the verified-zero bitmap alone.
        let data: &mut [u8; CLAIM_BITMAP_OFFSET] = data[..CLAIM_BITMAP_OFFSET]
            .try_into()
            .map_err(|_| FrozenEpochError::BufferSize)?;
        data[0..8].copy_from_slice(&FROZEN_EPOCH_MAGIC);
        data[8] = version;
        data[9] = self.bump;
        data[10] = FROZEN_STATUS_SEALED;
        data[11] = self.side;
        data[16..48].copy_from_slice(&self.market);
        data[48..80].copy_from_slice(&self.authority);
        data[80..112].copy_from_slice(&self.program);
        data[112..144].copy_from_slice(&self.genesis);
        data[144..152].copy_from_slice(&self.epoch_id.to_le_bytes());
        data[152..168].copy_from_slice(&self.tick_sqrt_price_x64.to_le_bytes());
        data[168..200].copy_from_slice(&self.commitment);
        data[200..232].copy_from_slice(&self.claim_root);
        data[232..236].copy_from_slice(&self.maker_count.to_le_bytes());
        for (i, total) in self.totals.iter().enumerate() {
            data[236 + 8 * i..244 + 8 * i].copy_from_slice(&total.to_le_bytes());
        }
        data[284..316].copy_from_slice(&self.base_vault);
        data[316..348].copy_from_slice(&self.quote_vault);
        for (i, total) in self.totals.iter().enumerate() {
            data[REMAINING_TOTALS_OFFSET + i * 8..REMAINING_TOTALS_OFFSET + (i + 1) * 8]
                .copy_from_slice(&total.to_le_bytes());
        }
        Ok(())
    }
}

// Count roster words and reject every set bit outside the roster, including
// unused bits in its final word. Preserve the persisted seat bitmap exactly.
fn checked_claim_popcount(bitmap: &[u8], maker_count: u32) -> Result<u32, FrozenEpochError> {
    let compact_bitmap_bytes = compact_epoch_bytes(maker_count)? - CLAIM_BITMAP_OFFSET;
    if bitmap.len() != CLAIM_BITMAP_BYTES && bitmap.len() != compact_bitmap_bytes {
        return Err(FrozenEpochError::InvalidState);
    }
    let full_words = (maker_count / 64) as usize;
    let tail_bits = maker_count % 64;
    let (live, mut unused) = bitmap.as_chunks::<8>().0.split_at(full_words);
    let mut count = 0u32;
    for chunk in live {
        count += u64::from_le_bytes(*chunk).count_ones();
    }
    if tail_bits != 0 {
        let (tail, rest) = unused.split_first().ok_or(FrozenEpochError::InvalidState)?;
        let word = u64::from_le_bytes(*tail);
        if word >> tail_bits != 0 {
            return Err(FrozenEpochError::InvalidState);
        }
        count += word.count_ones();
        unused = rest;
    }
    // Every unused word must still be zero. Avoid roster-boundary branches
    // on each word and popcount only the live portion of the roster.
    if unused.iter().any(|word| *word != [0; 8]) {
        return Err(FrozenEpochError::InvalidState);
    }
    Ok(count)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrozenEpochView {
    pub header: FrozenEpochHeader,
    pub claimed_count: u32,
    /// Remaining immutable-epoch asset liabilities, reconciled per claim.
    pub remaining: [u64; 6],
}

impl FrozenEpochView {
    /// Reject corrupt reserved bytes, uninitialized storage, claims outside
    /// the immutable maker roster and bitmap/count mismatches.
    #[inline(never)]
    pub fn decode(data: &[u8]) -> Result<Self, FrozenEpochError> {
        let account_len = data.len();
        if account_len < CLAIM_BITMAP_OFFSET || account_len > FROZEN_EPOCH_BYTES {
            return Err(FrozenEpochError::BufferSize);
        }
        let (prefix, bitmap) = data.split_at(CLAIM_BITMAP_OFFSET);
        let data: &[u8; CLAIM_BITMAP_OFFSET] = prefix
            .try_into()
            .map_err(|_| FrozenEpochError::BufferSize)?;
        if data[0..8] != FROZEN_EPOCH_MAGIC
            || data[10] != FROZEN_STATUS_SEALED
            || data[12..16] != [0; 4]
        {
            return Err(FrozenEpochError::InvalidState);
        }
        let maker_count = u32::from_le_bytes(
            data[232..236]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
        );
        if account_len != epoch_bytes(data[8], maker_count)? {
            return Err(FrozenEpochError::BufferSize);
        }
        let header = FrozenEpochHeader {
            bump: data[9],
            side: data[11],
            market: data[16..48]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            authority: data[48..80]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            program: data[80..112]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            genesis: data[112..144]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            epoch_id: u64::from_le_bytes(
                data[144..152]
                    .try_into()
                    .map_err(|_| FrozenEpochError::InvalidState)?,
            ),
            tick_sqrt_price_x64: u128::from_le_bytes(
                data[152..168]
                    .try_into()
                    .map_err(|_| FrozenEpochError::InvalidState)?,
            ),
            commitment: data[168..200]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            claim_root: data[200..232]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            maker_count,
            totals: core::array::from_fn(|i| {
                u64::from_le_bytes(
                    data[236 + 8 * i..244 + 8 * i]
                        .try_into()
                        .expect("fixed length"),
                )
            }),
            base_vault: data[284..316]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
            quote_vault: data[316..348]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
        };
        header.validate()?;
        let claimed_count = u32::from_le_bytes(
            data[348..352]
                .try_into()
                .map_err(|_| FrozenEpochError::InvalidState)?,
        );
        if claimed_count > header.maker_count {
            return Err(FrozenEpochError::InvalidState);
        }
        let remaining = core::array::from_fn(|i| {
            let start = REMAINING_TOTALS_OFFSET + i * 8;
            u64::from_le_bytes(data[start..start + 8].try_into().expect("fixed amount"))
        });
        if remaining
            .iter()
            .zip(header.totals)
            .any(|(left, total)| *left > total)
        {
            return Err(FrozenEpochError::InvalidState);
        }
        if claimed_count == 0 && remaining != header.totals {
            return Err(FrozenEpochError::InvalidState);
        }
        let popcount = checked_claim_popcount(bitmap, header.maker_count)?;
        if popcount != claimed_count {
            return Err(FrozenEpochError::InvalidState);
        }
        Ok(Self {
            header,
            claimed_count,
            remaining,
        })
    }

    pub fn is_claimed(self, data: &[u8], seat: u32) -> Result<bool, FrozenEpochError> {
        if seat >= self.header.maker_count
            || data.len() < CLAIM_BITMAP_OFFSET
            || data.len() != epoch_bytes(data[8], self.header.maker_count)?
        {
            return Err(FrozenEpochError::InvalidSeat);
        }
        let byte = CLAIM_BITMAP_OFFSET + (seat / 8) as usize;
        Ok(data[byte] & (1u8 << (seat % 8)) != 0)
    }

    /// Atomically update in-account residual liabilities and replay bitmap.
    ///
    /// Caller MUST have verified a trusted epoch root, maker signer, claimed
    /// leaf, and custody before calling. This must be committed in the same
    /// Solana instruction as every required checked SPL transfer. No token
    /// movement is performed by the state crate.
    pub fn record_claim(
        self,
        data: &mut [u8],
        seat: u32,
        amounts: [u64; 6],
    ) -> Result<(), FrozenEpochError> {
        if seat >= self.header.maker_count {
            return Err(FrozenEpochError::InvalidSeat);
        }
        let current = Self::decode(data)?;
        if current.header != self.header
            || current.remaining != self.remaining
            || current.claimed_count != self.claimed_count
        {
            return Err(FrozenEpochError::InvalidState);
        }
        if current.is_claimed(data, seat)? {
            return Err(FrozenEpochError::AlreadyClaimed);
        }
        let base = if self.header.side == 0 {
            amounts[0]
        } else {
            amounts[1]
        };
        if base == 0
            || amounts
                .iter()
                .zip(self.header.totals)
                .any(|(amount, total)| *amount > total)
            || (self.header.side == 0 && (amounts[1] != 0 || amounts[2] != 0 || amounts[4] != 0))
            || (self.header.side == 1 && (amounts[0] != 0 || amounts[3] != 0 || amounts[5] != 0))
        {
            return Err(FrozenEpochError::InvalidState);
        }
        // Precalculate ALL changes. No partial account writes on an error.
        let mut remaining = [0u64; 6];
        for i in 0..6 {
            remaining[i] = current.remaining[i]
                .checked_sub(amounts[i])
                .ok_or(FrozenEpochError::InvalidState)?;
        }
        let next_count = current
            .claimed_count
            .checked_add(1)
            .ok_or(FrozenEpochError::Overflow)?;
        for (i, total) in remaining.iter().enumerate() {
            data[REMAINING_TOTALS_OFFSET + i * 8..REMAINING_TOTALS_OFFSET + (i + 1) * 8]
                .copy_from_slice(&total.to_le_bytes());
        }
        let byte = CLAIM_BITMAP_OFFSET + (seat / 8) as usize;
        data[byte] |= 1u8 << (seat % 8);
        data[348..352].copy_from_slice(&next_count.to_le_bytes());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn header(count: u32) -> FrozenEpochHeader {
        FrozenEpochHeader {
            bump: 42,
            side: 0,
            market: [1; 32],
            authority: [2; 32],
            program: [3; 32],
            genesis: [4; 32],
            epoch_id: 17,
            tick_sqrt_price_x64: 1u128 << 64,
            commitment: [5; 32],
            claim_root: [6; 32],
            maker_count: count,
            totals: [100, 0, 0, 250, 0, 3],
            base_vault: [7; 32],
            quote_vault: [8; 32],
        }
    }
    #[test]
    fn frozen_header_roundtrip_and_single_claim() {
        let mut account = [0u8; FROZEN_EPOCH_BYTES];
        let expected = header(3);
        expected.initialize(&mut account).unwrap();
        let view = FrozenEpochView::decode(&account).unwrap();
        assert_eq!(view.header, expected);
        assert_eq!(view.claimed_count, 0);
        assert_eq!(view.is_claimed(&account, 2), Ok(false));
        view.record_claim(&mut account, 2, [10, 0, 0, 25, 0, 1])
            .unwrap();
        assert_eq!(FrozenEpochView::decode(&account).unwrap().claimed_count, 1);
        assert_eq!(
            FrozenEpochView::decode(&account).unwrap().remaining,
            [90, 0, 0, 225, 0, 2]
        );
        assert_eq!(view.is_claimed(&account, 2), Ok(true));
        // A stale snapshot is rejected before claim replay assessment.
        assert_eq!(
            view.record_claim(&mut account, 2, [10, 0, 0, 25, 0, 1]),
            Err(FrozenEpochError::InvalidState)
        );
        let current = FrozenEpochView::decode(&account).unwrap();
        assert_eq!(
            current.record_claim(&mut account, 2, [10, 0, 0, 25, 0, 1]),
            Err(FrozenEpochError::AlreadyClaimed)
        );
        assert_eq!(
            view.record_claim(&mut account, 3, [10, 0, 0, 25, 0, 1]),
            Err(FrozenEpochError::InvalidSeat)
        );
    }
    #[test]
    fn bitmap_4096_boundary_and_out_of_roster_poison() {
        let mut account = [0u8; FROZEN_EPOCH_BYTES];
        header(MAX_FROZEN_MAKERS).initialize(&mut account).unwrap();
        let view = FrozenEpochView::decode(&account).unwrap();
        view.record_claim(&mut account, 4095, [10, 0, 0, 25, 0, 1])
            .unwrap();
        assert_eq!(FrozenEpochView::decode(&account).unwrap().claimed_count, 1);
        assert_eq!(
            view.record_claim(&mut account, 4096, [10, 0, 0, 25, 0, 1]),
            Err(FrozenEpochError::InvalidSeat)
        );
        let mut smaller = [0u8; FROZEN_EPOCH_BYTES];
        header(3).initialize(&mut smaller).unwrap();
        smaller[CLAIM_BITMAP_OFFSET] = 1u8 << 7;
        smaller[348..352].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            FrozenEpochView::decode(&smaller),
            Err(FrozenEpochError::InvalidState)
        );
    }
    #[test]
    fn corrupt_state_reserved_bytes_and_replayed_snapshot_fail() {
        let mut account = [0u8; FROZEN_EPOCH_BYTES];
        header(3).initialize(&mut account).unwrap();
        let initial = FrozenEpochView::decode(&account).unwrap();
        assert_eq!(
            header(3).initialize(&mut account),
            Err(FrozenEpochError::InvalidState)
        );
        initial
            .record_claim(&mut account, 0, [10, 0, 0, 25, 0, 1])
            .unwrap();
        // A previously decoded view can only update the current, validated
        // account, never a stale snapshot of a different header.
        account[168] ^= 1;
        assert_eq!(
            initial.record_claim(&mut account, 1, [10, 0, 0, 25, 0, 1]),
            Err(FrozenEpochError::InvalidState)
        );
        account[168] ^= 1;
        account[12] = 1;
        assert_eq!(
            FrozenEpochView::decode(&account),
            Err(FrozenEpochError::InvalidState)
        );
    }
    // Independent slow oracle matching the former per-seat validator.
    fn reference_popcount(bitmap: &[u8], maker_count: u32) -> Result<u32, FrozenEpochError> {
        let mut count = 0u32;
        for seat in 0..MAX_FROZEN_MAKERS {
            if bitmap[(seat / 8) as usize] & (1u8 << (seat % 8)) != 0 {
                if seat >= maker_count {
                    return Err(FrozenEpochError::InvalidState);
                }
                count += 1;
            }
        }
        Ok(count)
    }

    #[test]
    fn word_bitmap_matches_reference_at_every_roster_boundary() {
        for maker_count in 1..=MAX_FROZEN_MAKERS {
            let mut bitmap = [0u8; CLAIM_BITMAP_BYTES];
            bitmap[0] |= 1;
            let last = maker_count - 1;
            bitmap[(last / 8) as usize] |= 1u8 << (last % 8);
            assert_eq!(
                checked_claim_popcount(&bitmap, maker_count),
                reference_popcount(&bitmap, maker_count)
            );
            if maker_count < MAX_FROZEN_MAKERS {
                bitmap[(maker_count / 8) as usize] |= 1u8 << (maker_count % 8);
                assert_eq!(
                    checked_claim_popcount(&bitmap, maker_count),
                    Err(FrozenEpochError::InvalidState)
                );
            }
        }
        assert_eq!(
            checked_claim_popcount(&[255; CLAIM_BITMAP_BYTES], MAX_FROZEN_MAKERS),
            Ok(MAX_FROZEN_MAKERS)
        );
        assert_eq!(
            checked_claim_popcount(&[0; CLAIM_BITMAP_BYTES], 0),
            Err(FrozenEpochError::InvalidState)
        );
    }

    #[test]
    fn every_unused_bitmap_bit_is_rejected() {
        for maker_count in [1, 7, 8, 9, 63, 64, 65, 127, 128, 129, 4095] {
            let mut bitmap = [0u8; CLAIM_BITMAP_BYTES];
            for seat in maker_count..MAX_FROZEN_MAKERS {
                let byte = (seat / 8) as usize;
                bitmap[byte] = 1u8 << (seat % 8);
                assert_eq!(
                    checked_claim_popcount(&bitmap, maker_count),
                    Err(FrozenEpochError::InvalidState)
                );
                bitmap[byte] = 0;
            }
            assert_eq!(checked_claim_popcount(&bitmap, maker_count), Ok(0));
        }
        assert_eq!(
            checked_claim_popcount(&[0; CLAIM_BITMAP_BYTES - 1], 1),
            Err(FrozenEpochError::InvalidState)
        );
        assert_eq!(
            checked_claim_popcount(&[0; CLAIM_BITMAP_BYTES], MAX_FROZEN_MAKERS + 1),
            Err(FrozenEpochError::InvalidState)
        );
    }

    #[test]
    fn word_bitmap_randomized_differential_and_count_mismatch() {
        let mut random = 0x6a09_e667_f3bc_c909u64;
        for maker_count in [1, 7, 8, 9, 63, 64, 65, 127, 128, 129, 4095, 4096] {
            for _ in 0..32 {
                let mut bitmap = [0u8; CLAIM_BITMAP_BYTES];
                for seat in 0..maker_count {
                    random ^= random << 13;
                    random ^= random >> 7;
                    random ^= random << 17;
                    if random & 1 != 0 {
                        bitmap[(seat / 8) as usize] |= 1u8 << (seat % 8);
                    }
                }
                let expected = reference_popcount(&bitmap, maker_count).unwrap();
                assert_eq!(checked_claim_popcount(&bitmap, maker_count), Ok(expected));
                if maker_count < MAX_FROZEN_MAKERS {
                    bitmap[CLAIM_BITMAP_BYTES - 1] |= 0x80;
                    assert_eq!(
                        checked_claim_popcount(&bitmap, maker_count),
                        reference_popcount(&bitmap, maker_count)
                    );
                }
            }
        }
        let mut data = [0u8; FROZEN_EPOCH_BYTES];
        header(65).initialize(&mut data).unwrap();
        data[CLAIM_BITMAP_OFFSET + 8] = 1;
        assert_eq!(
            FrozenEpochView::decode(&data),
            Err(FrozenEpochError::InvalidState)
        );
    }

    #[test]
    fn compact_epoch_matches_legacy_claim_transitions_at_every_roster_size() {
        let mut legacy = [0u8; FROZEN_EPOCH_BYTES];
        let mut storage = [0u8; FROZEN_EPOCH_BYTES];
        for count in 1..=MAX_FROZEN_MAKERS {
            legacy.fill(0);
            storage.fill(0);
            let h = header(count);
            let size = compact_epoch_bytes(count).unwrap();
            let compact = &mut storage[..size];
            h.initialize(&mut legacy).unwrap();
            h.initialize_compact(compact).unwrap();
            assert_eq!(compact[8], FROZEN_EPOCH_COMPACT_VERSION);
            assert_eq!(&compact[9..], &legacy[9..size]);
            let a = FrozenEpochView::decode(&legacy).unwrap();
            let b = FrozenEpochView::decode(compact).unwrap();
            assert_eq!(a, b);
            let seat = count - 1;
            let amounts = [10, 0, 0, 25, 0, 1];
            a.record_claim(&mut legacy, seat, amounts).unwrap();
            b.record_claim(compact, seat, amounts).unwrap();
            let after = FrozenEpochView::decode(compact).unwrap();
            assert_eq!(after, FrozenEpochView::decode(&legacy).unwrap());
            assert_eq!(after.is_claimed(compact, seat), Ok(true));
            assert_eq!(
                after.record_claim(compact, seat, amounts),
                Err(FrozenEpochError::AlreadyClaimed)
            );
            assert_eq!(&compact[9..], &legacy[9..size]);
        }
        assert_eq!(compact_epoch_bytes(1), Ok(408));
        assert_eq!(compact_epoch_bytes(8), Ok(408));
        assert_eq!(compact_epoch_bytes(4096), Ok(FROZEN_EPOCH_BYTES));
        assert!(compact_epoch_bytes(0).is_err());
        assert!(compact_epoch_bytes(4097).is_err());
    }

    #[test]
    fn compact_epoch_rejects_wrong_lengths_versions_and_unused_bits() {
        let mut data = [0u8; FROZEN_EPOCH_BYTES];
        let size = compact_epoch_bytes(3).unwrap();
        header(3).initialize_compact(&mut data[..size]).unwrap();
        assert!(FrozenEpochView::decode(&data[..size - 1]).is_err());
        assert!(FrozenEpochView::decode(&data[..size + 8]).is_err());
        assert!(FrozenEpochView::decode(&data).is_err());
        data[8] = FROZEN_EPOCH_VERSION;
        assert!(FrozenEpochView::decode(&data[..size]).is_err());
        data[8] = 3;
        assert!(FrozenEpochView::decode(&data[..size]).is_err());
        data[8] = FROZEN_EPOCH_COMPACT_VERSION;
        for seat in 3..64 {
            let offset = CLAIM_BITMAP_OFFSET + seat / 8;
            data[offset] = 1 << (seat % 8);
            data[348..352].copy_from_slice(&1u32.to_le_bytes());
            assert!(FrozenEpochView::decode(&data[..size]).is_err());
            data[offset] = 0;
        }
        data[348..352].fill(0);
        assert!(FrozenEpochView::decode(&data[..size]).is_ok());
    }

    #[test]
    fn malformed_totals_or_zero_authority_are_invalid() {
        let mut h = header(1);
        h.authority = [0; 32];
        assert_eq!(h.validate(), Err(FrozenEpochError::InvalidState));
        h = header(1);
        h.totals[2] = 1;
        assert_eq!(h.validate(), Err(FrozenEpochError::InvalidState));
    }
}
