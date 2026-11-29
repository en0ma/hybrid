//! Research-only V2 integrated market wire format. No legacy migration or
//! production initializer. Seat uniqueness/canonical authority provenance
//! must be enforced by future signed initialization and seat lifecycle.
use super::{get_u16, get_u64, put_u64, StateError};

pub const HEADER: usize = 320;
pub const SEAT: usize = 72;
pub const MAGIC: [u8; 8] = *b"HYBHOTP2";
pub const MAX_SEATS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WithdrawalPlan {
    pub asset: u8,
    pub seat: usize,
    pub free_after: u64,
    pub total_after: u64,
    pub floor_before: [u64; 2],
    pub floor_after: [u64; 2],
}

pub struct HotMarket<'a> {
    data: &'a mut [u8],
    count: usize,
}

impl<'a> HotMarket<'a> {
    pub fn load(data: &'a mut [u8], market: &[u8; 32]) -> Result<Self, StateError> {
        if data.len() < HEADER || data[..8] != MAGIC || data[8] != 2
            || data[14..16] != [0; 2] || data[16..48] != *market
            || data[288..320] != [0; 32]
        {
            return Err(StateError::Corrupt);
        }
        let count = usize::from(get_u16(data, 12));
        if count == 0 || count > MAX_SEATS || data.len() != HEADER + count * SEAT
            || data[48..80] == data[80..112] || data[112..144] == data[144..176]
            || [48, 80, 112, 144, 224].iter().any(|i| data[*i..*i + 32] == [0; 32])
        {
            return Err(StateError::Corrupt);
        }
        Ok(Self { data, count })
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

    fn floor(&self, asset: usize, total: u64) -> Result<u64, StateError> {
        // custody + outstanding lazy credits + protocol fees + passive
        // liabilities. Historic lazy debits have already left the vault.
        total.checked_add(get_u64(self.data, 192 + asset * 8))
            .and_then(|n| n.checked_add(get_u64(self.data, 208 + asset * 8)))
            .and_then(|n| n.checked_add(get_u64(self.data, 256 + asset * 8)))
            .ok_or(StateError::Corrupt)
    }

    pub fn plan(&self, asset: u8, index: u16, generation: u64, owner: &[u8; 32], amount: u64)
        -> Result<WithdrawalPlan, StateError>
    {
        if asset > 1 || amount == 0 || generation == 0 || usize::from(index) >= self.count {
            return Err(StateError::Corrupt);
        }
        let seat = HEADER + usize::from(index) * SEAT;
        if *owner == [0; 32] || self.data[seat..seat + 32] != *owner
            || get_u64(self.data, seat + 32) != generation
        {
            return Err(StateError::InvalidOwner);
        }
        let a = usize::from(asset);
        let free_after = get_u64(self.data, seat + 40 + a * 16)
            .checked_sub(amount).ok_or(StateError::Unauthorized)?;
        let total_after = get_u64(self.data, 176 + a * 8)
            .checked_sub(amount).ok_or(StateError::Corrupt)?;
        let floor_before = [
            self.floor(0, get_u64(self.data, 176))?,
            self.floor(1, get_u64(self.data, 184))?,
        ];
        let mut floor_after = floor_before;
        floor_after[a] = self.floor(a, total_after)?;
        Ok(WithdrawalPlan { asset, seat, free_after, total_after, floor_before, floor_after })
    }

    /// Validate and mutate under one exclusive borrow. Caller must verify
    /// vault coverage and invoke checked token CPI atomically in same tx.
    pub fn debit(&mut self, asset: u8, index: u16, generation: u64, owner: &[u8; 32],
        amount: u64, vault_amounts: [u64; 2]) -> Result<WithdrawalPlan, StateError>
    {
        let p = self.plan(asset, index, generation, owner, amount)?;
        let a = usize::from(asset);
        let mut after = vault_amounts;
        after[a] = after[a].checked_sub(amount).ok_or(StateError::Unauthorized)?;
        if (0..2).any(|i| vault_amounts[i] < p.floor_before[i] || after[i] < p.floor_after[i]) {
            return Err(StateError::Unauthorized);
        }
        put_u64(self.data, p.seat + 40 + a * 16, p.free_after);
        put_u64(self.data, 176 + a * 8, p.total_after);
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut b = vec![0; HEADER + 2 * SEAT];
        b[..8].copy_from_slice(&MAGIC);
        b[8] = 2;
        b[12..14].copy_from_slice(&2u16.to_le_bytes());
        b[16..48].fill(1);
        for (i, v) in [(48,2),(80,3),(112,4),(144,5),(224,6)] { b[i..i+32].fill(v); }
        for (i,v) in [(176,20),(184,100),(192,7),(200,11),(208,2),(216,3),(256,5),(264,9),(272,13),(280,17)] { put_u64(&mut b,i,v); }
        b[HEADER..HEADER+32].fill(7);
        put_u64(&mut b,HEADER+32,1);
        put_u64(&mut b,HEADER+40,20);
        put_u64(&mut b,HEADER+56,100);
        b[HEADER+SEAT..HEADER+SEAT+32].fill(8);
        put_u64(&mut b,HEADER+SEAT+32,2);
        b
    }
    #[test]
    fn only_two_counters_change_and_all_liabilities_remain() {
        let mut b = fixture();
        let mut expected = b.clone();
        put_u64(&mut expected,184,0);
        put_u64(&mut expected,HEADER+56,0);
        let p = HotMarket::load(&mut b,&[1;32]).unwrap()
            .debit(1,0,1,&[7;32],100,[34,123]).unwrap();
        assert_eq!(p.floor_before,[34,123]);
        assert_eq!(p.floor_after,[34,23]);
        assert_eq!(b,expected);
    }
    #[test]
    fn reject_stale_hints_owner_substitution_overdraw_and_bad_coverage() {
        let mut b = fixture();
        let before = b.clone();
        for (i,g,o,n,v) in [(0,2,7,100,[34,123]),(1,2,7,100,[34,123]),
            (0,1,8,100,[34,123]),(0,1,7,101,[34,123]),(0,1,7,100,[33,123]),
            (0,1,7,100,[34,122]),(2,1,7,100,[34,123])] {
            assert!(HotMarket::load(&mut b,&[1;32]).unwrap().debit(1,i,g,&[o;32],n,v).is_err());
            assert_eq!(b,before);
        }
        assert!(HotMarket::load(&mut b,&[2;32]).is_err());
        b[288] = 1;
        assert!(HotMarket::load(&mut b,&[1;32]).is_err());
    }
}
