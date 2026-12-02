//! Validated, borrowed legacy ASK/owner page view for same-tick direct fills.
//! No layout change, unsafe cast, or unvalidated caller-supplied row index.
//! The exclusive borrows tie validation to mutation; no intervening write.
use super::*;

pub struct DirectAskBook<'a> {
    orders: &'a mut [u8],
    owners: &'a mut [u8],
    rows: Vec<AskEntry>,
    roster: Vec<[u8; ASK_OWNER_BYTES]>,
}

impl<'a> DirectAskBook<'a> {
    pub fn new(orders: &'a mut [u8], owners: &'a mut [u8]) -> Result<Self, StateError> {
        if orders.len() != ASK_PAGE_BYTES || owners.len() != ASK_OWNER_PAGE_BYTES {
            return Err(StateError::BufferSize);
        }
        let len = usize::from(get_u16(orders, 0));
        if len == 0 || len > ASKS_PER_PAGE || usize::from(get_u16(owners, 0)) != len {
            return Err(StateError::Corrupt);
        }
        let links = |bytes: &[u8]| {
            let reserved: &[u8; 14] = bytes[2..16].try_into().expect("fixed header");
            PageLinks::decode_from(reserved)
        };
        if links(orders) != PageLinks::new(0, None, None) || links(owners) != links(orders) {
            return Err(StateError::Corrupt);
        }
        if !zero_page_tail(&orders[PAGE_HEADER_BYTES + len * ASK_ENTRY_BYTES..])
            || !zero_page_tail(&owners[PAGE_HEADER_BYTES + len * ASK_OWNER_BYTES..])
        {
            return Err(StateError::Corrupt);
        }
        let mut rows: Vec<AskEntry> = Vec::with_capacity(len);
        let mut roster = Vec::with_capacity(len);
        for index in 0..len {
            let start = PAGE_HEADER_BYTES + index * ASK_ENTRY_BYTES;
            let row = AskEntry::decode_from(&orders[start..start + ASK_ENTRY_BYTES]);
            row.validate()?;
            if rows.last().is_some_and(|prev| {
                (prev.price_x64, prev.sequence) >= (row.price_x64, row.sequence)
            }) || rows.iter().any(|prev| prev.sequence == row.sequence)
            {
                return Err(StateError::Corrupt);
            }
            let start = PAGE_HEADER_BYTES + index * ASK_OWNER_BYTES;
            let owner: [u8; ASK_OWNER_BYTES] = owners[start..start + ASK_OWNER_BYTES]
                .try_into()
                .map_err(|_| StateError::Corrupt)?;
            if owner == [0; ASK_OWNER_BYTES] {
                return Err(StateError::InvalidOwner);
            }
            rows.push(row);
            roster.push(owner);
        }
        Ok(Self {
            orders,
            owners,
            rows,
            roster,
        })
    }

    pub fn rows(&self) -> &[AskEntry] {
        &self.rows
    }

    pub fn roster(&self) -> &[[u8; ASK_OWNER_BYTES]] {
        &self.roster
    }

