//! Research helper for writing only the two changed withdrawal counters.
//! Exact legacy layout. Caller must authenticate the full custody and maker
//! states and establish exclusive access; token CPI does not receive these
//! program-owned ledgers. No change to account identity or serialization ABI.
use super::*;

/// Store an already-validated withdrawal result without rewriting immutable
/// headers, the other asset's counters, or historical locked liabilities.
/// Both lengths and the asset are checked before any mutation.
pub fn store_withdrawal_fields(
    maker: &mut [u8],
    custody: &mut [u8],
    asset: u8,
    free_after: u64,
    total_after: u64,
) -> Result<(), StateError> {
    if maker.len() != MAKER_BALANCE_BYTES || custody.len() != CUSTODY_STATE_BYTES {
        return Err(StateError::BufferSize);
    }
    let (maker_offset, custody_offset) = match asset {
        0 => (80, 176),
        1 => (96, 184),
        _ => return Err(StateError::Corrupt),
    };
    put_u64(maker, maker_offset, free_after);
    put_u64(custody, custody_offset, total_after);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custody() -> CustodyState {
        CustodyState {
            magic: CUSTODY_MAGIC,
            version: STATE_VERSION,
            bump: 254,
            base_decimals: 6,
            quote_decimals: 9,
            reserved: [0; 4],
            market: [1; 32],
            base_mint: [2; 32],
            quote_mint: [3; 32],
            base_vault: [4; 32],
            quote_vault: [5; 32],
            total_base: 500,
            total_quote: 800,
        }
    }

    #[test]
    fn partial_writes_match_reference_for_both_assets() {
        for asset in [0, 1] {
            for amount in [1, 17, 100] {
                let mut m = MakerBalance::new(253, [1; 32], [6; 32]);
                m.free_base = 100;
                m.free_quote = 200;
                m.locked_base = 37;
                m.locked_quote = 59;
                let mut c = custody();
                let mut maker = [0; MAKER_BALANCE_BYTES];
                let mut custody_data = [0; CUSTODY_STATE_BYTES];
                m.encode_into(&mut maker).unwrap();
                c.encode_into(&mut custody_data).unwrap();
                let (free, total) = if asset == 0 {
                    m.free_base -= amount;
                    c.total_base -= amount;
                    (m.free_base, c.total_base)
                } else {
                    m.free_quote -= amount;
                    c.total_quote -= amount;
                    (m.free_quote, c.total_quote)
                };
                store_withdrawal_fields(&mut maker, &mut custody_data, asset, free, total)
                    .unwrap();
                let mut expected_maker = [0; MAKER_BALANCE_BYTES];
                let mut expected_custody = [0; CUSTODY_STATE_BYTES];
                m.encode_into(&mut expected_maker).unwrap();
                c.encode_into(&mut expected_custody).unwrap();
                assert_eq!(maker, expected_maker);
                assert_eq!(custody_data, expected_custody);
            }
        }
    }

    #[test]
    fn malformed_inputs_do_not_mutate_either_ledger() {
        let mut m = [1; MAKER_BALANCE_BYTES];
        let mut c = [2; CUSTODY_STATE_BYTES];
        assert!(store_withdrawal_fields(&mut m, &mut c, 2, 0, 0).is_err());
        assert!(store_withdrawal_fields(&mut m[..80], &mut c, 0, 0, 0).is_err());
        assert!(store_withdrawal_fields(&mut m, &mut c[..176], 1, 0, 0).is_err());
        assert_eq!(m, [1; MAKER_BALANCE_BYTES]);
        assert_eq!(c, [2; CUSTODY_STATE_BYTES]);
    }
}
