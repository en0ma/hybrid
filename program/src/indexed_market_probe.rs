//! Isolated layout-7 runtime candidate. Never part of the default ELF.
//! Authenticated initialization, maker transitions and active settlement.
//! No arbitrary state replacement or live migration.
use super::{transfer_checked, TOKEN_PROGRAM_ID};
use hybrid_state::{
    hot_market_probe::indexed_storage::{
        self as indexed, CollateralChange, OrderRequest, RentObservation, SeatIdentity,
        INDEXED_HEADER_BYTES, MAX_INDEXED_BYTES,
    },
    hot_market_probe::HotBatchClaim,
    StateError,
};
use solana_program::{
    account_info::AccountInfo,
    entrypoint::ProgramResult,
    instruction::{AccountMeta, Instruction},
    program::invoke,
    program_error::ProgramError,
    pubkey::Pubkey,
    rent::Rent,
    sysvar::Sysvar,
};

fn state_error(error: StateError) -> ProgramError {
    match error {
        StateError::InvalidOwner => ProgramError::InvalidSeeds,
        StateError::Unauthorized => ProgramError::InsufficientFunds,
        _ => ProgramError::InvalidAccountData,
    }
}

fn distinct(accounts: &[AccountInfo]) -> bool {
    accounts
        .iter()
        .enumerate()
        .all(|(i, a)| accounts[i + 1..].iter().all(|b| a.key != b.key))
}

