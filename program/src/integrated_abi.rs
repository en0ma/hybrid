//! Backend-independent integrated ABI classification. No account conversion.

pub(super) const MAGIC: [u8; 8] = hybrid_state::hot_market_probe::MAGIC;

pub(super) fn new_market_request(data: &[u8]) -> bool {
    data.len() == 19 && data[..2] == [47, 6]
}

pub(super) fn integrated_header(bytes: &[u8]) -> Result<bool, ()> {
    if !bytes.starts_with(&MAGIC) {
        return Ok(false);
    }
    if bytes.len() < hybrid_state::hot_market_probe::HEADER || bytes[296] != 6 {
        return Err(());
    }
    Ok(true)
}

pub(super) fn allowed_instruction(data: &[u8]) -> bool {
    matches!(data.first(), Some(6..=9 | 12..=14 | 47 | 50..=59))
        && (data.first() != Some(&47) || new_market_request(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializer_abi_is_disjoint() {
        assert!(!new_market_request(&[47, 6, 6]));
        assert!(!allowed_instruction(&[47, 6]));
        let mut data = [0; 19];
        data[..3].copy_from_slice(&[47, 6, 8]);
        assert!(allowed_instruction(&data));
        data[1] = 5;
        assert!(!allowed_instruction(&data));
    }

    #[test]
    fn malformed_integrated_headers_do_not_fall_through() {
        assert_eq!(integrated_header(&[0; 320]), Ok(false));
        assert_eq!(integrated_header(&MAGIC), Err(()));
        let mut data = [0; 320];
        data[..8].copy_from_slice(&MAGIC);
        for layout in 0..=7 {
            data[296] = layout;
            assert_eq!(
                integrated_header(&data),
                if layout == 6 { Ok(true) } else { Err(()) }
            );
        }
    }

    #[test]
    fn every_opcode_has_an_explicit_classification() {
        assert!(!allowed_instruction(&[]));
        for opcode in 0..=255u8 {
            assert_eq!(
                allowed_instruction(&[opcode]),
                matches!(opcode, 6..=9 | 12..=14 | 50..=59)
            );
        }
    }
}
