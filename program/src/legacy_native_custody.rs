//! Native legacy maker balance initialization and checked system CPI.
use super::legacy_native_ask::{load_maker_balance, store_maker_balance};
use pinocchio::{
    account::AccountView,
    address::Address,
    cpi::{invoke_signed, Seed, Signer},
    error::ProgramError,
    instruction::{InstructionAccount, InstructionView},
    ProgramResult,
};
use solana_program::{pubkey::Pubkey, rent::Rent, sysvar::Sysvar};

pub(super) fn initialize_balance(program_id: &Address, accounts: &[AccountView]) -> ProgramResult {
    let [market, custody, balance, maker, payer, system] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    load_custody(program_id, market, custody)?;
    let seeds: [&[u8]; 3] = [
        b"maker-balance",
        market.address().as_array(),
        maker.address().as_array(),
    ];
    let (expected, bump) =
        Pubkey::find_program_address(&seeds, &Pubkey::new_from_array(*program_id.as_array()));
    if balance.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    create_pda(
        program_id,
        payer,
        balance,
        system,
        &seeds,
        bump,
        hybrid_state::MAKER_BALANCE_BYTES,
    )?;
    let state = hybrid_state::MakerBalance::new(
        bump,
        *market.address().as_array(),
        *maker.address().as_array(),
    );
    state
        .encode_into(&mut balance.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

pub(super) fn load_custody(
    program_id: &Address,
    market: &AccountView,
    custody: &AccountView,
) -> Result<hybrid_state::CustodyState, ProgramError> {
    if !market.owned_by(program_id) || !custody.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let (expected, _) = Pubkey::find_program_address(
        &[b"custody", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if custody.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let state = hybrid_state::CustodyState::decode_from(&custody.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != *market.address().as_array() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

pub(super) fn create_pda(
    program_id: &Address,
    payer: &AccountView,
    target: &AccountView,
    system: &AccountView,
    seeds: &[&[u8]],
    bump: u8,
    space: usize,
) -> ProgramResult {
    let system_id = Address::new_from_array([0; 32]);
    if system.address() != &system_id || !payer.is_signer() || !payer.is_writable() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !target.owned_by(&system_id) || target.data_len() != 0 || !target.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    let required = Rent::get()
        .map_err(|e| ProgramError::from(u64::from(e)))?
        .minimum_balance(space);
    let bump_bytes = [bump];
    let mut signer_seeds: Vec<Seed> = seeds.iter().map(|seed| Seed::from(*seed)).collect();
    signer_seeds.push(Seed::from(bump_bytes.as_slice()));
    let signer = [Signer::from(signer_seeds.as_slice())];
    if target.lamports() == 0 {
        let mut data = [0u8; 52];
        data[4..12].copy_from_slice(&required.to_le_bytes());
        data[12..20].copy_from_slice(&(space as u64).to_le_bytes());
        data[20..].copy_from_slice(program_id.as_array());
        return invoke_signed(
            &InstructionView {
                program_id: &system_id,
                accounts: &[
                    InstructionAccount::writable_signer(payer.address()),
                    InstructionAccount::writable_signer(target.address()),
                ],
                data: &data,
            },
            &[payer, target],
            &signer,
        );
    }
    let top_up = required.saturating_sub(target.lamports());
    if top_up > 0 {
        let mut data = [0u8; 12];
        data[..4].copy_from_slice(&2u32.to_le_bytes());
        data[4..].copy_from_slice(&top_up.to_le_bytes());
        invoke_signed(
            &InstructionView {
                program_id: &system_id,
                accounts: &[
                    InstructionAccount::writable_signer(payer.address()),
                    InstructionAccount::writable(target.address()),
                ],
                data: &data,
            },
            &[payer, target],
            &[],
        )?;
    }
    let mut allocate = [0u8; 12];
    allocate[..4].copy_from_slice(&8u32.to_le_bytes());
    allocate[4..].copy_from_slice(&(space as u64).to_le_bytes());
    invoke_signed(
        &InstructionView {
            program_id: &system_id,
            accounts: &[InstructionAccount::writable_signer(target.address())],
            data: &allocate,
        },
        &[target],
        &signer,
    )?;
    let mut assign = [0u8; 36];
    assign[..4].copy_from_slice(&1u32.to_le_bytes());
    assign[4..].copy_from_slice(program_id.as_array());
    invoke_signed(
        &InstructionView {
            program_id: &system_id,
            accounts: &[InstructionAccount::writable_signer(target.address())],
            data: &assign,
        },
        &[target],
        &signer,
    )
}

pub(super) fn initialize_custody(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 3 || accounts.len() != 9 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let custody = &accounts[1];
    let payer = &accounts[2];
    let base_mint = &accounts[3];
    let quote_mint = &accounts[4];
    let base_vault = &accounts[5];
    let quote_vault = &accounts[6];
    let system_program = &accounts[7];
    let token_program = &accounts[8];

    if !market.owned_by(program_id) || token_program.address() != &pinocchio_token::ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    if !market.is_signer() || !market.is_writable() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    let mut market_header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if market_header.ask_count != 0
        || market_header.bid_count() != 0
        || market_header.collateralized_active()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let (expected_custody, custody_bump) = Pubkey::find_program_address(
        &[b"custody", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if custody.address().as_array() != &expected_custody.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let (vault_authority, _) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );

    let base_decimals = mint_decimals(base_mint)?;
    let quote_decimals = mint_decimals(quote_mint)?;
    if base_decimals != data[1]
        || quote_decimals != data[2]
        || base_mint.address() == quote_mint.address()
    {
        return Err(ProgramError::InvalidInstructionData);
    }

    let (base_vault_mint, base_vault_owner) = token_account_fields(base_vault)?;
    let (quote_vault_mint, quote_vault_owner) = token_account_fields(quote_vault)?;
    if base_vault_mint != *base_mint.address().as_array()
        || quote_vault_mint != *quote_mint.address().as_array()
        || base_vault_owner != vault_authority.to_bytes()
        || quote_vault_owner != vault_authority.to_bytes()
        || base_vault.address() == quote_vault.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    create_pda(
        program_id,
        payer,
        custody,
        system_program,
        &[b"custody", market.address().as_array()],
        custody_bump,
        hybrid_state::CUSTODY_STATE_BYTES,
    )?;

    let state = hybrid_state::CustodyState {
        magic: hybrid_state::CUSTODY_MAGIC,
        version: hybrid_state::STATE_VERSION,
        bump: custody_bump,
        base_decimals,
        quote_decimals,
        reserved: [0; 4],
        market: *market.address().as_array(),
        base_mint: *base_mint.address().as_array(),
        quote_mint: *quote_mint.address().as_array(),
        base_vault: *base_vault.address().as_array(),
        quote_vault: *quote_vault.address().as_array(),
        total_base: 0,
        total_quote: 0,
    };
    store_custody(custody, &state)?;
    market_header.enable_collateralized_active();
    let mut market_data = market.try_borrow_mut()?;
    market_header
        .encode_into(&mut market_data)
        .map_err(|_| ProgramError::InvalidAccountData)
}

pub(super) fn mint_decimals(account: &AccountView) -> Result<u8, ProgramError> {
    if !account.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = account.try_borrow()?;
    if data.len() < 82 || data[45] == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(data[44])
}

pub(super) fn token_account_fields(
    account: &AccountView,
) -> Result<([u8; 32], [u8; 32]), ProgramError> {
    if !account.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = account.try_borrow()?;
    if data.len() < 165 || data[108] == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok((
        data[0..32]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
        data[32..64]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
    ))
}

pub(super) fn store_custody(
    account: &AccountView,
    custody: &hybrid_state::CustodyState,
) -> ProgramResult {
    let mut data = account.try_borrow_mut()?;
    custody
        .encode_into(&mut data)
        .map_err(|_| ProgramError::InvalidAccountData)
}

fn process_deposit(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    if accounts.len() != 8 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let (asset, amount) = parse_asset_amount(data, 13)?;
    let market = &accounts[0];
    let custody_account = &accounts[1];
    let balance_account = &accounts[2];
    let maker = &accounts[3];
    let source = &accounts[4];
    let vault = &accounts[5];
    let mint = &accounts[6];
    let token_program = &accounts[7];
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let mut custody = load_custody(program_id, market, custody_account)?;
    let mut balance = load_maker_balance(program_id, market, balance_account, maker)?;
    let (source_mint, source_owner) = token_account_fields(source)?;
    if source_owner != *maker.address().as_array() {
        return Err(ProgramError::InvalidAccountData);
    }

    let (expected_mint, expected_vault, decimals) = if asset == 0 {
        (custody.base_mint, custody.base_vault, custody.base_decimals)
    } else {
        (
            custody.quote_mint,
            custody.quote_vault,
            custody.quote_decimals,
        )
    };
    if *mint.address().as_array() != expected_mint
        || *vault.address().as_array() != expected_vault
        || source_mint != expected_mint
    {
        return Err(ProgramError::InvalidAccountData);
    }

    transfer_checked(
        source,
        mint,
        vault,
        maker,
        token_program,
        (amount, decimals),
        None,
    )?;
    if asset == 0 {
        balance.free_base = balance
            .free_base
            .checked_add(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
        custody.total_base = custody
            .total_base
            .checked_add(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
    } else {
        balance.free_quote = balance
            .free_quote
            .checked_add(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
        custody.total_quote = custody
            .total_quote
            .checked_add(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
    }
    store_maker_balance(balance_account, &balance)?;
    store_custody(custody_account, &custody)
}

fn process_withdraw(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    if accounts.len() != 9 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let (asset, amount) = parse_asset_amount(data, 14)?;
    let market = &accounts[0];
    let custody_account = &accounts[1];
    let balance_account = &accounts[2];
    let maker = &accounts[3];
    let vault = &accounts[4];
    let destination = &accounts[5];
    let mint = &accounts[6];
    let vault_authority = &accounts[7];
    let token_program = &accounts[8];
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let mut custody = load_custody(program_id, market, custody_account)?;
    let mut balance = load_maker_balance(program_id, market, balance_account, maker)?;
    let (destination_mint, destination_owner) = token_account_fields(destination)?;
    if destination_owner != *maker.address().as_array() {
        return Err(ProgramError::InvalidAccountData);
    }
    let (expected_authority, authority_bump) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if vault_authority.address().as_array() != &expected_authority.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }

    let (expected_mint, expected_vault, decimals) = if asset == 0 {
        (custody.base_mint, custody.base_vault, custody.base_decimals)
    } else {
        (
            custody.quote_mint,
            custody.quote_vault,
            custody.quote_decimals,
        )
    };
    if *mint.address().as_array() != expected_mint
        || *vault.address().as_array() != expected_vault
        || destination_mint != expected_mint
    {
        return Err(ProgramError::InvalidAccountData);
    }

    if asset == 0 {
        balance.free_base = balance
            .free_base
            .checked_sub(amount)
            .ok_or(ProgramError::InsufficientFunds)?;
        custody.total_base = custody
            .total_base
            .checked_sub(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
    } else {
        balance.free_quote = balance
            .free_quote
            .checked_sub(amount)
            .ok_or(ProgramError::InsufficientFunds)?;
        custody.total_quote = custody
            .total_quote
            .checked_sub(amount)
            .ok_or(ProgramError::InvalidAccountData)?;
    }

    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[b"vault-authority", market.address().as_array(), &bump];
    transfer_checked(
        vault,
        mint,
        destination,
        vault_authority,
        token_program,
        (amount, decimals),
        Some(seeds),
    )?;
    store_maker_balance(balance_account, &balance)?;
    store_custody(custody_account, &custody)
}

pub(super) fn verify_aggregate_coverage(
    program_id: &Address,
    market: &AccountView,
    custody_account: &AccountView,
    guard: [&AccountView; 4],
) -> ProgramResult {
    let custody = load_custody(program_id, market, custody_account)?;
    let (pool_key, bump) = Pubkey::find_program_address(
        &[b"passive-pool", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    let (reserve_key, _) = Pubkey::find_program_address(
        &[b"lazy-reserve", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if guard[0].address().as_array() != &pool_key.to_bytes()
        || guard[1].address().as_array() != &reserve_key.to_bytes()
        || *guard[2].address().as_array() != custody.base_vault
        || *guard[3].address().as_array() != custody.quote_vault
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let pool = if guard[0].owned_by(program_id) {
        let state = hybrid_state::passive::PoolAccount::decode_from(&guard[0].try_borrow()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if state.market != *market.address().as_array() || state.bump != bump {
            return Err(ProgramError::InvalidAccountData);
        }
        state.pool
    } else if guard[0].owned_by(&Address::new_from_array([0; 32])) && guard[0].data_len() == 0 {
        hybrid_state::passive::PassivePool::default()
    } else {
        return Err(ProgramError::InvalidAccountData);
    };
    let (base, quote) = if guard[1].owned_by(program_id) {
        load_lazy_reserve(program_id, market, guard[1])?
            .vault_floor(custody.total_base, custody.total_quote)
            .map_err(|_| ProgramError::InvalidAccountData)?
    } else if guard[1].owned_by(&Address::new_from_array([0; 32])) && guard[1].data_len() == 0 {
        (custody.total_base, custody.total_quote)
    } else {
        return Err(ProgramError::InvalidAccountData);
    };
    let (authority, _) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if token_account_fields(guard[2])? != (custody.base_mint, authority.to_bytes())
        || token_account_fields(guard[3])? != (custody.quote_mint, authority.to_bytes())
    {
        return Err(ProgramError::InvalidAccountData);
    }
    pool.verify_vault_coverage(
        base,
        quote,
        checked_token_amount(guard[2])?,
        checked_token_amount(guard[3])?,
    )
    .map_err(|_| ProgramError::InsufficientFunds)
}

pub(super) fn load_lazy_reserve(
    program_id: &Address,
    market: &AccountView,
    account: &AccountView,
) -> Result<hybrid_state::lazy_reserve::LazyReserve, ProgramError> {
    if !account.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let (expected, bump) = Pubkey::find_program_address(
        &[b"lazy-reserve", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if account.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let state = hybrid_state::lazy_reserve::LazyReserve::decode(&account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != *market.address().as_array() || state.bump != bump {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

pub(super) fn checked_token_amount(account: &AccountView) -> Result<u64, ProgramError> {
    token_account_fields(account)?;
    let data = account.try_borrow()?;
    Ok(u64::from_le_bytes(
        data[64..72]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
    ))
}

fn parse_asset_amount(data: &[u8], opcode: u8) -> Result<(u8, u64), ProgramError> {
    if data.len() != 10 || data[0] != opcode || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let amount = u64::from_le_bytes(
        data[2..10]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if amount == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    Ok((data[1], amount))
}

pub(super) fn collateral(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    let market = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if !market.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let dispatch = |inner: &[AccountView]| match data.first() {
        Some(13) => process_deposit(program_id, inner, data),
        Some(14) => process_withdraw(program_id, inner, data),
        _ => Err(ProgramError::InvalidInstructionData),
    };
    if header.flags & super::MARKET_FLAG_AGGREGATE_GUARD == 0 {
        return dispatch(accounts);
    }
    let split = accounts
        .len()
        .checked_sub(4)
        .ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (inner, tail) = accounts.split_at(split);
    let custody = inner.get(1).ok_or(ProgramError::NotEnoughAccountKeys)?;
    let guard = [&tail[0], &tail[1], &tail[2], &tail[3]];
    verify_aggregate_coverage(program_id, market, custody, guard)?;
    dispatch(inner)?;
    verify_aggregate_coverage(program_id, market, custody, guard)
}

pub(super) fn transfer_checked(
    source: &AccountView,
    mint: &AccountView,
    destination: &AccountView,
    authority: &AccountView,
    token_program: &AccountView,
    amount_and_decimals: (u64, u8),
    signer_seeds: Option<&[&[u8]]>,
) -> ProgramResult {
    if token_program.address() != &pinocchio_token::ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let transfer = pinocchio_token::instructions::TransferChecked {
        from: source,
        mint,
        to: destination,
        authority,
        amount: amount_and_decimals.0,
        decimals: amount_and_decimals.1,
    };
    if let Some(seeds) = signer_seeds {
        let seeds: Vec<Seed> = seeds.iter().map(|seed| Seed::from(*seed)).collect();
        transfer.invoke_signed(&[Signer::from(seeds.as_slice())])
    } else {
        transfer.invoke()
    }
}

pub(super) fn initialize_pool(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data != [19] || accounts.len() != 5 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let custody = &accounts[1];
    let pool_account = &accounts[2];
    let payer = &accounts[3];
    let system_program = &accounts[4];
    if !market.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    load_custody(program_id, market, custody)?;
    let mut market_state = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.is_writable() || !market_state.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let (expected, bump) = Pubkey::find_program_address(
        &[b"passive-pool", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if pool_account.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    create_pda(
        program_id,
        payer,
        pool_account,
        system_program,
        &[b"passive-pool", market.address().as_array()],
        bump,
        hybrid_state::passive::PASSIVE_POOL_BYTES,
    )?;
    let state = hybrid_state::passive::PoolAccount {
        bump,
        market: *market.address().as_array(),
        pool: hybrid_state::passive::PassivePool::default(),
    };
    state
        .encode_into(&mut pool_account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    market_state.flags |= super::MARKET_FLAG_AGGREGATE_GUARD;
    market_state
        .encode_into(&mut market.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

pub(super) fn check_passive_vault_coverage(
    custody: &hybrid_state::CustodyState,
    pool: &hybrid_state::passive::PassivePool,
    base_vault: &AccountView,
    quote_vault: &AccountView,
) -> ProgramResult {
    pool.verify_vault_coverage(
        custody.total_base,
        custody.total_quote,
        checked_token_amount(base_vault)?,
        checked_token_amount(quote_vault)?,
    )
    .map_err(|_| ProgramError::InsufficientFunds)
}

#[inline(never)]
fn process_open_passive_position(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 73 || data[0] != 20 || accounts.len() != 13 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let custody_account = &accounts[1];
    let pool_account = &accounts[2];
    let position_account = &accounts[3];
    let lp = &accounts[4];
    let source_base = &accounts[5];
    let source_quote = &accounts[6];
    let base_vault = &accounts[7];
    let quote_vault = &accounts[8];
    let base_mint = &accounts[9];
    let quote_mint = &accounts[10];
    let token_program = &accounts[11];
    let system_program = &accounts[12];
    if !lp.is_signer() || !lp.is_writable() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !pool_account.owned_by(program_id) || !pool_account.is_writable() {
        return Err(ProgramError::IncorrectProgramId);
    }
    let custody = load_custody(program_id, market, custody_account)?;
    let mut pool = hybrid_state::passive::PoolAccount::decode_from(&pool_account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let (expected_pool, pool_bump) = Pubkey::find_program_address(
        &[b"passive-pool", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if pool_account.address().as_array() != &expected_pool.to_bytes()
        || pool.market != *market.address().as_array()
        || pool.bump != pool_bump
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let nonce_bytes: [u8; 8] = data[1..9]
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let nonce = u64::from_le_bytes(nonce_bytes);
    let u128_field = |start: usize| -> Result<u128, ProgramError> {
        Ok(u128::from_le_bytes(
            data[start..start + 16]
                .try_into()
                .map_err(|_| ProgramError::InvalidInstructionData)?,
        ))
    };
    let u64_field = |start: usize| -> Result<u64, ProgramError> {
        Ok(u64::from_le_bytes(
            data[start..start + 8]
                .try_into()
                .map_err(|_| ProgramError::InvalidInstructionData)?,
        ))
    };
    let position = hybrid_state::passive::PassivePosition {
        owner: *lp.address().as_array(),
        lower_sqrt_price_x64: u128_field(9)?,
        upper_sqrt_price_x64: u128_field(25)?,
        liquidity: u128_field(41)?,
        base_principal: u64_field(57)?,
        quote_principal: u64_field(65)?,
    };
    position
        .validate()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let market_state = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market_state.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    hybrid_engine::validate_range_collateral(
        hybrid_engine::PassiveState {
            sqrt_price_x64: market_state.sqrt_price_x64,
            liquidity: position.liquidity,
        },
        position.lower_sqrt_price_x64,
        position.upper_sqrt_price_x64,
        position.base_principal,
        position.quote_principal,
    )
    .map_err(|_| ProgramError::InsufficientFunds)?;
    let (expected_position, bump) = Pubkey::find_program_address(
        &[
            b"passive-position",
            market.address().as_array(),
            lp.address().as_array(),
            &nonce_bytes,
        ],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if position_account.address().as_array() != &expected_position.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let (expected_authority, _) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if base_vault.address().as_array() != &custody.base_vault
        || quote_vault.address().as_array() != &custody.quote_vault
        || base_mint.address().as_array() != &custody.base_mint
        || quote_mint.address().as_array() != &custody.quote_mint
        || token_program.address() != &pinocchio_token::ID
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // Reject account aliasing before token CPIs. A source cannot also be
    // a reserve vault or the other source.
    if source_base.address() == source_quote.address()
        || source_base.address() == base_vault.address()
        || source_base.address() == quote_vault.address()
        || source_quote.address() == base_vault.address()
        || source_quote.address() == quote_vault.address()
        || base_vault.address() == quote_vault.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let (source_base_mint, source_base_owner) = token_account_fields(source_base)?;
    let (source_quote_mint, source_quote_owner) = token_account_fields(source_quote)?;
    let (vault_base_mint, vault_base_owner) = token_account_fields(base_vault)?;
    let (vault_quote_mint, vault_quote_owner) = token_account_fields(quote_vault)?;
    if source_base_owner != *lp.address().as_array()
        || source_quote_owner != *lp.address().as_array()
        || source_base_mint != custody.base_mint
        || source_quote_mint != custody.quote_mint
        || vault_base_mint != custody.base_mint
        || vault_quote_mint != custody.quote_mint
        || vault_base_owner != expected_authority.to_bytes()
        || vault_quote_owner != expected_authority.to_bytes()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // Until per-position fee-growth accounting is on-chain, adding a new
    // claimant after trading would let it capture another LP's earned fees.
    // Do not accept more LP claims when pre-existing custody is insolvent.
    // The deposits in this instruction are checked again after the CPIs.
    check_passive_vault_coverage(&custody, &pool.pool, base_vault, quote_vault)?;
    pool.pool
        .deposit(&position)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    create_pda(
        program_id,
        lp,
        position_account,
        system_program,
        &[
            b"passive-position",
            market.address().as_array(),
            lp.address().as_array(),
            &nonce_bytes,
        ],
        bump,
        hybrid_state::passive::PASSIVE_POSITION_BYTES,
    )?;
    if position.base_principal > 0 {
        transfer_checked(
            source_base,
            base_mint,
            base_vault,
            lp,
            token_program,
            (position.base_principal, custody.base_decimals),
            None,
        )?;
    }
    if position.quote_principal > 0 {
        transfer_checked(
            source_quote,
            quote_mint,
            quote_vault,
            lp,
            token_program,
            (position.quote_principal, custody.quote_decimals),
            None,
        )?;
    }
    check_passive_vault_coverage(&custody, &pool.pool, base_vault, quote_vault)?;
    let state = hybrid_state::passive::PositionAccount {
        base_fees: 0,
        quote_fees: 0,
        revision: 1,
        bump,
        market: *market.address().as_array(),
        nonce,
        position,
    };
    state
        .encode_into(&mut position_account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    pool.encode_into(&mut pool_account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

#[inline(never)]
fn process_close_passive_position(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if !matches!(data.len(), 9 | 33) || data[0] != 21 || accounts.len() != 13 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let custody_account = &accounts[1];
    let pool_account = &accounts[2];
    let position_account = &accounts[3];
    let lp = &accounts[4];
    let base_vault = &accounts[5];
    let quote_vault = &accounts[6];
    let dest_base = &accounts[7];
    let dest_quote = &accounts[8];
    let base_mint = &accounts[9];
    let quote_mint = &accounts[10];
    let vault_authority = &accounts[11];
    let token_program = &accounts[12];

    if !lp.is_signer() || !lp.is_writable() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !pool_account.owned_by(program_id)
        || !position_account.owned_by(program_id)
        || !pool_account.is_writable()
        || !position_account.is_writable()
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    let custody = load_custody(program_id, market, custody_account)?;
    let mut pool = hybrid_state::passive::PoolAccount::decode_from(&pool_account.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let mut state =
        hybrid_state::passive::PositionAccount::decode_from(&position_account.try_borrow()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;

    let (expected_pool, pool_bump) = Pubkey::find_program_address(
        &[b"passive-pool", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    let nonce_bytes: [u8; 8] = data[1..9]
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let (expected_position, position_bump) = Pubkey::find_program_address(
        &[
            b"passive-position",
            market.address().as_array(),
            lp.address().as_array(),
            &nonce_bytes,
        ],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if pool_account.address().as_array() != &expected_pool.to_bytes()
        || position_account.address().as_array() != &expected_position.to_bytes()
        || pool.bump != pool_bump
        || state.bump != position_bump
        || state.nonce != u64::from_le_bytes(nonce_bytes)
        || pool.market != *market.address().as_array()
        || state.market != *market.address().as_array()
        || state.position.owner != *lp.address().as_array()
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let (expected_authority, authority_bump) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if vault_authority.address().as_array() != &expected_authority.to_bytes()
        || base_vault.address().as_array() != &custody.base_vault
        || quote_vault.address().as_array() != &custody.quote_vault
        || base_mint.address().as_array() != &custody.base_mint
        || quote_mint.address().as_array() != &custody.quote_mint
        || token_program.address() != &pinocchio_token::ID
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // A withdrawal destination cannot be a reserve vault. Token-account
    // aliases must never be used to satisfy two different claims.
    if dest_base.address() == dest_quote.address()
        || dest_base.address() == base_vault.address()
        || dest_base.address() == quote_vault.address()
        || dest_quote.address() == base_vault.address()
        || dest_quote.address() == quote_vault.address()
        || base_vault.address() == quote_vault.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let (base_mint_id, base_owner) = token_account_fields(base_vault)?;
    let (quote_mint_id, quote_owner) = token_account_fields(quote_vault)?;
    let (dest_base_mint, dest_base_owner) = token_account_fields(dest_base)?;
    let (dest_quote_mint, dest_quote_owner) = token_account_fields(dest_quote)?;
    if base_mint_id != custody.base_mint
        || quote_mint_id != custody.quote_mint
        || base_owner != expected_authority.to_bytes()
        || quote_owner != expected_authority.to_bytes()
        || dest_base_mint != custody.base_mint
        || dest_quote_mint != custody.quote_mint
        || dest_base_owner != *lp.address().as_array()
        || dest_quote_owner != *lp.address().as_array()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    // Both active maker claims and passive LP claims must remain funded.
    check_passive_vault_coverage(&custody, &pool.pool, base_vault, quote_vault)?;
    let (revision, burn) = if data.len() == 33 {
        (
            u64::from_le_bytes(data[9..17].try_into().unwrap()),
            u128::from_le_bytes(data[17..33].try_into().unwrap()),
        )
    } else {
        (state.revision, state.position.liquidity)
    };
    let (payout_base, payout_quote) = state
        .redeem(&mut pool.pool, revision, burn)
        .map_err(|_| ProgramError::InvalidInstructionData)?;

    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[b"vault-authority", market.address().as_array(), &bump];
    if payout_base > 0 {
        transfer_checked(
            base_vault,
            base_mint,
            dest_base,
            vault_authority,
            token_program,
            (payout_base, custody.base_decimals),
            Some(seeds),
        )?;
    }
    if payout_quote > 0 {
        transfer_checked(
            quote_vault,
            quote_mint,
            dest_quote,
            vault_authority,
            token_program,
            (payout_quote, custody.quote_decimals),
            Some(seeds),
        )?;
    }

    check_passive_vault_coverage(&custody, &pool.pool, base_vault, quote_vault)?;
    pool.encode_into(&mut pool_account.try_borrow_mut()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.position.liquidity != 0 {
        return state
            .encode_into(&mut position_account.try_borrow_mut()?)
            .map_err(|_| ProgramError::InvalidAccountData);
    }
    // Retain the rent-exempt, program-owned PDA as a permanent tombstone.
    // The zeroed data cannot decode and create_program_pda cannot recreate
    // an existing program-owned account, even with the same owner and nonce.
    position_account.try_borrow_mut()?.fill(0);
    Ok(())
}

pub(super) fn passive_position(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    let market = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if !market.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let dispatch = |inner: &[AccountView]| match data.first() {
        Some(20) => process_open_passive_position(program_id, inner, data),
        Some(21) => process_close_passive_position(program_id, inner, data),
        _ => Err(ProgramError::InvalidInstructionData),
    };
    if header.flags & super::MARKET_FLAG_AGGREGATE_GUARD == 0 {
        return dispatch(accounts);
    }
    let split = accounts
        .len()
        .checked_sub(4)
        .ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (inner, tail) = accounts.split_at(split);
    let custody = inner.get(1).ok_or(ProgramError::NotEnoughAccountKeys)?;
    let guard = [&tail[0], &tail[1], &tail[2], &tail[3]];
    verify_aggregate_coverage(program_id, market, custody, guard)?;
    dispatch(inner)?;
    verify_aggregate_coverage(program_id, market, custody, guard)
}
