//! Isolated native layout-7 runtime candidate, using checked AccountView
//! borrows, resize and CPI. Never part of the default ELF.
//! Keep the AccountInfo probe as a matched control. The shared indexed
//! state machine and instruction ABI are identical in both backends.
use hybrid_state::{
    hot_market_probe::indexed_storage::{
        self as indexed, CollateralChange, OrderRequest, RentObservation, SeatIdentity,
        INDEXED_HEADER_BYTES, MAX_INDEXED_BYTES,
    },
    hot_market_probe::{HotBatchClaim, HotBatchPayout, HotMixedLeg},
    StateError,
};
use pinocchio::{
    account::AccountView,
    address::Address,
    cpi::{invoke_signed, Seed, Signer},
    error::ProgramError,
    instruction::{InstructionAccount, InstructionView},
    ProgramResult,
};
use solana_program::{pubkey::Pubkey, rent::Rent, sysvar::Sysvar};

const SYSTEM_ID: Address = Address::new_from_array([0; 32]);

fn runtime_rent() -> Result<Rent, ProgramError> {
    Rent::get().map_err(|error| ProgramError::from(u64::from(error)))
}

fn transfer_checked(
    source: &AccountView,
    mint: &AccountView,
    destination: &AccountView,
    authority: &AccountView,
    token: &AccountView,
    amount_and_decimals: (u64, u8),
    signer_seeds: Option<&[&[u8]]>,
) -> ProgramResult {
    if token.address() != &pinocchio_token::ID || !token.executable() {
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
    if let Some([domain, market, bump]) = signer_seeds {
        let seeds = [Seed::from(*domain), Seed::from(*market), Seed::from(*bump)];
        transfer.invoke_signed(&[Signer::from(seeds.as_slice())])
    } else if signer_seeds.is_none() {
        transfer.invoke()
    } else {
        Err(ProgramError::InvalidSeeds)
    }
}

fn state_error(error: StateError) -> ProgramError {
    match error {
        StateError::InvalidOwner => ProgramError::InvalidSeeds,
        StateError::Unauthorized => ProgramError::InsufficientFunds,
        _ => ProgramError::InvalidAccountData,
    }
}

fn distinct(accounts: &[AccountView]) -> bool {
    accounts
        .iter()
        .enumerate()
        .all(|(i, a)| accounts[i + 1..].iter().all(|b| a.address() != b.address()))
}

fn market_account(program_id: &Address, market: &AccountView) -> ProgramResult {
    if !market.owned_by(program_id) || !market.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn sponsor_account(sponsor: &AccountView) -> ProgramResult {
    if !sponsor.is_writable() || !sponsor.owned_by(&SYSTEM_ID) || !sponsor.is_data_empty() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn mint_decimals(mint: &AccountView) -> Result<u8, ProgramError> {
    if !mint.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let bytes = mint.try_borrow()?;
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
    account: &AccountView,
    mint: &[u8],
    owner: &[u8],
    vault: bool,
) -> Result<u64, ProgramError> {
    if !account.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let bytes = account.try_borrow()?;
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

fn initialize(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, bm, qm, base, quote, authority, token, sponsor] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data.len() != 19 || data[0] != 47 || !matches!(data[1], 7 | 8) {
        return Err(ProgramError::InvalidInstructionData);
    }
    market_account(program_id, market)?;
    sponsor_account(sponsor)?;
    if !market.is_signer() || !sponsor.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !distinct(accounts) || token.address() != &pinocchio_token::ID || !token.executable() {
        return Err(ProgramError::InvalidAccountData);
    }
    let (expected, bump) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_ref()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if authority.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let decimals = [mint_decimals(bm)?, mint_decimals(qm)?];
    if token_amount(
        base,
        bm.address().as_ref(),
        authority.address().as_ref(),
        true,
    )? != 0
        || token_amount(
            quote,
            qm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )? != 0
        || !runtime_rent()?.is_exempt(market.lamports(), market.data_len())
        || market.data_len() != INDEXED_HEADER_BYTES
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut bytes = market.try_borrow_mut()?;
    indexed::initialize_indexed(
        &mut bytes,
        usize::from(data[2]),
        [
            *market.address().as_array(),
            *bm.address().as_array(),
            *qm.address().as_array(),
            *base.address().as_array(),
            *quote.address().as_array(),
            *authority.address().as_array(),
        ],
        &*sponsor.address().as_array(),
        bump,
        decimals,
        u128::from_le_bytes(data[3..19].try_into().unwrap()),
    )
    .map_err(state_error)?;
    // A signed, zero-only initializer may explicitly select layout 8.
    // No instruction changes the representation of an existing market.
    if data[1] == indexed::DERIVED_PENDING_LAYOUT {
        bytes[296] = indexed::DERIVED_PENDING_LAYOUT;
    }
    Ok(())
}

// Canonical initialization is the only writer of the bump. Every route
// first authenticates program ownership and the layout-7 market binding;
// no migration, arbitrary replacement or reinitialization is supported.
// Re-derive the PDA with that immutable bump instead of repeating the
// canonical search. The caller still checks the persisted authority,
// supplied authority, vault owners, mints and exact token balances.
fn stored_vault_authority(
    program_id: &Address,
    market: &AccountView,
    bump: u8,
) -> Result<Pubkey, ProgramError> {
    Pubkey::create_program_address(
        &[b"vault-authority", market.address().as_ref(), &[bump]],
        &Pubkey::new_from_array(*program_id.as_array()),
    )
    .map_err(|_| ProgramError::InvalidAccountData)
}

// No external instruction can supply next bytes. Every caller creates
// them with a checked indexed transition from the actual owned market.
fn commit_resize(
    market: &AccountView,
    sponsor: &AccountView,
    system: &AccountView,
    next: &[u8],
    cap: u64,
) -> ProgramResult {
    sponsor_account(sponsor)?;
    if market.address() == sponsor.address()
        || system.address() != &SYSTEM_ID
        || !system.executable()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let rent = runtime_rent()?;
    let plan = indexed::plan_rent(
        &market.try_borrow()?,
        next,
        &*market.address().as_array(),
        &*sponsor.address().as_array(),
        RentObservation {
            market_lamports: market.lamports(),
            sponsor_lamports: sponsor.lamports(),
            old_minimum: rent.minimum_balance(market.data_len()),
            new_minimum: rent.minimum_balance(next.len()),
            growth_cap: cap,
            sponsor_signed: sponsor.is_signer(),
        },
    )
    .map_err(state_error)?;
    apply_resize_plan(market, sponsor, system, next, &rent, plan)
}

// Private consumer of a plan created from a checked transition and
// actual runtime balances. No instruction accepts a supplied plan.
fn apply_resize_plan(
    market: &AccountView,
    sponsor: &AccountView,
    system: &AccountView,
    next: &[u8],
    rent: &Rent,
    plan: indexed::RentPlan,
) -> ProgramResult {
    if plan.top_up != 0 {
        let mut data = [0u8; 12];
        data[..4].copy_from_slice(&2u32.to_le_bytes());
        data[4..].copy_from_slice(&plan.top_up.to_le_bytes());
        invoke_signed(
            &InstructionView {
                program_id: system.address(),
                accounts: &[
                    InstructionAccount::writable_signer(sponsor.address()),
                    InstructionAccount::writable(market.address()),
                ],
                data: &data,
            },
            &[sponsor, market],
            &[],
        )?;
    }
    if market.data_len() != next.len() {
        market.resize(next.len())?;
    }
    market.try_borrow_mut()?.copy_from_slice(next);
    if market.lamports().checked_sub(plan.refund) != Some(plan.market_after)
        || sponsor.lamports().checked_add(plan.refund) != Some(plan.sponsor_after)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if plan.refund != 0 {
        market.set_lamports(plan.market_after);
        sponsor.set_lamports(plan.sponsor_after);
    }
    if !rent.is_exempt(market.lamports(), market.data_len()) {
        return Err(ProgramError::AccountNotRentExempt);
    }
    Ok(())
}

fn ordinary(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, maker, sponsor, system] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    market_account(program_id, market)?;
    // Maker may also be the bound sponsor; only that intentional alias
    // is allowed. No alias with market or executable System program.
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if maker.address() == market.address()
        || maker.address() == system.address()
        || sponsor.address() == system.address()
        || market.address() == system.address()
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
    next[..used].copy_from_slice(&market.try_borrow()?);
    let key = *market.address().as_array();
    let index = u16::from_le_bytes(data[1..3].try_into().unwrap());
    let cap = u64::from_le_bytes(data[len - 8..].try_into().unwrap());
    let new_len = if data[0] == 12 {
        indexed::register_seat(&mut next, used, &key, index, &*maker.address().as_array())
    } else {
        let seat = SeatIdentity {
            index,
            generation: u64::from_le_bytes(data[3..11].try_into().unwrap()),
            owner: *maker.address().as_array(),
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

fn collateral(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, maker, bm, qm, base, quote, external, authority, token] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data.len() != 20 || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    market_account(program_id, market)?;
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !distinct(accounts)
        || token.address() != &pinocchio_token::ID
        || !token.executable()
        || !base.is_writable()
        || !quote.is_writable()
        || !external.is_writable()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let asset = usize::from(data[1]);
    let key = *market.address().as_array();
    let used = market.data_len();
    if used > MAX_INDEXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut next = market.try_borrow()?.to_vec();
    indexed::IndexedMarket::load(&next, &key).map_err(state_error)?;
    let bump = next[9];
    let expected = stored_vault_authority(program_id, market, bump)?;
    if authority.address().as_array() != &expected.to_bytes()
        || next[48..80] != *bm.address().as_array()
        || next[80..112] != *qm.address().as_array()
        || next[112..144] != *base.address().as_array()
        || next[144..176] != *quote.address().as_array()
        || next[224..256] != *authority.address().as_array()
        || next[10] != mint_decimals(bm)?
        || next[11] != mint_decimals(qm)?
        || !runtime_rent()?.is_exempt(market.lamports(), used)
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let mint = [bm, qm][asset];
    let vault = [base, quote][asset];
    let balances = [
        token_amount(
            base,
            bm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
        token_amount(
            quote,
            qm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
    ];
    let external_before = token_amount(
        external,
        mint.address().as_ref(),
        maker.address().as_ref(),
        false,
    )?;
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
                owner: *maker.address().as_array(),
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
        market.address().as_ref(),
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
        token_amount(
            base,
            bm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
        token_amount(
            quote,
            qm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
    ];
    let external_after = token_amount(
        external,
        mint.address().as_ref(),
        maker.address().as_ref(),
        false,
    )?;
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
    market.try_borrow_mut()?.copy_from_slice(&next);
    Ok(())
}

// Isolated signed settlement ABI: market, actor, both mints, both
// vaults, actor's base/quote token accounts, vault PDA, Token program,
// bound sponsor and System program. All twelve keys must be distinct.
// 50/51: fill, limit, growth cap (u64 each).
// 52: seat index (u16), generation and epoch (u64 each).
fn settle(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, actor, bm, qm, base, quote, eb, eq, authority, token, sponsor, system] = accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let opcode = *data.first().ok_or(ProgramError::InvalidInstructionData)?;
    let valid = match opcode {
        50 | 51 | 55 | 56 => data.len() == 25,
        52 => data.len() == 19,
        53 => data.len() == 67,
        54 => data.len() == 11,
        57 | 58 => data.get(1).is_some_and(|count| {
            (2..=4).contains(count) && data.len() == 26 + usize::from(*count) * 9
        }),
        _ => false,
    };
    if !valid {
        return Err(ProgramError::InvalidInstructionData);
    }
    market_account(program_id, market)?;
    if !actor.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    sponsor_account(sponsor)?;
    if !distinct(accounts)
        || token.address() != &pinocchio_token::ID
        || !token.executable()
        || system.address() != &SYSTEM_ID
        || !system.executable()
        || [base, quote, eb, eq].iter().any(|a| !a.is_writable())
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let key = *market.address().as_array();
    let used = market.data_len();
    if used > MAX_INDEXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let current = market.try_borrow()?;
    let view = indexed::IndexedMarket::load(&current, &key).map_err(state_error)?;
    if view.sponsor() != sponsor.address().as_ref() {
        return Err(ProgramError::InvalidSeeds);
    }
    let bump = current[9];
    let expected = stored_vault_authority(program_id, market, bump)?;
    let decimals = [mint_decimals(bm)?, mint_decimals(qm)?];
    if authority.address().as_array() != &expected.to_bytes()
        || current[10..12] != decimals
        || current[48..80] != *bm.address().as_array()
        || current[80..112] != *qm.address().as_array()
        || current[112..144] != *base.address().as_array()
        || current[144..176] != *quote.address().as_array()
        || current[224..256] != *authority.address().as_array()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // Derived claims are fixed-length and validate before the first write.
    // Use the actual writable market, as in batch_settle, with runtime
    // rollback on any subsequent rent, token CPI or balance failure.
    let derived_claim = opcode == 52 && current[296] == indexed::DERIVED_PENDING_LAYOUT;
    let mut next = if derived_claim {
        Vec::new()
    } else {
        vec![0; MAX_INDEXED_BYTES]
    };
    // Active fills stage directly from the actual immutable account.
    if !derived_claim && !matches!(opcode, 50 | 51) {
        next[..used].copy_from_slice(&current);
    }
    drop(current);
    let mints = [bm, qm];
    let vaults = [base, quote];
    let external = [eb, eq];
    let before = [
        token_amount(
            base,
            bm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
        token_amount(
            quote,
            qm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
    ];
    let external_before = [
        token_amount(eb, bm.address().as_ref(), actor.address().as_ref(), false)?,
        token_amount(eq, qm.address().as_ref(), actor.address().as_ref(), false)?,
    ];
    // Range funding and redemption move only internal custody. They
    // require both actual vault balances, and never pay tokens externally.
    if matches!(opcode, 53 | 54) {
        let identity = SeatIdentity {
            index: u16::from_le_bytes(data[1..3].try_into().unwrap()),
            generation: u64::from_le_bytes(data[3..11].try_into().unwrap()),
            owner: *actor.address().as_array(),
        };
        let (len, cap) = if opcode == 53 {
            let range = hybrid_engine::range_position::RangePosition {
                lower_sqrt_price_x64: u128::from_le_bytes(data[11..27].try_into().unwrap()),
                upper_sqrt_price_x64: u128::from_le_bytes(data[27..43].try_into().unwrap()),
                liquidity: u128::from_le_bytes(data[43..59].try_into().unwrap()),
            };
            let (len, _) = indexed::open_range(&mut next, used, &key, identity, range, before)
                .map_err(state_error)?;
            (len, u64::from_le_bytes(data[59..67].try_into().unwrap()))
        } else {
            let (len, _) = indexed::redeem_range(&mut next, used, &key, identity, before)
                .map_err(state_error)?;
            (len, 0)
        };
        return commit_resize(market, sponsor, system, &next[..len], cap);
    }
    let mut active_rent = None;
    let (new_len, floors, cap, input, output, incoming, outgoing) = if opcode == 52 {
        let request = HotBatchClaim {
            index: u16::from_le_bytes(data[1..3].try_into().unwrap()),
            generation: u64::from_le_bytes(data[3..11].try_into().unwrap()),
            epoch: u64::from_le_bytes(data[11..19].try_into().unwrap()),
            owner: *actor.address().as_array(),
        };
        let (len, payout) = if derived_claim {
            let rent = runtime_rent()?;
            let mut payouts = [HotBatchPayout {
                asset: 0,
                amount: 0,
                floors: [0, 0],
            }];
            let observation = indexed::ClaimRentObservation {
                sponsor: *sponsor.address().as_array(),
                market_lamports: market.lamports(),
                sponsor_lamports: sponsor.lamports(),
            };
            let (len, plan) = {
                let mut bytes = market.try_borrow_mut()?;
                indexed::claim_batch_with_rent(
                    &mut bytes,
                    used,
                    &key,
                    &[request],
                    before,
                    &mut payouts,
                    observation,
                    |len| rent.minimum_balance(len),
                )
                .map_err(state_error)?
            };
            active_rent = Some((rent, plan));
            (len, payouts[0])
        } else {
            indexed::claim(&mut next, used, &key, request, before).map_err(state_error)?
        };
        let out = usize::from(payout.asset);
        (len, payout.floors, 0, 1 - out, out, 0, payout.amount)
    } else if matches!(opcode, 55 | 56) {
        let buy = opcode == 55;
        let gross = u64::from_le_bytes(data[1..9].try_into().unwrap());
        let min_out = u64::from_le_bytes(data[9..17].try_into().unwrap());
        let cap = u64::from_le_bytes(data[17..25].try_into().unwrap());
        let (priced, floors) = indexed::swap_passive(
            &mut next,
            used,
            &key,
            indexed::PassiveRequest {
                buy,
                gross,
                min_out,
                vaults: before,
            },
        )
        .map_err(state_error)?;
        let input = usize::from(buy);
        (used, floors, cap, input, 1 - input, gross, priced.output)
    } else if matches!(opcode, 57 | 58) {
        let buy = opcode == 57;
        let max_input = u64::from_le_bytes(data[2..10].try_into().unwrap());
        let min_output = u64::from_le_bytes(data[10..18].try_into().unwrap());
        let cap = u64::from_le_bytes(data[18..26].try_into().unwrap());
        let mut legs = Vec::with_capacity(usize::from(data[1]));
        for row in data[26..].chunks_exact(9) {
            let amount = u64::from_le_bytes(row[1..].try_into().unwrap());
            legs.push(match row[0] {
                0 => HotMixedLeg::Active { base: amount },
                1 => HotMixedLeg::Passive { gross: amount },
                _ => return Err(ProgramError::InvalidInstructionData),
            });
        }
        let mut scratch = vec![0; MAX_INDEXED_BYTES];
        let mut transition = vec![0; MAX_INDEXED_BYTES];
        let (len, result) = indexed::execute_mixed(
            &mut next,
            used,
            &key,
            indexed::MixedRequest {
                buy,
                legs: &legs,
                max_input,
                min_output,
                vaults: before,
            },
            &mut scratch,
            &mut transition,
        )
        .map_err(state_error)?;
        let input = usize::from(buy);
        (
            len,
            result.floors,
            cap,
            input,
            1 - input,
            result.input,
            result.output,
        )
    } else {
        let bid = opcode == 51;
        let fill = u64::from_le_bytes(data[1..9].try_into().unwrap());
        let limit = u64::from_le_bytes(data[9..17].try_into().unwrap());
        let cap = u64::from_le_bytes(data[17..25].try_into().unwrap());
        let rent = runtime_rent()?;
        let current = market.try_borrow()?;
        let (result, plan) = indexed::stage_active_with_rent(
            &current,
            &key,
            indexed::ActiveRequest {
                bid,
                fill,
                limit,
                vaults: before,
            },
            &mut next,
            indexed::ActiveRentObservation {
                sponsor: *sponsor.address().as_array(),
                market_lamports: market.lamports(),
                sponsor_lamports: sponsor.lamports(),
                growth_cap: cap,
                sponsor_signed: sponsor.is_signer(),
            },
            |len| rent.minimum_balance(len),
        )
        .map_err(state_error)?;
        drop(current);
        active_rent = Some((rent, plan));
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
    if let Some((rent, plan)) = active_rent {
        if derived_claim {
            if new_len != used
                || market.data_len() != used
                || plan.top_up != 0
                || plan.refund != 0
                || market.lamports() != plan.market_after
                || sponsor.lamports() != plan.sponsor_after
                || !rent.is_exempt(market.lamports(), used)
            {
                return Err(ProgramError::InvalidAccountData);
            }
        } else {
            apply_resize_plan(market, sponsor, system, &next[..new_len], &rent, plan)?;
        }
    } else {
        commit_resize(market, sponsor, system, &next[..new_len], cap)?;
    }
    let bump_seed = [bump];
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_ref(),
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
            mints[asset].address().as_ref(),
            authority.address().as_ref(),
            true,
        )? != expected_vault[asset]
            || token_amount(
                external[asset],
                mints[asset].address().as_ref(),
                actor.address().as_ref(),
                false,
            )? != expected_external[asset]
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    Ok(())
}

// 59: count (u8), then count records of asset (u8), index (u16),
// generation (u64), epoch (u64). Shared accounts: market, both mints,
// both vaults, authority, token, bound sponsor, system; then one signed
// owner and one writable token destination per record. Repeated owners
// are allowed, but destinations must be distinct and disjoint from all
// owners and shared accounts. Limit six records for the runtime ABI.
fn batch_settle(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let count = usize::from(*data.get(1).ok_or(ProgramError::InvalidInstructionData)?);
    if !(1..=6).contains(&count) || data.len() != 2 + count * 19 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if accounts.len() != 9 + count * 2 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let [market, bm, qm, base, quote, authority, token, sponsor, system] = &accounts[..9] else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let rows = &accounts[9..];
    market_account(program_id, market)?;
    sponsor_account(sponsor)?;
    if !distinct(&accounts[..9])
        || token.address() != &pinocchio_token::ID
        || !token.executable()
        || system.address() != &SYSTEM_ID
        || !system.executable()
        || !base.is_writable()
        || !quote.is_writable()
        || rows
            .iter()
            .any(|a| accounts[..9].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let key = *market.address().as_array();
    let used = market.data_len();
    if used > MAX_INDEXED_BYTES {
        return Err(ProgramError::InvalidAccountData);
    }
    let current = market.try_borrow()?;
    let view = indexed::IndexedMarket::load(&current, &key).map_err(state_error)?;
    if view.sponsor() != sponsor.address().as_ref() {
        return Err(ProgramError::InvalidSeeds);
    }
    let bump = current[9];
    let expected = stored_vault_authority(program_id, market, bump)?;
    let decimals = [mint_decimals(bm)?, mint_decimals(qm)?];
    if authority.address().as_array() != &expected.to_bytes()
        || current[10..12] != decimals
        || current[48..80] != *bm.address().as_array()
        || current[80..112] != *qm.address().as_array()
        || current[112..144] != *base.address().as_array()
        || current[144..176] != *quote.address().as_array()
        || current[224..256] != *authority.address().as_array()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let derived = current[296] == indexed::DERIVED_PENDING_LAYOUT;
    let mut next = if derived {
        Vec::new()
    } else {
        current.to_vec()
    };
    drop(current);
    let mints = [bm, qm];
    let vaults = [base, quote];
    let balances = [
        token_amount(
            base,
            bm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
        token_amount(
            quote,
            qm.address().as_ref(),
            authority.address().as_ref(),
            true,
        )?,
    ];
    let mut requests = Vec::with_capacity(count);
    let mut assets = [0usize; 6];
    let mut expected_dest = [0u64; 6];
    for (i, pair) in rows.chunks_exact(2).enumerate() {
        let owner = &pair[0];
        let dest = &pair[1];
        if !owner.is_signer() {
            return Err(ProgramError::MissingRequiredSignature);
        }
        if !dest.is_writable()
            || rows
                .iter()
                .step_by(2)
                .any(|a| a.address() == dest.address())
            || rows[..i * 2]
                .iter()
                .skip(1)
                .step_by(2)
                .any(|a| a.address() == dest.address())
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let row = &data[2 + i * 19..2 + (i + 1) * 19];
        let asset = usize::from(row[0]);
        if asset > 1 {
            return Err(ProgramError::InvalidInstructionData);
        }
        assets[i] = asset;
        expected_dest[i] = token_amount(
            dest,
            mints[asset].address().as_ref(),
            owner.address().as_ref(),
            false,
        )?;
        requests.push(HotBatchClaim {
            index: u16::from_le_bytes(row[1..3].try_into().unwrap()),
            generation: u64::from_le_bytes(row[3..11].try_into().unwrap()),
            epoch: u64::from_le_bytes(row[11..19].try_into().unwrap()),
            owner: *owner.address().as_array(),
        });
    }
    let mut payouts = [HotBatchPayout {
        asset: 0,
        amount: 0,
        floors: [0, 0],
    }; 6];
    let rent = runtime_rent()?;
    let observation = indexed::ClaimRentObservation {
        sponsor: *sponsor.address().as_array(),
        market_lamports: market.lamports(),
        sponsor_lamports: sponsor.lamports(),
    };
    // Layout 8 has no pending rows to compact. The shared transition
    // validates every claim and rent observation before its first write.
    // Use the actual writable, program-owned account only for this
    // fixed-length path; any later error rolls back the instruction.
    let (new_len, rent_plan) = if derived {
        let mut bytes = market.try_borrow_mut()?;
        indexed::claim_batch_with_rent(
            &mut bytes,
            used,
            &key,
            &requests,
            balances,
            &mut payouts[..count],
            observation,
            |len| rent.minimum_balance(len),
        )
    } else {
        indexed::claim_batch_with_rent(
            &mut next,
            used,
            &key,
            &requests,
            balances,
            &mut payouts[..count],
            observation,
            |len| rent.minimum_balance(len),
        )
    }
    .map_err(state_error)?;
    let mut expected_vault = balances;
    for (i, payout) in payouts[..count].iter().enumerate() {
        let asset = assets[i];
        if usize::from(payout.asset) != asset {
            return Err(ProgramError::InvalidAccountData);
        }
        expected_vault[asset] = expected_vault[asset]
            .checked_sub(payout.amount)
            .ok_or(ProgramError::InsufficientFunds)?;
        expected_dest[i] = expected_dest[i]
            .checked_add(payout.amount)
            .ok_or(ProgramError::InvalidAccountData)?;
        if expected_vault[0] < payout.floors[0] || expected_vault[1] < payout.floors[1] {
            return Err(ProgramError::InsufficientFunds);
        }
    }
    if derived {
        // Reject any unexpected change in geometry or rent; all
        // borrows have been released before the first token CPI.
        if new_len != used
            || market.data_len() != used
            || rent_plan.top_up != 0
            || rent_plan.refund != 0
            || market.lamports() != rent_plan.market_after
            || sponsor.lamports() != rent_plan.sponsor_after
            || !rent.is_exempt(market.lamports(), used)
        {
            return Err(ProgramError::InvalidAccountData);
        }
    } else {
        apply_resize_plan(market, sponsor, system, &next[..new_len], &rent, rent_plan)?;
    }
    let bump_seed = [bump];
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_ref(),
        bump_seed.as_slice(),
    ];
    for (i, pair) in rows.chunks_exact(2).enumerate() {
        let asset = assets[i];
        transfer_checked(
            vaults[asset],
            mints[asset],
            &pair[1],
            authority,
            token,
            (payouts[i].amount, decimals[asset]),
            Some(&seeds),
        )?;
        if token_amount(
            &pair[1],
            mints[asset].address().as_ref(),
            pair[0].address().as_ref(),
            false,
        )? != expected_dest[i]
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    for asset in 0..2 {
        if token_amount(
            vaults[asset],
            mints[asset].address().as_ref(),
            authority.address().as_ref(),
            true,
        )? != expected_vault[asset]
        {
            return Err(ProgramError::InvalidAccountData);
        }
    }
    Ok(())
}

pub(super) fn process(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    match data.first() {
        Some(47) => initialize(program_id, accounts, data),
        Some(6..=9 | 12) => ordinary(program_id, accounts, data),
        Some(13 | 14) => collateral(program_id, accounts, data),
        Some(50..=58) => settle(program_id, accounts, data),
        Some(59) => batch_settle(program_id, accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