    /// Consume the validated view. Validate all amounts before the first
    /// mutation. Quantity-only changes cannot alter priority; forward
    /// compaction preserves relative order and unique sequences.
    pub fn apply(self, fills: &[u64]) -> Result<usize, StateError> {
        let len = self.rows.len();
        if fills.len() != len
            || !fills.iter().any(|amount| *amount > 0)
            || self
                .rows
                .iter()
                .zip(fills)
                .any(|(row, fill)| *fill > row.base_qty)
        {
            return Err(StateError::Corrupt);
        }
        let mut live = 0;
        for (index, (row, fill)) in self.rows.iter().zip(fills).enumerate() {
            let remaining = row.base_qty - fill;
            if remaining == 0 {
                continue;
            }
            let order_start = PAGE_HEADER_BYTES + index * ASK_ENTRY_BYTES;
            let order_dest = PAGE_HEADER_BYTES + live * ASK_ENTRY_BYTES;
            let owner_start = PAGE_HEADER_BYTES + index * ASK_OWNER_BYTES;
            let owner_dest = PAGE_HEADER_BYTES + live * ASK_OWNER_BYTES;
            if index != live {
                self.orders
                    .copy_within(order_start..order_start + ASK_ENTRY_BYTES, order_dest);
                self.owners
                    .copy_within(owner_start..owner_start + ASK_OWNER_BYTES, owner_dest);
            }
            if *fill != 0 {
                put_u64(self.orders, order_dest + 32, remaining);
            }
            live += 1;
        }
        // Only newly vacated slots require clearing. Previously unused
        // slots were proven zero under the same exclusive borrow.
        self.orders
            [PAGE_HEADER_BYTES + live * ASK_ENTRY_BYTES..PAGE_HEADER_BYTES + len * ASK_ENTRY_BYTES]
            .fill(0);
        self.owners
            [PAGE_HEADER_BYTES + live * ASK_OWNER_BYTES..PAGE_HEADER_BYTES + len * ASK_OWNER_BYTES]
            .fill(0);
        put_u16(self.orders, 0, live as u16);
        put_u16(self.owners, 0, live as u16);
        Ok(len - live)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(len: usize) -> (Vec<u8>, Vec<u8>) {
        let mut orders = AskPage::default();
        let mut owners = AskOwnerPage::default();
        let links = PageLinks::new(0, None, None);
        orders.set_links(links);
        owners.set_links(links);
        for (i, owner) in owners.owners[..len].iter_mut().enumerate() {
            orders
                .insert(AskEntry {
                    price_x64: hybrid_engine::Q64,
                    sqrt_price_x64: hybrid_engine::Q64,
                    base_qty: (i + 2) as u64,
                    sequence: (i + 1) as u64,
                })
                .unwrap();
            *owner = [i as u8 + 1; ASK_OWNER_BYTES];
        }
        owners.len = len as u16;
        let mut a = vec![0; ASK_PAGE_BYTES];
        let mut b = vec![0; ASK_OWNER_PAGE_BYTES];
        orders.encode_into(&mut a).unwrap();
        owners.encode_into(&mut b).unwrap();
        (a, b)
    }

    #[test]
    fn in_place_mutation_is_byte_identical_to_reference() {
        for len in 1..=ASKS_PER_PAGE {
            for pattern in 0..64 {
                let (mut a, mut b) = pages(len);
                let mut reference = AskPage::decode_from(&a).unwrap();
                let mut owners = AskOwnerPage::default();
                AskOwnerPage::decode_into(&b, &mut owners).unwrap();
                let mut fills: Vec<u64> = (0..len)
                    .map(|i| match (i + pattern) % 3 {
                        0 => 0,
                        1 => 1,
                        _ => (i + 2) as u64,
                    })
                    .collect();
                if fills.iter().all(|x| *x == 0) {
                    fills[0] = 1;
                }
                let removed = apply_lazy_ask_fills(&mut reference, &mut owners, &fills).unwrap();
                assert_eq!(
                    DirectAskBook::new(&mut a, &mut b).unwrap().apply(&fills),
                    Ok(removed)
                );
                let (mut expected_a, mut expected_b) = pages(len);
                reference.encode_into(&mut expected_a).unwrap();
                owners.encode_into(&mut expected_b).unwrap();
                assert_eq!(a, expected_a);
                assert_eq!(b, expected_b);
            }
            let (mut a, mut b) = pages(len);
            let fills: Vec<u64> = (0..len).map(|i| (i + 2) as u64).collect();
            assert_eq!(
                DirectAskBook::new(&mut a, &mut b).unwrap().apply(&fills),
                Ok(len)
            );
            assert!(a[PAGE_HEADER_BYTES..].iter().all(|x| *x == 0));
            assert!(b[PAGE_HEADER_BYTES..].iter().all(|x| *x == 0));
        }
    }

    #[test]
    fn rejects_corrupt_tails_and_overfill_without_mutation() {
        let (mut a, mut b) = pages(2);
        let original = (a.clone(), b.clone());
        assert!(DirectAskBook::new(&mut a, &mut b)
            .unwrap()
            .apply(&[3, 1])
            .is_err());
        assert_eq!((a.clone(), b.clone()), original);
        a[PAGE_HEADER_BYTES + 2 * ASK_ENTRY_BYTES] = 1;
        assert!(DirectAskBook::new(&mut a, &mut b).is_err());
        a = original.0;
        b[PAGE_HEADER_BYTES + 2 * ASK_OWNER_BYTES] = 1;
        assert!(DirectAskBook::new(&mut a, &mut b).is_err());
    }
}
