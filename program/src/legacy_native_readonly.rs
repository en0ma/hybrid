//! Native read-only legacy quote and plan handlers (opcodes 4, 5 and 10).
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::pubkey::Pubkey;

pub(super) fn execute(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    match data.first() {
        Some(4) => process_state_backed_match(accounts),
        Some(5) => process_multipage_state_backed_match(program_id, accounts, data),
        Some(10) => process_state_backed_plan(accounts),
        Some(22) => process_validate_linked_book(program_id, accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn process_state_backed_match(accounts: &[AccountView]) -> ProgramResult {
    if accounts.len() != 3 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }

    let market_data = accounts[0]
        .try_borrow()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let mut ask_pages = Vec::with_capacity(1);
    decode_and_push_ask_page(&accounts[1], &mut ask_pages)?;
    hybrid_state::validate_ask_chain(&ask_pages).map_err(|_| ProgramError::InvalidAccountData)?;

    let mut boundary_pages = Vec::with_capacity(1);
    decode_and_push_boundary_page(&accounts[2], &mut boundary_pages)?;
    hybrid_state::validate_boundary_chain(&boundary_pages)
        .map_err(|_| ProgramError::InvalidAccountData)?;

    let asks = ask_pages[0]
        .as_slice()
        .iter()
        .copied()
        .map(hybrid_state::AskEntry::as_limit_ask)
        .collect::<Vec<_>>();
    let boundaries = boundary_pages[0]
        .as_slice()
        .iter()
        .copied()
        .map(hybrid_state::BoundaryEntry::as_passive_boundary)
        .collect::<Vec<_>>();

    hybrid_engine::quote_buy_exact_in_levels(
        hybrid_engine::PassiveState {
            sqrt_price_x64: market.sqrt_price_x64,
            liquidity: market.liquidity,
        },
        &asks,
        &boundaries,
        20_000,
    )
    .map(|_| ())
    .map_err(|_| ProgramError::InvalidInstructionData)
}

fn process_state_backed_plan(accounts: &[AccountView]) -> ProgramResult {
    if accounts.len() != 3 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }

    let market_data = accounts[0].try_borrow()?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let mut ask_pages = Vec::with_capacity(1);
    decode_and_push_ask_page(&accounts[1], &mut ask_pages)?;
    hybrid_state::validate_ask_chain(&ask_pages).map_err(|_| ProgramError::InvalidAccountData)?;

    let mut boundary_pages = Vec::with_capacity(1);
    decode_and_push_boundary_page(&accounts[2], &mut boundary_pages)?;
    hybrid_state::validate_boundary_chain(&boundary_pages)
        .map_err(|_| ProgramError::InvalidAccountData)?;

    let asks = ask_pages[0]
        .as_slice()
        .iter()
        .copied()
        .map(hybrid_state::AskEntry::as_limit_ask)
        .collect::<Vec<_>>();
    let boundaries = boundary_pages[0]
        .as_slice()
        .iter()
        .copied()
        .map(hybrid_state::BoundaryEntry::as_passive_boundary)
        .collect::<Vec<_>>();

    hybrid_engine::plan_buy_exact_in_levels(
        hybrid_engine::PassiveState {
            sqrt_price_x64: market.sqrt_price_x64,
            liquidity: market.liquidity,
        },
        &asks,
        &boundaries,
        20_000,
    )
    .map(|_| ())
    .map_err(|_| ProgramError::InvalidInstructionData)
}

fn decode_and_push_ask_page(
    account: &AccountView,
    pages: &mut Vec<hybrid_state::AskPage>,
) -> ProgramResult {
    let data = account
        .try_borrow()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    pages.push(hybrid_state::AskPage::default());
    hybrid_state::AskPage::decode_into(&data, pages.last_mut().unwrap())
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(())
}

fn decode_and_push_boundary_page(
    account: &AccountView,
    pages: &mut Vec<hybrid_state::BoundaryPage>,
) -> ProgramResult {
    let data = account
        .try_borrow()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    let page = hybrid_state::BoundaryPage::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    pages.push(page);
    Ok(())
}

fn process_multipage_state_backed_match(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 3 {
        return Err(ProgramError::InvalidInstructionData);
    }

    let ask_page_count = usize::from(data[1]);
    let boundary_page_count = usize::from(data[2]);
    if ask_page_count == 0
        || boundary_page_count == 0
        || ask_page_count > 2
        || boundary_page_count > 2
    {
        return Err(ProgramError::InvalidInstructionData);
    }

    let expected_accounts = 1usize
        .checked_add(ask_page_count)
        .and_then(|count| count.checked_add(boundary_page_count))
        .ok_or(ProgramError::InvalidInstructionData)?;
    if accounts.len() != expected_accounts {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    if accounts.iter().any(|account| !account.owned_by(program_id)) {
        return Err(ProgramError::IncorrectProgramId);
    }

    let market_data = accounts[0]
        .try_borrow()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let market_key = accounts[0].address();
    let program_key = Pubkey::new_from_array(*program_id.as_array());
    for (index, account) in accounts[1..1 + ask_page_count].iter().enumerate() {
        let index_bytes = (index as u32).to_le_bytes();
        let (expected, _) = Pubkey::find_program_address(
            &[b"ask-page", market_key.as_array(), &index_bytes],
            &program_key,
        );
        if account.address().as_array() != &expected.to_bytes() {
            return Err(ProgramError::InvalidSeeds);
        }
    }

    let boundary_start = 1 + ask_page_count;
    for (index, account) in accounts[boundary_start..].iter().enumerate() {
        let index_bytes = (index as u32).to_le_bytes();
        let (expected, _) = Pubkey::find_program_address(
            &[b"boundary-page", market_key.as_array(), &index_bytes],
            &program_key,
        );
        if account.address().as_array() != &expected.to_bytes() {
            return Err(ProgramError::InvalidSeeds);
        }
    }

    let mut ask_pages = Vec::with_capacity(ask_page_count);
    for account in &accounts[1..1 + ask_page_count] {
        decode_and_push_ask_page(account, &mut ask_pages)?;
    }
    hybrid_state::validate_ask_chain(&ask_pages).map_err(|_| ProgramError::InvalidAccountData)?;
    let ask_count = ask_pages
        .iter()
        .map(hybrid_state::AskPage::len)
        .sum::<usize>();
    if ask_count > hybrid_state::ASKS_PER_PAGE / 2 {
        return Err(ProgramError::InvalidInstructionData);
    }

    let mut boundary_pages = Vec::with_capacity(boundary_page_count);
    for account in &accounts[boundary_start..] {
        decode_and_push_boundary_page(account, &mut boundary_pages)?;
    }
    hybrid_state::validate_boundary_chain(&boundary_pages)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let boundary_count = boundary_pages
        .iter()
        .map(hybrid_state::BoundaryPage::len)
        .sum::<usize>();
    if boundary_count > hybrid_state::BOUNDARIES_PER_PAGE / 2 {
        return Err(ProgramError::InvalidInstructionData);
    }

    let mut asks = Vec::with_capacity(ask_count);
    for page in &ask_pages {
        asks.extend(
            page.as_slice()
                .iter()
                .copied()
                .map(hybrid_state::AskEntry::as_limit_ask),
        );
    }

    let mut boundaries = Vec::with_capacity(boundary_count);
    for page in &boundary_pages {
        boundaries.extend(
            page.as_slice()
                .iter()
                .copied()
                .map(hybrid_state::BoundaryEntry::as_passive_boundary),
        );
    }

    hybrid_engine::quote_buy_exact_in_levels(
        hybrid_engine::PassiveState {
            sqrt_price_x64: market.sqrt_price_x64,
            liquidity: market.liquidity,
        },
        &asks,
        &boundaries,
        20_000,
    )
    .map(|_| ())
    .map_err(|_| ProgramError::InvalidInstructionData)
}

fn process_validate_linked_book(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 3 || (data[1] != 0 && data[1] != 1) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let count = usize::from(data[2]);
    if count == 0 || count > 8 || accounts.len() != 1 + 2 * count {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    if accounts.iter().any(|account| !account.owned_by(program_id)) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let market = hybrid_state::MarketHeader::decode_from(&accounts[0].try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let program_key = Pubkey::new_from_array(*program_id.as_array());
    let mut total = 0usize;
    if data[1] == 0 {
        let mut pages = Vec::with_capacity(count);
        for index in 0..count {
            let page_account = &accounts[1 + 2 * index];
            let sidecar_account = &accounts[2 + 2 * index];
            let index_bytes = (index as u32).to_le_bytes();
            let (expected, _) = Pubkey::find_program_address(
                &[b"ask-page", accounts[0].address().as_array(), &index_bytes],
                &program_key,
            );
            if page_account.address().as_array() != &expected.to_bytes()
                || page_account.address() == sidecar_account.address()
            {
                return Err(ProgramError::InvalidSeeds);
            }
            if index == 0 && market.reserved2 != *sidecar_account.address().as_array() {
                return Err(ProgramError::InvalidSeeds);
            }
            let page = load_active_ask_page(page_account)?;
            let owners = load_owner_page_box(sidecar_account)?;
            owners
                .validate_parallel(&page)
                .map_err(|_| ProgramError::InvalidAccountData)?;
            total = total
                .checked_add(page.len())
                .ok_or(ProgramError::InvalidAccountData)?;
            pages.push(*page);
        }
        hybrid_state::validate_ask_chain(&pages).map_err(|_| ProgramError::InvalidAccountData)?;
        if total != market.ask_count as usize {
            return Err(ProgramError::InvalidAccountData);
        }
    } else {
        let mut pages = Vec::with_capacity(count);
        for index in 0..count {
            let page_account = &accounts[1 + 2 * index];
            let sidecar_account = &accounts[2 + 2 * index];
            let index_bytes = (index as u32).to_le_bytes();
            let (expected, _) = Pubkey::find_program_address(
                &[b"bid-page", accounts[0].address().as_array(), &index_bytes],
                &program_key,
            );
            if page_account.address().as_array() != &expected.to_bytes()
                || page_account.address() == sidecar_account.address()
            {
                return Err(ProgramError::InvalidSeeds);
            }
            if index == 0 && market.bid_owner_tag() != owner_tag(sidecar_account.address()) {
                return Err(ProgramError::InvalidSeeds);
            }
            let page = load_active_bid_page(page_account)?;
            let owners = load_owner_page_box(sidecar_account)?;
            if owners.len() != page.len()
                || owners.links() != page.links()
                || owners.as_slice().contains(&[0; 32])
            {
                return Err(ProgramError::InvalidAccountData);
            }
            total = total
                .checked_add(page.len())
                .ok_or(ProgramError::InvalidAccountData)?;
            pages.push(*page);
        }
        hybrid_state::validate_bid_chain(&pages).map_err(|_| ProgramError::InvalidAccountData)?;
        if total != market.bid_count() as usize {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    Ok(())
}

pub(super) fn load_active_ask_page(
    account: &AccountView,
) -> Result<Box<hybrid_state::AskPage>, ProgramError> {
    let data = account.try_borrow()?;
    let mut page = Box::new(hybrid_state::AskPage::default());
    hybrid_state::AskPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

pub(super) fn load_active_bid_page(
    account: &AccountView,
) -> Result<Box<hybrid_state::BidPage>, ProgramError> {
    let data = account.try_borrow()?;
    let mut page = Box::new(hybrid_state::BidPage::default());
    hybrid_state::BidPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

pub(super) fn load_owner_page_box(
    account: &AccountView,
) -> Result<Box<hybrid_state::AskOwnerPage>, ProgramError> {
    let data = account.try_borrow()?;
    let mut page = Box::new(hybrid_state::AskOwnerPage::default());
    hybrid_state::AskOwnerPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

pub(super) fn owner_tag(key: &Address) -> [u8; 16] {
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&key.as_array()[..16]);
    tag
}
