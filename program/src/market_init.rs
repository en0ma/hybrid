use super::*;

/// Opcode 47: initialize a newly allocated, signed, zero-filled market and
/// its canonical empty head pages, activating custody in the same instruction.
/// Data: [47, base decimals, quote decimals]. Initial active-only defaults:
/// Q64 sqrt price, zero passive liquidity, unit lots and sequence 1.
/// Accounts: identical first nine accounts to opcode 11, then writable
/// canonical ASK page, ASK owners, BID page and BID owners at index zero.
#[inline(never)]
pub(super) fn initialize_active_market(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    initialize_active_market_impl(program_id, accounts, data, false)
}

// Internal candidate only. Do not dispatch until all trading and client
// consumers support the compact market policy.
#[allow(dead_code)]
pub(super) fn initialize_compact_market(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    initialize_active_market_impl(program_id, accounts, data, true)
}

#[inline(never)]
fn initialize_active_market_impl(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
    compact: bool,
) -> ProgramResult {
    if data.len() != 3 || data[0] != 47 || accounts.len() != 13 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let payer = &accounts[2];
    let system = &accounts[7];
    if !market.is_signer || !payer.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if market.owner != program_id
        || !market.is_writable
        || !payer.is_writable
        || *system.key != Pubkey::default()
        || market.data_len() != hybrid_state::MARKET_HEADER_BYTES
        || !Rent::get()?.is_exempt(market.lamports(), market.data_len())
        || market.try_borrow_data()?.iter().any(|byte| *byte != 0)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    for (i, account) in accounts.iter().enumerate() {
        if accounts[i + 1..]
            .iter()
            .any(|other| account.key == other.key)
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    // A new market must not inherit inventory or third-party token authority.
    validate_empty_vault(&accounts[5])?;
    validate_empty_vault(&accounts[6])?;
    let index = 0u32.to_le_bytes();
    let specs: [(&[u8], usize); 4] = [
        (b"ask-page", hybrid_state::ASK_PAGE_BYTES),
        (b"ask-owner-page", hybrid_state::ASK_OWNER_PAGE_BYTES),
        (b"bid-page", hybrid_state::BID_PAGE_BYTES),
        (b"bid-owner-page", hybrid_state::BID_OWNER_PAGE_BYTES),
    ];
    let mut bumps = [0u8; 4];
    for (i, (seed, _)) in specs.iter().enumerate() {
        let target = &accounts[9 + i];
        let (expected, bump) =
            Pubkey::find_program_address(&[seed, market.key.as_ref(), &index], program_id);
        if *target.key != expected {
            return Err(ProgramError::InvalidSeeds);
        }
        if *target.owner != Pubkey::default() || !target.data_is_empty() || !target.is_writable {
            return Err(ProgramError::InvalidAccountData);
        }
        bumps[i] = bump;
    }

    let mut header = hybrid_state::MarketHeader::new(1, hybrid_engine::Q64, 0, 1, 1);
    header.reserved2 = accounts[10].key.to_bytes();
    header.set_bid_owner_tag(owner_tag(accounts[12].key));
    header
        .encode_into(&mut market.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    // Reuse the existing custody validation and activation path. Any
    // subsequent page creation error rolls back custody and header writes.
    process_init_custody(program_id, &accounts[..9], &[11, data[1], data[2]])?;
    for (i, (seed, space)) in specs.iter().enumerate() {
        let target = &accounts[9 + i];
        create_program_pda(
            program_id,
            payer,
            target,
            system,
            &[seed, market.key.as_ref(), &index],
            bumps[i],
            if compact {
                hybrid_state::PAGE_HEADER_BYTES
            } else {
                *space
            },
        )?;
        encode_empty_head(target, i, compact)?;
    }
    // Only mark the layout after the custody initializer and all canonical
    // head accounts succeed. No migration of existing markets.
    if compact {
        let mut bytes = market.try_borrow_mut_data()?;
        let mut initialized = hybrid_state::MarketHeader::decode_from(&bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        initialized.flags |= hybrid_state::MARKET_FLAG_COMPACT_BOOK;
        initialized
            .encode_into(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    Ok(())
}

// Classic SPL accounts only. Reject frozen, delegated, native and externally
// closeable vaults before binding them; opcode 11 separately verifies mint
// and canonical vault authority. No changes to the legacy activation path.
fn validate_empty_vault(vault: &AccountInfo) -> ProgramResult {
    if *vault.owner != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let bytes = vault.try_borrow_data()?;
    if bytes.len() != 165
        || bytes[64..72] != [0; 8]
        || bytes[72..76] != [0; 4]
        || bytes[108] != 1
        || bytes[109..113] != [0; 4]
        || bytes[121..129] != [0; 8]
        || bytes[129..133] != [0; 4]
    {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

#[inline(never)]
fn encode_empty_head(target: &AccountInfo, index: usize, compact: bool) -> ProgramResult {
    encode_empty_head_bytes(&mut target.try_borrow_mut_data()?, index, compact)
}

#[inline(never)]
fn encode_empty_head_bytes(bytes: &mut [u8], index: usize, compact: bool) -> ProgramResult {
    let links = hybrid_state::PageLinks::new(0, None, None);
    let result = match index {
        0 => {
            let mut page = Box::new(hybrid_state::AskPage::default());
            page.set_links(links);
            if compact {
                page.encode_compact_into(bytes)
            } else {
                page.encode_into(bytes)
            }
        }
        2 => {
            let mut page = Box::new(hybrid_state::BidPage::default());
            page.set_links(links);
            if compact {
                page.encode_compact_into(bytes)
            } else {
                page.encode_into(bytes)
            }
        }
        1 | 3 => {
            let mut page = Box::new(hybrid_state::AskOwnerPage::default());
            page.set_links(links);
            if compact {
                page.encode_compact_into(bytes)
            } else {
                page.encode_into(bytes)
            }
        }
        _ => return Err(ProgramError::InvalidInstructionData),
    };
    result.map_err(|_| ProgramError::InvalidAccountData)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_empty_heads_match_legacy_prefixes() {
        for index in 0..4 {
            let mut compact = [0u8; hybrid_state::PAGE_HEADER_BYTES];
            let size = if index % 2 == 0 {
                hybrid_state::ASK_PAGE_BYTES
            } else {
                hybrid_state::ASK_OWNER_PAGE_BYTES
            };
            let mut legacy = vec![0u8; size];
            encode_empty_head_bytes(&mut compact, index, true).unwrap();
            encode_empty_head_bytes(&mut legacy, index, false).unwrap();
            assert_eq!(&compact[..], &legacy[..compact.len()]);
            assert!(legacy[compact.len()..].iter().all(|byte| *byte == 0));
            assert!(encode_empty_head_bytes(&mut compact, index, false).is_err());
        }
    }

    #[test]
    fn compact_layout_flag_round_trips_without_other_flag_changes() {
        let mut header = hybrid_state::MarketHeader::new(1, hybrid_engine::Q64, 0, 1, 1);
        header.enable_collateralized_active();
        assert!(!header.compact_book());
        header.flags |= hybrid_state::MARKET_FLAG_COMPACT_BOOK;
        let mut bytes = [0u8; hybrid_state::MARKET_HEADER_BYTES];
        header.encode_into(&mut bytes).unwrap();
        let decoded = hybrid_state::MarketHeader::decode_from(&bytes).unwrap();
        assert!(decoded.compact_book());
        assert!(decoded.collateralized_active());
        assert_eq!(decoded.flags, 5);
    }
}
