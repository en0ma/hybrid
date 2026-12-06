use super::legacy_native_ask::{load_maker_balance, store_maker_balance};
use super::legacy_native_custody::{
    create_pda, load_custody, load_lazy_reserve, mint_decimals, token_account_fields,
    transfer_checked, verify_aggregate_coverage,
};
use pinocchio::{account::AccountView, address::Address, error::ProgramError, ProgramResult};
use solana_program::pubkey::Pubkey;

/// Opcode 39: establish market-bound cross-epoch reserve accounting.
/// Market authority (original market keypair) must sign. This instruction
/// creates NO epoch, attests NO fill and moves NO tokens.
///
/// data = 39 | genesis-domain[32]
/// accounts = market, custody PDA, lazy-reserve PDA, payer, system program.
#[inline(never)]
pub(super) fn initialize_market_lazy_reserve(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 33 || data[0] != 39 || accounts.len() != 5 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let market = &accounts[0];
    let custody_account = &accounts[1];
    let reserve_account = &accounts[2];
    let payer = &accounts[3];
    let system = &accounts[4];
    if !market.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if market.is_writable() || custody_account.is_writable() || !reserve_account.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    let market_header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market_header.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    load_custody(program_id, market, custody_account)?;
    let (expected, bump) = Pubkey::find_program_address(
        &[b"lazy-reserve", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if reserve_account.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let mut genesis = [0; 32];
    genesis.copy_from_slice(&data[1..33]);
    let state =
        hybrid_state::lazy_reserve::LazyReserve::new(bump, *market.address().as_array(), genesis)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
    create_pda(
        program_id,
        payer,
        reserve_account,
        system,
        &[b"lazy-reserve", market.address().as_array()],
        bump,
        hybrid_state::lazy_reserve::LAZY_RESERVE_BYTES,
    )?;
    let mut bytes = reserve_account.try_borrow_mut()?;
    state
        .encode(&mut bytes)
        .map_err(|_| ProgramError::InvalidAccountData)
}

const CLAIM_PREFIX_BYTES: usize = 1 + 32 + 4 + 8 + 6 * 8 + 1;
const MAX_MERKLE_DEPTH: usize = 12;

#[inline(never)]
pub(super) fn process_frozen_claim_preflight(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    verify_claim(program_id, accounts, data, false).map(|_| ())
}

/// Internal result of authenticated claim verification. The payout processor
/// consumes it immediately, before any account mutation or CPI. Never expose
/// this as an instruction or a persistent authorization capability.
pub(super) struct VerifiedClaim {
    pub(super) seat: u32,
    pub(super) amounts: [u64; 6],
    pub(super) epoch: hybrid_state::frozen_epoch::FrozenEpochView,
    pub(super) balance: hybrid_state::MakerBalance,
}

/// Reusable cryptographic, account/PDA and balance-owner checks.
/// For an atomic payout, epoch and maker-balance must be writable. Other
/// accounts may inherit transaction-wide writable privileges (e.g. a claim
/// followed by a deposit), but this verifier never mutates them.
pub(super) fn verify_claim(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
    allow_claim_writes: bool,
) -> Result<VerifiedClaim, ProgramError> {
    let expected_opcode = if allow_claim_writes { 40 } else { 38 };
    if accounts.len() != 4 || data.len() < CLAIM_PREFIX_BYTES || data[0] != expected_opcode {
        return Err(ProgramError::InvalidInstructionData);
    }
    let [market, epoch_account, balance_account, maker] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id)
        || !epoch_account.owned_by(program_id)
        || !balance_account.owned_by(program_id)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    // Opcode 38 retains its read-only account-meta policy. Opcode 40 may
    // inherit market writability from other instructions in the transaction.
    if (!allow_claim_writes
        && (market.is_writable() || epoch_account.is_writable() || balance_account.is_writable()))
        || (allow_claim_writes && (!epoch_account.is_writable() || !balance_account.is_writable()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if market.address() == epoch_account.address()
        || market.address() == balance_account.address()
        || epoch_account.address() == balance_account.address()
        || maker.address() == epoch_account.address()
        || maker.address() == balance_account.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let market_state = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market_state.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let epoch_data = epoch_account.try_borrow()?;
    let epoch = hybrid_state::frozen_epoch::FrozenEpochView::decode(&epoch_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if epoch.header.market != *market.address().as_array()
        || epoch.header.program != *program_id.as_array()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let epoch_id = epoch.header.epoch_id.to_le_bytes();
    let (expected, bump) = Pubkey::find_program_address(
        &[b"frozen-epoch", market.address().as_array(), &epoch_id],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if epoch_account.address().as_array() != &expected.to_bytes() || epoch.header.bump != bump {
        return Err(ProgramError::InvalidSeeds);
    }
    let balance = load_maker_balance(program_id, market, balance_account, maker)?;
    let mut genesis = [0u8; 32];
    genesis.copy_from_slice(&data[1..33]);
    let seat = u32::from_le_bytes(
        data[33..37]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let weight = u64::from_le_bytes(
        data[37..45]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let mut amounts = [0u64; 6];
    for (i, amount) in amounts.iter_mut().enumerate() {
        *amount = u64::from_le_bytes(
            data[45 + 8 * i..53 + 8 * i]
                .try_into()
                .map_err(|_| ProgramError::InvalidInstructionData)?,
        );
    }
    let depth = usize::from(data[93]);
    let (siblings, remainder) = data[CLAIM_PREFIX_BYTES..].as_chunks::<32>();
    if depth > MAX_MERKLE_DEPTH || siblings.len() != depth || !remainder.is_empty() {
        return Err(ProgramError::InvalidInstructionData);
    }
    // Use Solana's SHA-256 syscall rather than linking the host-side
    // sha2 verification crate into the executable; preserve byte-for-byte
    // parity with hybrid-settlement::frozen_claim_gate and the SDK.
    if epoch.header.genesis != genesis
        || balance.owner != *maker.address().as_array()
        || balance.market != *market.address().as_array()
        || seat >= epoch.header.maker_count
        || weight == 0
        || epoch
            .is_claimed(&epoch_data, seat)
            .map_err(|_| ProgramError::InvalidAccountData)?
    {
        return Err(ProgramError::InvalidArgument);
    }
    if amounts
        .iter()
        .zip(epoch.header.totals)
        .any(|(amount, total)| *amount > total)
    {
        return Err(ProgramError::InvalidArgument);
    }
    let base = if epoch.header.side == 0 {
        amounts[0]
    } else {
        amounts[1]
    };
    if base == 0
        || (epoch.header.side == 0 && (amounts[1] != 0 || amounts[2] != 0 || amounts[4] != 0))
        || (epoch.header.side == 1 && (amounts[0] != 0 || amounts[3] != 0 || amounts[5] != 0))
    {
        return Err(ProgramError::InvalidArgument);
    }
    let mut hash = claim_leaf_hash(&epoch.header.commitment, maker.address(), data);
    let mut node_count = epoch.header.maker_count;
    let mut index = seat;
    let mut used = 0usize;
    while node_count > 1 {
        let sibling = siblings
            .get(used)
            .ok_or(ProgramError::InvalidInstructionData)?;
        if index.is_multiple_of(2) && index + 1 >= node_count && sibling != &hash {
            return Err(ProgramError::InvalidArgument);
        }
        hash = if index.is_multiple_of(2) {
            solana_program::hash::hashv(&[b"HYBRID_MAKER_PUBKEY_NODE_V1\0", &hash, sibling])
                .to_bytes()
        } else {
            solana_program::hash::hashv(&[b"HYBRID_MAKER_PUBKEY_NODE_V1\0", sibling, &hash])
                .to_bytes()
        };
        index /= 2;
        node_count = node_count.div_ceil(2);
        used += 1;
    }
    if used != siblings.len() || hash != epoch.header.claim_root {
        return Err(ProgramError::InvalidArgument);
    }
    Ok(VerifiedClaim {
        seat,
        amounts,
        epoch,
        balance,
    })
}

/// The caller has validated the fixed claim prefix. SHA-256 hashes the
/// concatenation of the slices, so the existing little-endian wire bytes
/// are identical to the previously decoded and re-encoded leaf fields.
fn claim_leaf_hash(commitment: &[u8; 32], maker: &Address, data: &[u8]) -> [u8; 32] {
    solana_program::hash::hashv(&[
        b"HYBRID_MAKER_PUBKEY_CLAIM_V1\0",
        commitment,
        &data[33..37],
        maker.as_array(),
        &data[37..93],
    ])
    .to_bytes()
}

/// Opcode 40: authenticated, atomic CLAIM payout from an already trusted
/// frozen epoch. There is deliberately no public arbitrary-root sealer.
/// Only a future execution-derived sealing path may create epoch PDAs.
///
/// The entire instruction, including all state writes and the checked SPL
/// CPI, is one Solana transaction. Any failure MUST return Err, allowing
/// Solana's rollback to restore the claimed bitmap and all reserve balances.
///
/// data = exactly the opcode 38 claim payload with byte 0 replaced by 40.
/// accounts = [market, frozen epoch, maker balance, maker signer, custody,
///             market lazy reserve, payout vault, destination SPL account,
///             mint, vault authority PDA, SPL token program].
#[inline(never)]
pub(super) fn process_atomic_frozen_claim(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if accounts.len() != 11 || data.first() != Some(&40) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let [market, epoch_account, balance_account, maker, custody_account, reserve_account, vault, destination, mint, vault_authority, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !epoch_account.is_writable()
        || !balance_account.is_writable()
        || !reserve_account.is_writable()
        || !vault.is_writable()
        || !destination.is_writable()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if token_program.address() != &pinocchio_token::ID
        || vault.address() == destination.address()
        || reserve_account.address() == epoch_account.address()
        || reserve_account.address() == balance_account.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    // Verify the original opcode 40 bytes and authenticate the epoch and
    // maker balance once. No writes or CPI occur between verification and
    // consumption. record_claim still revalidates the epoch before writing.
    let VerifiedClaim {
        seat,
        amounts,
        epoch,
        mut balance,
    } = verify_claim(program_id, &accounts[..4], data, true)?;
    let custody = load_custody(program_id, market, custody_account)?;
    let mut reserve = load_lazy_reserve(program_id, market, reserve_account)?;
    if reserve.genesis != epoch.header.genesis
        || epoch.header.epoch_id >= reserve.next_epoch_id
        || epoch.header.base_vault != custody.base_vault
        || epoch.header.quote_vault != custody.quote_vault
    {
        return Err(ProgramError::InvalidAccountData);
    }

    // Existing maker collateral is debited exactly once, after the fill has
    // moved collateral to the taker during authenticated epoch execution.
    let (spent, payout, expected_vault, expected_mint, decimals) = if epoch.header.side == 0 {
        balance.locked_base = balance
            .locked_base
            .checked_sub(amounts[0])
            .ok_or(ProgramError::InsufficientFunds)?;
        (
            amounts[0],
            amounts[3],
            custody.quote_vault,
            custody.quote_mint,
            custody.quote_decimals,
        )
    } else {
        balance.locked_quote = balance
            .locked_quote
            .checked_sub(amounts[2])
            .ok_or(ProgramError::InsufficientFunds)?;
        (
            amounts[2],
            amounts[1],
            custody.base_vault,
            custody.base_mint,
            custody.base_decimals,
        )
    };
    if spent == 0
        || payout == 0
        || *vault.address().as_array() != expected_vault
        || *mint.address().as_array() != expected_mint
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let (expected_authority, authority_bump) = Pubkey::find_program_address(
        &[b"vault-authority", market.address().as_array()],
        &Pubkey::new_from_array(*program_id.as_array()),
    );
    if vault_authority.address().as_array() != &expected_authority.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let (vault_mint, vault_owner) = token_account_fields(vault)?;
    let (destination_mint, destination_owner) = token_account_fields(destination)?;
    if vault_mint != expected_mint
        || destination_mint != expected_mint
        || vault_owner != expected_authority.to_bytes()
        || destination_owner != *maker.address().as_array()
        || mint_decimals(mint)? != decimals
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // Physical SPL amount is at the fixed classic SPL Token Account offset
    // (never rely solely on balances recorded by Hybrid's own accounts).
    let token_data = vault.try_borrow()?;
    let available = u64::from_le_bytes(
        token_data[64..72]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
    );
    drop(token_data);
    let (base_floor, quote_floor) = reserve
        .vault_floor(custody.total_base, custody.total_quote)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let current_floor = if epoch.header.side == 0 {
        quote_floor
    } else {
        base_floor
    };
    if available < current_floor {
        return Err(ProgramError::InsufficientFunds);
    }
    // Simulate the complete successful post-CPI state before touching an
    // account or invoking SPL Token. A malicious member cannot draw another
    // epoch's reserves, even when this epoch has a valid Merkle root.
    reserve
        .release_claim(amounts)
        .map_err(|_| ProgramError::InsufficientFunds)?;
    let (next_base_floor, next_quote_floor) = reserve
        .vault_floor(custody.total_base, custody.total_quote)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    let next_floor = if epoch.header.side == 0 {
        next_quote_floor
    } else {
        next_base_floor
    };
    if available
        .checked_sub(payout)
        .ok_or(ProgramError::InsufficientFunds)?
        < next_floor
    {
        return Err(ProgramError::InsufficientFunds);
    }

    // These three writes and the checked SPL transfer succeed or fail as
    // one instruction. A failed CPI returns Err: Solana atomically restores
    // these writes, so no claim can be burned without receiving its payout.
    {
        let mut bytes = epoch_account.try_borrow_mut()?;
        epoch
            .record_claim(&mut bytes, seat, amounts)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    store_maker_balance(balance_account, &balance)?;
    {
        let mut bytes = reserve_account.try_borrow_mut()?;
        reserve
            .encode(&mut bytes)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    }
    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[b"vault-authority", market.address().as_array(), &bump];
    transfer_checked(
        vault,
        mint,
        destination,
        vault_authority,
        token_program,
        (payout, decimals),
        Some(seeds),
    )
}

pub(super) fn payout(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let market = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if !market.owned_by(program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if header.flags & super::MARKET_FLAG_AGGREGATE_GUARD == 0 {
        return process_atomic_frozen_claim(program_id, accounts, data);
    }
    let split = accounts
        .len()
        .checked_sub(4)
        .ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (inner, tail) = accounts.split_at(split);
    let custody = inner.get(4).ok_or(ProgramError::NotEnoughAccountKeys)?;
    let guard = [&tail[0], &tail[1], &tail[2], &tail[3]];
    verify_aggregate_coverage(program_id, market, custody, guard)?;
    process_atomic_frozen_claim(program_id, inner, data)?;
    verify_aggregate_coverage(program_id, market, custody, guard)
}