fn market_account(program_id: &Pubkey, market: &AccountInfo) -> ProgramResult {
    if market.owner != program_id || !market.is_writable {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn sponsor_account(sponsor: &AccountInfo) -> ProgramResult {
    if !sponsor.is_writable || sponsor.owner != &Pubkey::default() || !sponsor.data_is_empty() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn mint_decimals(mint: &AccountInfo) -> Result<u8, ProgramError> {
    if mint.owner != &TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let bytes = mint.try_borrow_data()?;
    if bytes.len() != 82
        || bytes[45] != 1
        || !matches!(&bytes[..4], [0, 0, 0, 0] | [1, 0, 0, 0])
        || !matches!(&bytes[46..50], [0, 0, 0, 0] | [1, 0, 0, 0])
    {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(bytes[44])
}

fn token_amount(
    account: &AccountInfo,
    mint: &[u8],
    owner: &[u8],
    vault: bool,
) -> Result<u64, ProgramError> {
    if account.owner != &TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let bytes = account.try_borrow_data()?;
    if bytes.len() != 165
        || bytes[..32] != *mint
        || bytes[32..64] != *owner
        || bytes[108] != 1
        || (vault
            && (bytes[72..76] != [0; 4]
                || bytes[109..113] != [0; 4]
                || bytes[121..129] != [0; 8]
                || bytes[129..133] != [0; 4]))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(u64::from_le_bytes(bytes[64..72].try_into().unwrap()))
}

fn initialize(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let [market, bm, qm, base, quote, authority, token, sponsor] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data.len() != 19 || data[..2] != [47, 7] {
        return Err(ProgramError::InvalidInstructionData);
    }
    market_account(program_id, market)?;
    sponsor_account(sponsor)?;
    if !market.is_signer || !sponsor.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !distinct(accounts) || token.key != &TOKEN_PROGRAM_ID || !token.executable {
        return Err(ProgramError::InvalidAccountData);
    }
    let (expected, bump) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
    if authority.key != &expected {
        return Err(ProgramError::InvalidSeeds);
    }
    let decimals = [mint_decimals(bm)?, mint_decimals(qm)?];
    if token_amount(base, bm.key.as_ref(), authority.key.as_ref(), true)? != 0
        || token_amount(quote, qm.key.as_ref(), authority.key.as_ref(), true)? != 0
        || !Rent::get()?.is_exempt(market.lamports(), market.data_len())
        || market.data_len() != INDEXED_HEADER_BYTES
    {
        return Err(ProgramError::InvalidAccountData);
    }
    indexed::initialize_indexed(
        &mut market.try_borrow_mut_data()?,
        usize::from(data[2]),
        [
            market.key.to_bytes(),
            bm.key.to_bytes(),
            qm.key.to_bytes(),
            base.key.to_bytes(),
            quote.key.to_bytes(),
            authority.key.to_bytes(),
        ],
        &sponsor.key.to_bytes(),
        bump,
        decimals,
        u128::from_le_bytes(data[3..19].try_into().unwrap()),
    )
    .map_err(state_error)
}

// No external instruction can supply next bytes. Every caller creates
// them with a checked indexed transition from the actual owned market.
fn commit_resize<'a>(
    market: &AccountInfo<'a>,
    sponsor: &AccountInfo<'a>,
    system: &AccountInfo<'a>,
    next: &[u8],
    cap: u64,
) -> ProgramResult {
    sponsor_account(sponsor)?;
    if market.key == sponsor.key || system.key != &Pubkey::default() || !system.executable {
        return Err(ProgramError::InvalidAccountData);
    }
    let rent = Rent::get()?;
    let plan = indexed::plan_rent(
        &market.try_borrow_data()?,
        next,
        &market.key.to_bytes(),
        &sponsor.key.to_bytes(),
        RentObservation {
            market_lamports: market.lamports(),
            sponsor_lamports: sponsor.lamports(),
            old_minimum: rent.minimum_balance(market.data_len()),
            new_minimum: rent.minimum_balance(next.len()),
            growth_cap: cap,
            sponsor_signed: sponsor.is_signer,
        },
    )
    .map_err(state_error)?;
    if plan.top_up != 0 {
        let mut data = Vec::with_capacity(12);
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&plan.top_up.to_le_bytes());
        invoke(
            &Instruction {
                program_id: *system.key,
                accounts: vec![
                    AccountMeta::new(*sponsor.key, true),
                    AccountMeta::new(*market.key, false),
                ],
                data,
            },
            &[sponsor.clone(), market.clone(), system.clone()],
        )?;
    }
    if market.data_len() != next.len() {
        market.resize(next.len())?;
    }
    market.try_borrow_mut_data()?.copy_from_slice(next);
    if market.lamports().checked_sub(plan.refund) != Some(plan.market_after)
        || sponsor.lamports().checked_add(plan.refund) != Some(plan.sponsor_after)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if plan.refund != 0 {
        **market.try_borrow_mut_lamports()? = plan.market_after;
        **sponsor.try_borrow_mut_lamports()? = plan.sponsor_after;
    }
    if !rent.is_exempt(market.lamports(), market.data_len()) {
        return Err(ProgramError::AccountNotRentExempt);
    }
    Ok(())
}

fn ordinary(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let [market, maker, sponsor, system] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    market_account(program_id, market)?;
    // Maker may also be the bound sponsor; only that intentional alias
    // is allowed. No alias with market or executable System program.
    if !maker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if maker.key == market.key
        || maker.key == system.key
        || sponsor.key == system.key
        || market.key == system.key
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let len = match data.first() {
        Some(12) => 11,
        Some(6 | 8) => 59,
        Some(7 | 9) => 27,
        _ => return Err(ProgramError::InvalidInstructionData),
    };
    if data.len() != len {
        return Err(ProgramError::InvalidInstructionData);
    }
    let used = market.data_len();
    if used > MAX_INDEXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut next = vec![0; MAX_INDEXED_BYTES];
    next[..used].copy_from_slice(&market.try_borrow_data()?);
    let key = market.key.to_bytes();
    let index = u16::from_le_bytes(data[1..3].try_into().unwrap());
    let cap = u64::from_le_bytes(data[len - 8..].try_into().unwrap());
    let new_len = if data[0] == 12 {
        indexed::register_seat(&mut next, used, &key, index, &maker.key.to_bytes())
    } else {
        let seat = SeatIdentity {
            index,
            generation: u64::from_le_bytes(data[3..11].try_into().unwrap()),
            owner: maker.key.to_bytes(),
        };
        let n = u64::from_le_bytes(data[11..19].try_into().unwrap());
        if matches!(data[0], 6 | 8) {
            indexed::place_order(
                &mut next,
                used,
                &key,
                OrderRequest {
                    seat,
                    bid: data[0] == 8,
                    qty: n,
                    price: u128::from_le_bytes(data[19..35].try_into().unwrap()),
                    sqrt: u128::from_le_bytes(data[35..51].try_into().unwrap()),
                },
            )
        } else {
            indexed::cancel_order(&mut next, used, &key, seat, data[0] == 9, n)
        }
    }
    .map_err(state_error)?;
    commit_resize(market, sponsor, system, &next[..new_len], cap)
}

fn collateral(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let [market, maker, bm, qm, base, quote, external, authority, token] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data.len() != 20 || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    market_account(program_id, market)?;
    if !maker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !distinct(accounts)
        || token.key != &TOKEN_PROGRAM_ID
        || !token.executable
        || !base.is_writable
        || !quote.is_writable
        || !external.is_writable
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let asset = usize::from(data[1]);
    let key = market.key.to_bytes();
    let used = market.data_len();
    if used > MAX_INDEXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut next = market.try_borrow_data()?.to_vec();
    indexed::IndexedMarket::load(&next, &key).map_err(state_error)?;
    let (expected, bump) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
    if authority.key != &expected
        || next[9] != bump
        || next[48..80] != bm.key.to_bytes()
        || next[80..112] != qm.key.to_bytes()
        || next[112..144] != base.key.to_bytes()
        || next[144..176] != quote.key.to_bytes()
        || next[224..256] != authority.key.to_bytes()
        || next[10] != mint_decimals(bm)?
        || next[11] != mint_decimals(qm)?
        || !Rent::get()?.is_exempt(market.lamports(), used)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let mint = [bm, qm][asset];
    let vault = [base, quote][asset];
    let balances = [
        token_amount(base, bm.key.as_ref(), authority.key.as_ref(), true)?,
        token_amount(quote, qm.key.as_ref(), authority.key.as_ref(), true)?,
    ];
    let external_before = token_amount(external, mint.key.as_ref(), maker.key.as_ref(), false)?;
    let deposit = data[0] == 13;
    let amount = u64::from_le_bytes(data[12..20].try_into().unwrap());
    let floors = indexed::transfer_collateral(
        &mut next,
        used,
        &key,
        CollateralChange {
            seat: SeatIdentity {
                index: u16::from_le_bytes(data[2..4].try_into().unwrap()),
                generation: u64::from_le_bytes(data[4..12].try_into().unwrap()),
                owner: maker.key.to_bytes(),
            },
            asset: data[1],
            amount,
            deposit,
        },
        balances,
    )
    .map_err(state_error)?;
    let decimals = next[10 + asset];
    let bump_seed = [bump];
    let seeds = [
        b"vault-authority".as_slice(),
        market.key.as_ref(),
        bump_seed.as_slice(),
    ];
    if deposit {
        transfer_checked(
            external,
            mint,
            vault,
            maker,
            token,
            (amount, decimals),
            None,
        )?;
    } else {
        transfer_checked(
            vault,
            mint,
            external,
            authority,
            token,
            (amount, decimals),
            Some(&seeds),
        )?;
    }
    let after = [
        token_amount(base, bm.key.as_ref(), authority.key.as_ref(), true)?,
        token_amount(quote, qm.key.as_ref(), authority.key.as_ref(), true)?,
    ];
    let external_after = token_amount(external, mint.key.as_ref(), maker.key.as_ref(), false)?;
    let expected_vault = if deposit {
        balances[asset].checked_add(amount)
    } else {
        balances[asset].checked_sub(amount)
    };
    let expected_external = if deposit {
        external_before.checked_sub(amount)
    } else {
        external_before.checked_add(amount)
    };
    if Some(after[asset]) != expected_vault
        || Some(external_after) != expected_external
        || after[1 - asset] != balances[1 - asset]
        || after[0] < floors[0]
        || after[1] < floors[1]
    {
        return Err(ProgramError::InvalidAccountData);
    }
    market.try_borrow_mut_data()?.copy_from_slice(&next);
    Ok(())
}

// Isolated signed settlement ABI: market, actor, both mints, both
// vaults, actor's base/quote token accounts, vault PDA, Token program,
// bound sponsor and System program. All twelve keys must be distinct.
// 50/51: fill, limit, growth cap (u64 each).
// 52: seat index (u16), generation and epoch (u64 each).
fn settle(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let [market, actor, bm, qm, base, quote, eb, eq, authority, token, sponsor, system] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let claim = data.first() == Some(&52);
    if (claim && data.len() != 19) || (!claim && data.len() != 25) {
        return Err(ProgramError::InvalidInstructionData);
    }
    market_account(program_id, market)?;
    if !actor.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    sponsor_account(sponsor)?;
    if !distinct(accounts)
        || token.key != &TOKEN_PROGRAM_ID
        || !token.executable
        || system.key != &Pubkey::default()
        || !system.executable
        || [base, quote, eb, eq].iter().any(|a| !a.is_writable)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let key = market.key.to_bytes();
    let used = market.data_len();
    if used > MAX_INDEXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut next = vec![0; MAX_INDEXED_BYTES];
    next[..used].copy_from_slice(&market.try_borrow_data()?);
    let view = indexed::IndexedMarket::load(&next[..used], &key).map_err(state_error)?;
    if view.sponsor() != sponsor.key.as_ref() {
        return Err(ProgramError::InvalidSeeds);
    }
    let (expected, bump) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
    let decimals = [mint_decimals(bm)?, mint_decimals(qm)?];
    if authority.key != &expected
        || next[9] != bump
        || next[10..12] != decimals
        || next[48..80] != bm.key.to_bytes()
        || next[80..112] != qm.key.to_bytes()
        || next[112..144] != base.key.to_bytes()
        || next[144..176] != quote.key.to_bytes()
        || next[224..256] != authority.key.to_bytes()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let mints = [bm, qm];
    let vaults = [base, quote];
    let external = [eb, eq];
    let before = [
        token_amount(base, bm.key.as_ref(), authority.key.as_ref(), true)?,
        token_amount(quote, qm.key.as_ref(), authority.key.as_ref(), true)?,
    ];
    let external_before = [
        token_amount(eb, bm.key.as_ref(), actor.key.as_ref(), false)?,
        token_amount(eq, qm.key.as_ref(), actor.key.as_ref(), false)?,
    ];
    let (new_len, floors, cap, input, output, incoming, outgoing) = if claim {
        let (len, payout) = indexed::claim(
            &mut next,
            used,
            &key,
            HotBatchClaim {
                index: u16::from_le_bytes(data[1..3].try_into().unwrap()),
                generation: u64::from_le_bytes(data[3..11].try_into().unwrap()),
                epoch: u64::from_le_bytes(data[11..19].try_into().unwrap()),
                owner: actor.key.to_bytes(),
            },
            before,
        )
        .map_err(state_error)?;
        let out = usize::from(payout.asset);
        (len, payout.floors, 0, 1 - out, out, 0, payout.amount)
    } else {
        let bid = data[0] == 51;
        let fill = u64::from_le_bytes(data[1..9].try_into().unwrap());
        let limit = u64::from_le_bytes(data[9..17].try_into().unwrap());
        let cap = u64::from_le_bytes(data[17..25].try_into().unwrap());
        let mut scratch = vec![0; MAX_INDEXED_BYTES];
        let result = indexed::execute_active(
            &mut next,
            used,
            &key,
            indexed::ActiveRequest {
                bid,
                fill,
                limit,
                vaults: before,
            },
            &mut scratch,
        )
        .map_err(state_error)?;
        let out = usize::from(bid);
        let (incoming, outgoing) = if bid {
            (fill, result.quote)
        } else {
            (result.quote, fill)
        };
        (
            result.used,
            result.floors,
            cap,
            1 - out,
            out,
            incoming,
            outgoing,
        )
    };
    let mut expected_vault = before;
    let mut expected_external = external_before;
    expected_vault[input] = before[input]
        .checked_add(incoming)
        .ok_or(ProgramError::InvalidAccountData)?;
    expected_external[input] = external_before[input]
        .checked_sub(incoming)
        .ok_or(ProgramError::InsufficientFunds)?;
    expected_vault[output] = before[output]
        .checked_sub(outgoing)
        .ok_or(ProgramError::InsufficientFunds)?;
    expected_external[output] = external_before[output]
        .checked_add(outgoing)
        .ok_or(ProgramError::InvalidAccountData)?;
    if expected_vault[0] < floors[0] || expected_vault[1] < floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }

    // Authenticate and apply the rent plan before token movement. Any
    // later CPI or balance check failure rolls the whole instruction back.
    commit_resize(market, sponsor, system, &next[..new_len], cap)?;
    let bump_seed = [bump];
    let seeds = [
        b"vault-authority".as_slice(),
        market.key.as_ref(),
        bump_seed.as_slice(),
    ];
    if incoming != 0 {
        transfer_checked(
            external[input],
            mints[input],
            vaults[input],
            actor,
            token,
            (incoming, decimals[input]),
            None,
        )?;
    }
    transfer_checked(
        vaults[output],
        mints[output],
        external[output],
        authority,
        token,
        (outgoing, decimals[output]),
        Some(&seeds),
    )?;
    for asset in 0..2 {
        if token_amount(
            vaults[asset],
            mints[asset].key.as_ref(),
            authority.key.as_ref(),
            true,
        )? != expected_vault[asset]
            || token_amount(
                external[asset],
                mints[asset].key.as_ref(),
                actor.key.as_ref(),
                false,
            )? != expected_external[asset]
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    Ok(())
}

pub(super) fn process(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    match data.first() {
        Some(47) => initialize(program_id, accounts, data),
        Some(6..=9 | 12) => ordinary(program_id, accounts, data),
        Some(13 | 14) => collateral(program_id, accounts, data),
        Some(50..=52) => settle(program_id, accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
