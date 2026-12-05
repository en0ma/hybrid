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
