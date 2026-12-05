//! Native legacy maker balance initialization and checked system CPI.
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

fn load_custody(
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

fn create_pda(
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
    if base_decimals != data[1] || quote_decimals != data[2] || base_mint.address() == quote_mint.address() {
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

fn mint_decimals(account: &AccountView) -> Result<u8, ProgramError> {
    if !account.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = account.try_borrow()?;
    if data.len() < 82 || data[45] == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(data[44])
}

fn token_account_fields(account: &AccountView) -> Result<([u8; 32], [u8; 32]), ProgramError> {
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

fn store_custody(account: &AccountView, custody: &hybrid_state::CustodyState) -> ProgramResult {
    let mut data = account.try_borrow_mut()?;
    custody
        .encode_into(&mut data)
        .map_err(|_| ProgramError::InvalidAccountData)
}
