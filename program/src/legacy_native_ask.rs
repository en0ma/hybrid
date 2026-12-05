//! Native fixed-capacity legacy ASK and BID placement and cancellation.
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::pubkey::Pubkey;

pub(super) fn execute(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if accounts.len() != 4 && accounts.len() != 5 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let maker_index = accounts.len() - 1;
    if !accounts[maker_index].is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| !account.owned_by(program_id))
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| !account.is_writable())
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let index_bytes = 0u32.to_le_bytes();
    let (expected_ask, _) = Pubkey::find_program_address(
        &[b"ask-page", accounts[0].address().as_array(), &index_bytes],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if accounts[1].address().as_array() != &expected_ask.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }

    let market_data = accounts[0].try_borrow()?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let page = load_active_ask_page(&accounts[1])?;
    let links = page.links();
    if links.page_index != 0 || links.prev_page.is_some() || links.next_page.is_some() {
        return Err(ProgramError::InvalidAccountData);
    }

    let owner_data = accounts[2].try_borrow()?;
    let owner_page_uninitialized = market.reserved2 == [0; 32]
        && market.ask_count == 0
        && owner_data.iter().all(|byte| *byte == 0);
    if !owner_page_uninitialized {
        validate_owner_page_bytes(&owner_data, &page)?;
    }
    drop(owner_data);
    if market.ask_count as usize != page.len() {
        return Err(ProgramError::InvalidAccountData);
    }
    let sidecar_key = *accounts[2].address().as_array();
    if market.reserved2 != [0; 32] && market.reserved2 != sidecar_key {
        return Err(ProgramError::InvalidSeeds);
    }
    if market.reserved2 == [0; 32] && market.ask_count != 0 {
        return Err(ProgramError::InvalidAccountData);
    }

    let collateralized = market.collateralized_active();
    if collateralized {
        if accounts.len() != 5 {
            return Err(ProgramError::NotEnoughAccountKeys);
        }
    } else {
        if accounts.len() != 4 || data.first().copied() != Some(7) {
            return Err(ProgramError::InvalidInstructionData);
        }
    }

    let mut maker_balance = if collateralized {
        Some(load_maker_balance(
            program_id,
            &accounts[0],
            &accounts[3],
            &accounts[4],
        )?)
    } else {
        None
    };

    match data.first().copied() {
        Some(6) => {
            if data.len() != 41 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let sequence = market.next_sequence;
            let base_qty = u64::from_le_bytes(
                data[33..41]
                    .try_into()
                    .map_err(|_| ProgramError::InvalidInstructionData)?,
            );
            if sequence == 0 || base_qty == 0 || page.len() >= hybrid_state::ASKS_PER_PAGE {
                return Err(ProgramError::InvalidInstructionData);
            }
            let entry = hybrid_state::AskEntry {
                price_x64: u128::from_le_bytes(
                    data[1..17]
                        .try_into()
                        .map_err(|_| ProgramError::InvalidInstructionData)?,
                ),
                sqrt_price_x64: u128::from_le_bytes(
                    data[17..33]
                        .try_into()
                        .map_err(|_| ProgramError::InvalidInstructionData)?,
                ),
                base_qty,
                sequence,
            };
            hybrid_engine::validate_limit_ask(entry.as_limit_ask())
                .map_err(|_| ProgramError::InvalidInstructionData)?;
            let mut index = 0usize;
            while index < page.len() {
                let existing = page.entries[index];
                if existing.sequence == sequence {
                    return Err(ProgramError::InvalidInstructionData);
                }
                if existing.price_x64 > entry.price_x64
                    || (existing.price_x64 == entry.price_x64
                        && existing.sequence >= entry.sequence)
                {
                    break;
                }
                index += 1;
            }
            let next_sequence = sequence
                .checked_add(1)
                .ok_or(ProgramError::InvalidInstructionData)?;
            let next_count = market
                .ask_count
                .checked_add(1)
                .ok_or(ProgramError::InvalidInstructionData)?;
            maker_balance
                .as_mut()
                .ok_or(ProgramError::InvalidAccountData)?
                .lock_base(base_qty)
                .map_err(|_| ProgramError::InsufficientFunds)?;
            let old_len = page.len();

            {
                let mut ask_data = accounts[1].try_borrow_mut()?;
                insert_slot(&mut ask_data, index, old_len, hybrid_state::ASK_ENTRY_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::ASK_ENTRY_BYTES;
                ask_data[start..start + 16].copy_from_slice(&entry.price_x64.to_le_bytes());
                ask_data[start + 16..start + 32]
                    .copy_from_slice(&entry.sqrt_price_x64.to_le_bytes());
                ask_data[start + 32..start + 40].copy_from_slice(&entry.base_qty.to_le_bytes());
                ask_data[start + 40..start + 48].copy_from_slice(&entry.sequence.to_le_bytes());
            }
            {
                let mut owners = accounts[2].try_borrow_mut()?;
                if owner_page_uninitialized {
                    owners[2..16].copy_from_slice(&page.reserved);
                }
                insert_slot(&mut owners, index, old_len, hybrid_state::ASK_OWNER_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::ASK_OWNER_BYTES;
                owners[start..start + hybrid_state::ASK_OWNER_BYTES]
                    .copy_from_slice(accounts[maker_index].address().as_array());
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut()?;
                market_bytes[12..16].copy_from_slice(&next_count.to_le_bytes());
                market_bytes[32..40].copy_from_slice(&next_sequence.to_le_bytes());
                if market.reserved2 == [0; 32] {
                    market_bytes[96..128].copy_from_slice(&sidecar_key);
                }
            }
            store_maker_balance(
                &accounts[3],
                maker_balance
                    .as_ref()
                    .ok_or(ProgramError::InvalidAccountData)?,
            )
        }
        Some(7) => {
            if data.len() != 9 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let sequence = u64::from_le_bytes(
                data[1..9]
                    .try_into()
                    .map_err(|_| ProgramError::InvalidInstructionData)?,
            );
            if sequence == 0 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let mut index = 0usize;
            while index < page.len() && page.entries[index].sequence != sequence {
                index += 1;
            }
            if index == page.len() {
                return Err(ProgramError::InvalidInstructionData);
            }
            {
                let owners = accounts[2]
                    .try_borrow()
                    .map_err(|_| ProgramError::AccountBorrowFailed)?;
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::ASK_OWNER_BYTES;
                if owners[start..start + hybrid_state::ASK_OWNER_BYTES]
                    != *accounts[maker_index].address().as_array()
                {
                    return Err(ProgramError::InvalidArgument);
                }
            }
            let next_count = market
                .ask_count
                .checked_sub(1)
                .ok_or(ProgramError::InvalidAccountData)?;
            if let Some(balance) = maker_balance.as_mut() {
                balance
                    .unlock_base(page.entries[index].base_qty)
                    .map_err(|_| ProgramError::InvalidAccountData)?;
            }
            let old_len = page.len();

            {
                let mut ask_data = accounts[1].try_borrow_mut()?;
                remove_slot(&mut ask_data, index, old_len, hybrid_state::ASK_ENTRY_BYTES);
            }
            {
                let mut owners = accounts[2].try_borrow_mut()?;
                remove_slot(&mut owners, index, old_len, hybrid_state::ASK_OWNER_BYTES);
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut()?;
                market_bytes[12..16].copy_from_slice(&next_count.to_le_bytes());
            }
            if let Some(balance) = maker_balance.as_ref() {
                store_maker_balance(&accounts[3], balance)
            } else {
                Ok(())
            }
        }
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn load_active_ask_page(account: &AccountView) -> Result<Box<hybrid_state::AskPage>, ProgramError> {
    let data = account.try_borrow()?;
    let mut page = Box::new(hybrid_state::AskPage::default());
    hybrid_state::AskPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

pub(super) fn load_maker_balance(
    program_id: &Address,
    market: &AccountView,
    balance: &AccountView,
    maker: &AccountView,
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if !balance.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let (expected, _) = Pubkey::find_program_address(
        &[
            b"maker-balance",
            market.address().as_array(),
            maker.address().as_array(),
        ],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if balance.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let data = balance.try_borrow()?;
    let state = hybrid_state::MakerBalance::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != *market.address().as_array() || state.owner != *maker.address().as_array() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

pub(super) fn store_maker_balance(
    account: &AccountView,
    balance: &hybrid_state::MakerBalance,
) -> ProgramResult {
    let mut data = account.try_borrow_mut()?;
    balance
        .encode_into(&mut data)
        .map_err(|_| ProgramError::InvalidAccountData)
}

fn validate_owner_page_bytes(data: &[u8], asks: &hybrid_state::AskPage) -> ProgramResult {
    validate_owner_page_header(data, asks.len(), &asks.reserved)
}

fn validate_owner_page_header(data: &[u8], len: usize, reserved: &[u8; 14]) -> ProgramResult {
    if data.len() != hybrid_state::ASK_OWNER_PAGE_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let owner_len = usize::from(u16::from_le_bytes([data[0], data[1]]));
    if owner_len != len || data[2..16] != *reserved {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn insert_slot(data: &mut [u8], index: usize, old_len: usize, width: usize) {
    let start = hybrid_state::PAGE_HEADER_BYTES + index * width;
    let end = hybrid_state::PAGE_HEADER_BYTES + old_len * width;
    data.copy_within(start..end, start + width);
    data[..2].copy_from_slice(&((old_len + 1) as u16).to_le_bytes());
}

fn remove_slot(data: &mut [u8], index: usize, old_len: usize, width: usize) {
    let start = hybrid_state::PAGE_HEADER_BYTES + index * width;
    let end = hybrid_state::PAGE_HEADER_BYTES + old_len * width;
    data.copy_within(start + width..end, start);
    let tail = hybrid_state::PAGE_HEADER_BYTES + (old_len - 1) * width;
    data[tail..tail + width].fill(0);
    data[..2].copy_from_slice(&((old_len - 1) as u16).to_le_bytes());
}

pub(super) fn execute_bid(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if accounts.len() != 4 && accounts.len() != 5 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let maker_index = accounts.len() - 1;
    if !accounts[maker_index].is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| !account.owned_by(program_id))
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| !account.is_writable())
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let index_bytes = 0u32.to_le_bytes();
    let (expected_bid, _) = Pubkey::find_program_address(
        &[b"bid-page", accounts[0].address().as_array(), &index_bytes],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if accounts[1].address().as_array() != &expected_bid.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }

    let market_data = accounts[0].try_borrow()?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let page = load_active_bid_page(&accounts[1])?;
    let links = page.links();
    if links.page_index != 0 || links.prev_page.is_some() || links.next_page.is_some() {
        return Err(ProgramError::InvalidAccountData);
    }

    let bid_count = market.bid_count();
    let expected_tag = market.bid_owner_tag();
    let supplied_tag = owner_tag(accounts[2].address());
    let owner_data = accounts[2].try_borrow()?;
    let owner_page_uninitialized = expected_tag == [0; 16]
        && bid_count == 0
        && owner_data.len() == hybrid_state::BID_OWNER_PAGE_BYTES
        && owner_data.iter().all(|byte| *byte == 0);
    if !owner_page_uninitialized {
        validate_bid_owner_page_bytes(&owner_data, &page)?;
    }
    drop(owner_data);
    if bid_count as usize != page.len() {
        return Err(ProgramError::InvalidAccountData);
    }
    if expected_tag != [0; 16] && expected_tag != supplied_tag {
        return Err(ProgramError::InvalidSeeds);
    }
    if expected_tag == [0; 16] && bid_count != 0 {
        return Err(ProgramError::InvalidAccountData);
    }

    let collateralized = market.collateralized_active();
    if collateralized {
        if accounts.len() != 5 {
            return Err(ProgramError::NotEnoughAccountKeys);
        }
    } else if accounts.len() != 4 || data.first().copied() != Some(9) {
        return Err(ProgramError::InvalidInstructionData);
    }

    let mut maker_balance = if collateralized {
        Some(load_maker_balance(
            program_id,
            &accounts[0],
            &accounts[3],
            &accounts[4],
        )?)
    } else {
        None
    };

    match data.first().copied() {
        Some(8) => {
            if data.len() != 41 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let sequence = market.next_sequence;
            let base_qty = u64::from_le_bytes(
                data[33..41]
                    .try_into()
                    .map_err(|_| ProgramError::InvalidInstructionData)?,
            );
            if sequence == 0 || base_qty == 0 || page.len() >= hybrid_state::BIDS_PER_PAGE {
                return Err(ProgramError::InvalidInstructionData);
            }
            let entry = hybrid_state::BidEntry {
                price_x64: u128::from_le_bytes(
                    data[1..17]
                        .try_into()
                        .map_err(|_| ProgramError::InvalidInstructionData)?,
                ),
                sqrt_price_x64: u128::from_le_bytes(
                    data[17..33]
                        .try_into()
                        .map_err(|_| ProgramError::InvalidInstructionData)?,
                ),
                base_qty,
                sequence,
            };
            hybrid_engine::validate_limit_ask(entry.as_limit_ask())
                .map_err(|_| ProgramError::InvalidInstructionData)?;

            let mut index = 0usize;
            while index < page.len() {
                let existing = page.entries[index];
                if existing.sequence == sequence {
                    return Err(ProgramError::InvalidInstructionData);
                }
                if existing.price_x64 < entry.price_x64
                    || (existing.price_x64 == entry.price_x64 && existing.sequence > entry.sequence)
                {
                    break;
                }
                index += 1;
            }

            let next_sequence = sequence
                .checked_add(1)
                .ok_or(ProgramError::InvalidInstructionData)?;
            let next_count = bid_count
                .checked_add(1)
                .ok_or(ProgramError::InvalidInstructionData)?;
            let quote_lock = hybrid_engine::quote_for_base_at_price(base_qty, entry.price_x64)
                .map_err(|_| ProgramError::InvalidInstructionData)?;
            maker_balance
                .as_mut()
                .ok_or(ProgramError::InvalidAccountData)?
                .lock_quote(quote_lock)
                .map_err(|_| ProgramError::InsufficientFunds)?;
            let old_len = page.len();

            {
                let mut bid_data = accounts[1].try_borrow_mut()?;
                insert_slot(&mut bid_data, index, old_len, hybrid_state::BID_ENTRY_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::BID_ENTRY_BYTES;
                bid_data[start..start + 16].copy_from_slice(&entry.price_x64.to_le_bytes());
                bid_data[start + 16..start + 32]
                    .copy_from_slice(&entry.sqrt_price_x64.to_le_bytes());
                bid_data[start + 32..start + 40].copy_from_slice(&entry.base_qty.to_le_bytes());
                bid_data[start + 40..start + 48].copy_from_slice(&entry.sequence.to_le_bytes());
            }
            {
                let mut owners = accounts[2].try_borrow_mut()?;
                if owner_page_uninitialized {
                    owners[2..16].copy_from_slice(&page.reserved);
                }
                insert_slot(&mut owners, index, old_len, hybrid_state::BID_OWNER_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::BID_OWNER_BYTES;
                owners[start..start + hybrid_state::BID_OWNER_BYTES]
                    .copy_from_slice(accounts[maker_index].address().as_array());
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut()?;
                market_bytes[20..24].copy_from_slice(&next_count.to_le_bytes());
                market_bytes[32..40].copy_from_slice(&next_sequence.to_le_bytes());
                if expected_tag == [0; 16] {
                    market_bytes[24..32].copy_from_slice(&supplied_tag[0..8]);
                    market_bytes[40..48].copy_from_slice(&supplied_tag[8..16]);
                }
            }
            store_maker_balance(
                &accounts[3],
                maker_balance
                    .as_ref()
                    .ok_or(ProgramError::InvalidAccountData)?,
            )
        }
        Some(9) => {
            if data.len() != 9 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let sequence = u64::from_le_bytes(
                data[1..9]
                    .try_into()
                    .map_err(|_| ProgramError::InvalidInstructionData)?,
            );
            if sequence == 0 {
                return Err(ProgramError::InvalidInstructionData);
            }
            let mut index = 0usize;
            while index < page.len() && page.entries[index].sequence != sequence {
                index += 1;
            }
            if index == page.len() {
                return Err(ProgramError::InvalidInstructionData);
            }
            {
                let owners = accounts[2].try_borrow()?;
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::BID_OWNER_BYTES;
                if owners[start..start + hybrid_state::BID_OWNER_BYTES]
                    != *accounts[maker_index].address().as_array()
                {
                    return Err(ProgramError::InvalidArgument);
                }
            }

            let next_count = bid_count
                .checked_sub(1)
                .ok_or(ProgramError::InvalidAccountData)?;
            let unlock_quote = hybrid_engine::quote_for_base_at_price(
                page.entries[index].base_qty,
                page.entries[index].price_x64,
            )
            .map_err(|_| ProgramError::InvalidAccountData)?;
            if let Some(balance) = maker_balance.as_mut() {
                balance
                    .unlock_quote(unlock_quote)
                    .map_err(|_| ProgramError::InvalidAccountData)?;
            }
            let old_len = page.len();
            {
                let mut bid_data = accounts[1].try_borrow_mut()?;
                remove_slot(&mut bid_data, index, old_len, hybrid_state::BID_ENTRY_BYTES);
            }
            {
                let mut owners = accounts[2].try_borrow_mut()?;
                remove_slot(&mut owners, index, old_len, hybrid_state::BID_OWNER_BYTES);
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut()?;
                market_bytes[20..24].copy_from_slice(&next_count.to_le_bytes());
            }
            if let Some(balance) = maker_balance.as_ref() {
                store_maker_balance(&accounts[3], balance)
            } else {
                Ok(())
            }
        }
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn load_active_bid_page(account: &AccountView) -> Result<Box<hybrid_state::BidPage>, ProgramError> {
    let data = account.try_borrow()?;
    let mut page = Box::new(hybrid_state::BidPage::default());
    hybrid_state::BidPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

fn validate_bid_owner_page_bytes(data: &[u8], bids: &hybrid_state::BidPage) -> ProgramResult {
    validate_owner_page_header(data, bids.len(), &bids.reserved)
}

fn owner_tag(key: &Address) -> [u8; 16] {
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&key.as_array()[..16]);
    tag
}
