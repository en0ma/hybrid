#![allow(unexpected_cfgs)]

use solana_program::{
    account_info::AccountInfo,
    declare_id,
    entrypoint::ProgramResult,
    instruction::{AccountMeta, Instruction},
    program::{invoke, invoke_signed},
    program_error::ProgramError,
    pubkey::Pubkey,
    rent::Rent,
    sysvar::Sysvar,
};

declare_id!("US517G5965aydkZ46HS38QLi7UQiSojurfbQfKCELFx");

#[cfg(all(
    not(feature = "no-entrypoint"),
    not(feature = "m87-compact-storage-probe"),
    not(feature = "m87-native-indexed-probe"),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
solana_program::entrypoint!(process_instruction);

#[cfg(all(
    feature = "m87-compact-storage-probe",
    any(
        feature = "native-integrated",
        feature = "optimized-integrated",
        feature = "cu-pinocchio-probe"
    )
))]
compile_error!(
    "compact-storage probe requires --no-default-features and no other entrypoint features"
);
#[cfg(all(feature = "m87-compact-storage-probe", not(feature = "no-entrypoint")))]
mod compact_storage_probe;
#[cfg(all(feature = "m87-compact-storage-probe", not(feature = "no-entrypoint")))]
mod indexed_market_probe;
#[cfg(all(feature = "m87-compact-storage-probe", not(feature = "no-entrypoint")))]
use compact_storage_probe::process as process_compact_storage_probe;
#[cfg(all(feature = "m87-compact-storage-probe", not(feature = "no-entrypoint")))]
solana_program::entrypoint!(process_compact_storage_probe);

#[cfg(all(
    feature = "m87-native-indexed-probe",
    any(
        feature = "m87-compact-storage-probe",
        feature = "native-integrated",
        feature = "optimized-integrated",
        feature = "cu-pinocchio-probe"
    )
))]
compile_error!("native indexed probe requires --no-default-features and an isolated entrypoint");
#[cfg(all(feature = "m87-native-indexed-probe", not(feature = "no-entrypoint")))]
mod indexed_market_native;
#[cfg(all(feature = "m87-native-indexed-probe", not(feature = "no-entrypoint")))]
use indexed_market_native::process as process_indexed_native;
#[cfg(all(feature = "m87-native-indexed-probe", not(feature = "no-entrypoint")))]
pinocchio::program_entrypoint!(process_indexed_native, 32);
#[cfg(all(feature = "m87-native-indexed-probe", not(feature = "no-entrypoint")))]
pinocchio::default_allocator!();

// Research-only ELF: never used for full lifecycle or production.
// Default binary and all existing features keep their original dispatch.
#[cfg(all(
    not(feature = "no-entrypoint"),
    feature = "cu-hot-market-probe",
    not(all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ))
))]
use research_hot_market::execute as process_pinocchio_probe;

#[cfg(all(
    not(feature = "no-entrypoint"),
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
))]
fn process_integrated_pinocchio_candidate(
    program_id: &pinocchio::address::Address,
    accounts: &[pinocchio::account::AccountView],
    data: &[u8],
) -> pinocchio::ProgramResult {
    use pinocchio::error::ProgramError;
    // Classify once, before any mutation. Never fall back after execution.
    let integrated = if integrated_abi::new_market_request(data) {
        true
    } else if let Some(market) = accounts.first() {
        if market.owned_by(program_id) && market.data_len() >= integrated_abi::MAGIC.len() {
            integrated_abi::integrated_header(&market.try_borrow()?)
                .map_err(|_| ProgramError::InvalidAccountData)?
        } else {
            false
        }
    } else {
        false
    };
    if integrated {
        if !integrated_abi::allowed_instruction(data) {
            return Err(ProgramError::InvalidInstructionData);
        }
        return research_hot_market::execute(program_id, accounts, data);
    }
    match data.first() {
        Some(0..=3) => {
            legacy_diagnostics::execute(data).map_err(|_| ProgramError::InvalidInstructionData)
        }
        Some(4 | 5 | 10 | 22) => legacy_native_readonly::execute(program_id, accounts, data),
        Some(6 | 7) => legacy_native_ask::execute(program_id, accounts, data),
        Some(8 | 9) => legacy_native_ask::execute_bid(program_id, accounts, data),
        Some(11) => legacy_native_custody::initialize_custody(program_id, accounts, data),
        Some(12) => legacy_native_custody::initialize_balance(program_id, accounts),
        Some(13 | 14) => legacy_native_custody::collateral(program_id, accounts, data),
        Some(15 | 16 | 23 | 24) => legacy_native_buy::execute(program_id, accounts, data),
        Some(17 | 18 | 25 | 26) => legacy_native_sell::execute(program_id, accounts, data),
        Some(19) => legacy_native_custody::initialize_pool(program_id, accounts, data),
        Some(20 | 21) => legacy_native_custody::passive_position(program_id, accounts, data),
        Some(27) => legacy_native_page::close_detached(program_id, accounts, data),
        Some(28) => legacy_native_page::recreate_tail(program_id, accounts, data),
        Some(29..=32) => legacy_native_linked::process_linked_maker(program_id, accounts, data),
        Some(33..=37) => legacy_native_passive::execute(program_id, accounts, data),
        Some(38) => legacy_native_claim::process_frozen_claim_preflight(program_id, accounts, data),
        Some(39) => legacy_native_claim::initialize_market_lazy_reserve(program_id, accounts, data),
        Some(40) => legacy_native_claim::payout(program_id, accounts, data),
        Some(41) => legacy_native_ask_seal::execute(program_id, accounts, data),
        Some(42) => legacy_native_bid_seal::execute(program_id, accounts, data),
        Some(43) => legacy_native_multilevel::preflight_multilevel_bid(program_id, accounts, data),
        Some(44 | 45) => legacy_native_multipage_seal::execute(program_id, accounts, data),
        Some(46) => legacy_native_passive::process_hybrid(program_id, accounts, data),
        Some(47) => legacy_native_market_init::initialize_active_market(program_id, accounts, data),
        Some(48) => legacy_native_direct_ask::execute(program_id, accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
#[cfg(all(
    not(feature = "no-entrypoint"),
    feature = "cu-pinocchio-probe",
    not(feature = "cu-hot-market-probe")
))]
use research_pinocchio_withdraw::execute as process_pinocchio_probe;
#[cfg(any(
    all(
        feature = "optimized-integrated",
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ),
    all(
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        ),
        not(feature = "no-entrypoint")
    )
))]
mod integrated_abi;
#[cfg(all(
    feature = "optimized-integrated",
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
mod integrated_dispatch;
#[cfg(any(
    feature = "cu-hot-market-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    all(
        feature = "optimized-integrated",
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    )
))]
mod research_hot_market;
#[cfg(all(
    not(feature = "no-entrypoint"),
    feature = "cu-pinocchio-probe",
    not(all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ))
))]
pinocchio::program_entrypoint!(process_pinocchio_probe, 32);
#[cfg(all(
    not(feature = "no-entrypoint"),
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
))]
pinocchio::program_entrypoint!(process_integrated_pinocchio_candidate, 64);
#[cfg(all(
    not(feature = "no-entrypoint"),
    any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )
))]
pinocchio::default_allocator!();
#[cfg(feature = "cu-pinocchio-probe")]
mod research_pinocchio_withdraw;

#[cfg(not(target_os = "solana"))]
pub mod client;
#[cfg(not(target_os = "solana"))]
pub mod client_audit;
#[cfg(not(target_os = "solana"))]
pub mod client_journal;
#[cfg(not(target_os = "solana"))]
pub mod client_maker;
#[cfg(not(target_os = "solana"))]
pub mod client_recovery;
#[cfg(not(target_os = "solana"))]
pub mod client_rpc;
#[cfg(not(target_os = "solana"))]
pub mod client_session;
#[cfg(not(target_os = "solana"))]
pub mod client_store;
#[cfg(not(target_os = "solana"))]
pub mod client_submission;
#[cfg(not(target_os = "solana"))]
pub mod client_trader;
#[cfg(not(target_os = "solana"))]
pub mod client_transport;
// Staged maintenance helper; no public instruction dispatch until every
// book consumer supports compact capacity and SBF rollback is verified.
#[allow(dead_code)]
mod compact_book_resize;
// Compile-time only instrumentation: never enable on a release ELF.
#[inline(always)]
fn cu_marker(_label: &str) {
    #[cfg(all(feature = "cu-profile", target_os = "solana"))]
    {
        solana_program::msg!(_label);
        solana_program::log::sol_log_compute_units();
    }
}

mod direct_ask_settlement;
mod frozen_claim_payout;
mod frozen_claim_preflight;
mod lazy_ask_execute;
mod lazy_bid_execute;
mod lazy_multilevel_bid;
mod lazy_multipage_bid_execute;
mod lazy_reserve;
mod legacy_diagnostics;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_ask;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_ask_seal;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_bid_seal;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_buy;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_claim;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_custody;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_direct_ask;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_linked;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_market_init;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_multilevel;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_multipage_seal;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_page;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_passive;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_readonly;
#[cfg(all(
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    ),
    not(feature = "no-entrypoint")
))]
mod legacy_native_sell;
mod linked_maker;
mod market_init;
mod multipage_buy;
mod multipage_sell;
mod page_lifecycle;
mod passive_multi;
#[cfg(feature = "cu-classic-cpi")]
mod research_classic_transfer;
#[cfg(feature = "cu-cached-pda")]
mod withdraw_cached_pda;

/// Fixed passive trading fee until authenticated per-market configuration exists.
const PASSIVE_FEE_BPS: u16 = 100;
mod passive_swap;

// The market flag is monotone: initializing either liability ledger opts
// every token-moving instruction into the canonical aggregate guard.
const MARKET_FLAG_AGGREGATE_GUARD: u16 = 2;

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    #[cfg(all(
        feature = "optimized-integrated",
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ))]
    if integrated_dispatch::is_integrated(program_id, accounts, data)? {
        if !integrated_abi::allowed_instruction(data) {
            return Err(ProgramError::InvalidInstructionData);
        }
        return research_hot_market::execute(program_id, accounts, data);
    }
    if matches!(
        data.first(),
        Some(13..=18 | 20 | 21 | 23..=26 | 33..=37 | 40..=42 | 44 | 45 | 48)
    ) {
        let market = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
        if market.owner != program_id {
            return Err(ProgramError::IncorrectProgramId);
        }
        let header = hybrid_state::MarketHeader::decode_from(&market.try_borrow_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if header.flags & MARKET_FLAG_AGGREGATE_GUARD != 0 {
            let split = accounts
                .len()
                .checked_sub(4)
                .ok_or(ProgramError::NotEnoughAccountKeys)?;
            let (inner, tail) = accounts.split_at(split);
            let guard = [&tail[0], &tail[1], &tail[2], &tail[3]];
            let custody_index = if data[0] == 40 { 4 } else { 1 };
            let custody = inner
                .get(custody_index)
                .ok_or(ProgramError::NotEnoughAccountKeys)?;
            verify_aggregate_coverage(program_id, market, custody, guard)?;
            dispatch_instruction(program_id, inner, data)?;
            return verify_aggregate_coverage(program_id, market, custody, guard);
        }
    }
    dispatch_instruction(program_id, accounts, data)
}

// Guard tail: canonical passive pool, lazy reserve, base vault, quote vault.
// A missing ledger must be proven by its canonical system-owned empty PDA.
#[inline(never)]
fn verify_aggregate_coverage(
    program_id: &Pubkey,
    market: &AccountInfo,
    custody_account: &AccountInfo,
    guard: [&AccountInfo; 4],
) -> ProgramResult {
    let custody = load_custody(program_id, market, custody_account)?;
    let (pool_key, bump) =
        Pubkey::find_program_address(&[b"passive-pool", market.key.as_ref()], program_id);
    let (reserve_key, _) =
        Pubkey::find_program_address(&[b"lazy-reserve", market.key.as_ref()], program_id);
    if *guard[0].key != pool_key
        || *guard[1].key != reserve_key
        || guard[2].key.to_bytes() != custody.base_vault
        || guard[3].key.to_bytes() != custody.quote_vault
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let pool = if guard[0].owner == program_id {
        let state = hybrid_state::passive::PoolAccount::decode_from(&guard[0].try_borrow_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if state.market != market.key.to_bytes() || state.bump != bump {
            return Err(ProgramError::InvalidAccountData);
        }
        state.pool
    } else if *guard[0].owner == Pubkey::default() && guard[0].data_is_empty() {
        hybrid_state::passive::PassivePool::default()
    } else {
        return Err(ProgramError::InvalidAccountData);
    };
    let (base, quote) = if guard[1].owner == program_id {
        lazy_reserve::load_lazy_reserve(program_id, market, guard[1])?
            .vault_floor(custody.total_base, custody.total_quote)
            .map_err(|_| ProgramError::InvalidAccountData)?
    } else if *guard[1].owner == Pubkey::default() && guard[1].data_is_empty() {
        (custody.total_base, custody.total_quote)
    } else {
        return Err(ProgramError::InvalidAccountData);
    };
    let (authority, _) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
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

fn dispatch_instruction(
    _program_id: &Pubkey,
    _accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    match data.first().copied() {
        Some(0..=3) => {
            legacy_diagnostics::execute(data).map_err(|_| ProgramError::InvalidInstructionData)
        }
        Some(4) => process_state_backed_match(_accounts),
        Some(5) => process_multipage_state_backed_match(_program_id, _accounts, data),
        Some(6) | Some(7) => process_active_order(_program_id, _accounts, data),
        Some(8) | Some(9) => process_active_bid_order(_program_id, _accounts, data),
        Some(10) => process_state_backed_plan(_accounts),
        Some(11) => process_init_custody(_program_id, _accounts, data),
        Some(12) => process_init_maker_balance(_program_id, _accounts),
        Some(13) => process_deposit(_program_id, _accounts, data),
        Some(14) => process_withdraw(_program_id, _accounts, data),
        Some(15) | Some(16) => process_buy_swap(_program_id, _accounts, data),
        Some(17) | Some(18) => process_sell_swap(_program_id, _accounts, data),
        Some(19) => process_init_passive_pool(_program_id, _accounts, data),
        Some(20) => process_open_passive_position(_program_id, _accounts, data),
        Some(21) => process_close_passive_position(_program_id, _accounts, data),
        Some(22) => process_validate_linked_book(_program_id, _accounts, data),
        Some(23) | Some(24) => multipage_buy::process_multipage_buy(_program_id, _accounts, data),
        Some(25) | Some(26) => multipage_sell::process_multipage_sell(_program_id, _accounts, data),
        Some(27) | Some(28) => page_lifecycle::process_page_lifecycle(_program_id, _accounts, data),
        Some(29) | Some(30) | Some(31) | Some(32) => {
            linked_maker::process_linked_maker(_program_id, _accounts, data)
        }
        Some(33) | Some(34) => passive_swap::process(_program_id, _accounts, data),
        Some(35) | Some(36) => passive_multi::process(_program_id, _accounts, data),
        Some(37) => passive_multi::process_batch(_program_id, _accounts, data),
        Some(38) => {
            frozen_claim_preflight::process_frozen_claim_preflight(_program_id, _accounts, data)
        }
        Some(39) => lazy_reserve::initialize_market_lazy_reserve(_program_id, _accounts, data),
        Some(40) => frozen_claim_payout::process_atomic_frozen_claim(_program_id, _accounts, data),
        Some(41) => lazy_ask_execute::execute_and_seal_ask(_program_id, _accounts, data),
        Some(42) => lazy_bid_execute::execute_and_seal_bid(_program_id, _accounts, data),
        Some(43) => lazy_multilevel_bid::preflight_multilevel_bid(_program_id, _accounts, data),
        Some(44 | 45) => {
            lazy_multipage_bid_execute::execute_and_seal_multipage(_program_id, _accounts, data)
        }
        Some(46) => passive_multi::process_hybrid(_program_id, _accounts, data),
        Some(47) => market_init::initialize_active_market(_program_id, _accounts, data),
        Some(48) => direct_ask_settlement::execute(_program_id, _accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

/// Read-only on-chain preflight for a future mutable cross-page swap ABI.
/// Accounts: market, then (order page, owner sidecar) pairs in canonical order.
/// data: [22, side (0 ask / 1 bid), page count]. No token movements.
#[inline(never)]
fn process_validate_linked_book(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    if data.len() != 3 || (data[1] != 0 && data[1] != 1) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let count = usize::from(data[2]);
    if count == 0 || count > 8 || accounts.len() != 1 + 2 * count {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    if accounts.iter().any(|account| account.owner != program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let market = hybrid_state::MarketHeader::decode_from(&accounts[0].try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut total = 0usize;
    if data[1] == 0 {
        let mut pages = Vec::with_capacity(count);
        for index in 0..count {
            let page_account = &accounts[1 + 2 * index];
            let sidecar_account = &accounts[2 + 2 * index];
            let index_bytes = (index as u32).to_le_bytes();
            let (expected, _) = Pubkey::find_program_address(
                &[b"ask-page", accounts[0].key.as_ref(), &index_bytes],
                program_id,
            );
            if *page_account.key != expected || page_account.key == sidecar_account.key {
                return Err(ProgramError::InvalidSeeds);
            }
            if index == 0 && market.reserved2 != sidecar_account.key.to_bytes() {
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
                &[b"bid-page", accounts[0].key.as_ref(), &index_bytes],
                program_id,
            );
            if *page_account.key != expected || page_account.key == sidecar_account.key {
                return Err(ProgramError::InvalidSeeds);
            }
            if index == 0 && market.bid_owner_tag() != owner_tag(sidecar_account.key) {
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

const TOKEN_PROGRAM_ID: Pubkey =
    solana_program::pubkey!("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");

fn token_account_fields(account: &AccountInfo) -> Result<([u8; 32], [u8; 32]), ProgramError> {
    if *account.owner != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = account.try_borrow_data()?;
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

fn mint_decimals(account: &AccountInfo) -> Result<u8, ProgramError> {
    if *account.owner != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = account.try_borrow_data()?;
    if data.len() < 82 || data[45] == 0 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(data[44])
}

fn create_program_pda<'a>(
    program_id: &Pubkey,
    payer: &AccountInfo<'a>,
    target: &AccountInfo<'a>,
    system_program: &AccountInfo<'a>,
    seeds: &[&[u8]],
    bump: u8,
    space: usize,
) -> ProgramResult {
    if *system_program.key != Pubkey::default() || !payer.is_signer || !payer.is_writable {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if *target.owner != Pubkey::default() || !target.data_is_empty() || !target.is_writable {
        return Err(ProgramError::InvalidAccountData);
    }

    let required_lamports = Rent::get()?.minimum_balance(space);
    let bump_bytes = [bump];
    let mut signer_seeds = Vec::with_capacity(seeds.len() + 1);
    signer_seeds.extend_from_slice(seeds);
    signer_seeds.push(&bump_bytes);

    if target.lamports() == 0 {
        let mut ix_data = Vec::with_capacity(52);
        ix_data.extend_from_slice(&0u32.to_le_bytes());
        ix_data.extend_from_slice(&required_lamports.to_le_bytes());
        ix_data.extend_from_slice(&(space as u64).to_le_bytes());
        ix_data.extend_from_slice(program_id.as_ref());
        let ix = Instruction {
            program_id: Pubkey::default(),
            accounts: vec![
                AccountMeta::new(*payer.key, true),
                AccountMeta::new(*target.key, true),
            ],
            data: ix_data,
        };
        return invoke_signed(
            &ix,
            &[payer.clone(), target.clone(), system_program.clone()],
            &[&signer_seeds],
        );
    }

    let top_up = required_lamports.saturating_sub(target.lamports());
    if top_up > 0 {
        let mut transfer_data = Vec::with_capacity(12);
        transfer_data.extend_from_slice(&2u32.to_le_bytes());
        transfer_data.extend_from_slice(&top_up.to_le_bytes());
        let transfer = Instruction {
            program_id: Pubkey::default(),
            accounts: vec![
                AccountMeta::new(*payer.key, true),
                AccountMeta::new(*target.key, false),
            ],
            data: transfer_data,
        };
        invoke(
            &transfer,
            &[payer.clone(), target.clone(), system_program.clone()],
        )?;
    }

    let mut allocate_data = Vec::with_capacity(12);
    allocate_data.extend_from_slice(&8u32.to_le_bytes());
    allocate_data.extend_from_slice(&(space as u64).to_le_bytes());
    let allocate = Instruction {
        program_id: Pubkey::default(),
        accounts: vec![AccountMeta::new(*target.key, true)],
        data: allocate_data,
    };
    invoke_signed(
        &allocate,
        &[target.clone(), system_program.clone()],
        &[&signer_seeds],
    )?;

    let mut assign_data = Vec::with_capacity(36);
    assign_data.extend_from_slice(&1u32.to_le_bytes());
    assign_data.extend_from_slice(program_id.as_ref());
    let assign = Instruction {
        program_id: Pubkey::default(),
        accounts: vec![AccountMeta::new(*target.key, true)],
        data: assign_data,
    };
    invoke_signed(
        &assign,
        &[target.clone(), system_program.clone()],
        &[&signer_seeds],
    )
}

fn transfer_checked<'a>(
    source: &AccountInfo<'a>,
    mint: &AccountInfo<'a>,
    destination: &AccountInfo<'a>,
    authority: &AccountInfo<'a>,
    token_program: &AccountInfo<'a>,
    amount_and_decimals: (u64, u8),
    signer_seeds: Option<&[&[u8]]>,
) -> ProgramResult {
    let (amount, decimals) = amount_and_decimals;
    if *token_program.key != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    let mut data = Vec::with_capacity(10);
    data.push(12);
    data.extend_from_slice(&amount.to_le_bytes());
    data.push(decimals);
    let ix = Instruction {
        program_id: TOKEN_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*source.key, false),
            AccountMeta::new_readonly(*mint.key, false),
            AccountMeta::new(*destination.key, false),
            AccountMeta::new_readonly(*authority.key, true),
        ],
        data,
    };
    let infos = [
        source.clone(),
        mint.clone(),
        destination.clone(),
        authority.clone(),
        token_program.clone(),
    ];
    if let Some(seeds) = signer_seeds {
        invoke_signed(&ix, &infos, &[seeds])
    } else {
        invoke(&ix, &infos)
    }
}

fn transfer_tokens<'a>(
    source: &AccountInfo<'a>,
    destination: &AccountInfo<'a>,
    authority: &AccountInfo<'a>,
    token_program: &AccountInfo<'a>,
    amount: u64,
    signer_seeds: Option<&[&[u8]]>,
) -> ProgramResult {
    if *token_program.key != TOKEN_PROGRAM_ID || amount == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let mut data = Vec::with_capacity(9);
    data.push(3);
    data.extend_from_slice(&amount.to_le_bytes());
    let ix = Instruction {
        program_id: TOKEN_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*source.key, false),
            AccountMeta::new(*destination.key, false),
            AccountMeta::new_readonly(*authority.key, true),
        ],
        data,
    };
    let infos = [
        source.clone(),
        destination.clone(),
        authority.clone(),
        token_program.clone(),
    ];
    if let Some(seeds) = signer_seeds {
        invoke_signed(&ix, &infos, &[seeds])
    } else {
        invoke(&ix, &infos)
    }
}

fn load_custody(
    program_id: &Pubkey,
    market: &AccountInfo,
    custody: &AccountInfo,
) -> Result<hybrid_state::CustodyState, ProgramError> {
    if market.owner != program_id || custody.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let (expected, _) =
        Pubkey::find_program_address(&[b"custody", market.key.as_ref()], program_id);
    if *custody.key != expected {
        return Err(ProgramError::InvalidSeeds);
    }
    let data = custody.try_borrow_data()?;
    let state = hybrid_state::CustodyState::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != market.key.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

fn load_maker_balance(
    program_id: &Pubkey,
    market: &AccountInfo,
    balance: &AccountInfo,
    maker: &AccountInfo,
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if balance.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let (expected, _) = Pubkey::find_program_address(
        &[b"maker-balance", market.key.as_ref(), maker.key.as_ref()],
        program_id,
    );
    if *balance.key != expected {
        return Err(ProgramError::InvalidSeeds);
    }
    let data = balance.try_borrow_data()?;
    let state = hybrid_state::MakerBalance::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != market.key.to_bytes() || state.owner != maker.key.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

fn load_maker_balance_for_owner(
    program_id: &Pubkey,
    market: &AccountInfo,
    balance: &AccountInfo,
    owner: [u8; 32],
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if balance.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let owner_key = Pubkey::new_from_array(owner);
    let (expected, _) = Pubkey::find_program_address(
        &[b"maker-balance", market.key.as_ref(), owner_key.as_ref()],
        program_id,
    );
    if *balance.key != expected {
        return Err(ProgramError::InvalidSeeds);
    }
    let data = balance.try_borrow_data()?;
    let state = hybrid_state::MakerBalance::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != market.key.to_bytes() || state.owner != owner {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(state)
}

// Discover an owner only from decoded program-owned state. The canonical
// market/owner PDA is still independently derived and checked; this does
// not trust the stored bump or accept arbitrary program-owned accounts.
fn load_maker_balance_checked(
    program_id: &Pubkey,
    market: &AccountInfo,
    balance: &AccountInfo,
) -> Result<hybrid_state::MakerBalance, ProgramError> {
    if balance.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    let data = balance.try_borrow_data()?;
    let state = hybrid_state::MakerBalance::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.market != market.key.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    let owner_key = Pubkey::new_from_array(state.owner);
    let (expected, _) = Pubkey::find_program_address(
        &[b"maker-balance", market.key.as_ref(), owner_key.as_ref()],
        program_id,
    );
    if *balance.key != expected {
        return Err(ProgramError::InvalidSeeds);
    }
    Ok(state)
}

fn store_maker_balance(
    account: &AccountInfo,
    balance: &hybrid_state::MakerBalance,
) -> ProgramResult {
    let mut data = account.try_borrow_mut_data()?;
    balance
        .encode_into(&mut data)
        .map_err(|_| ProgramError::InvalidAccountData)
}

fn store_custody(account: &AccountInfo, custody: &hybrid_state::CustodyState) -> ProgramResult {
    let mut data = account.try_borrow_mut_data()?;
    custody
        .encode_into(&mut data)
        .map_err(|_| ProgramError::InvalidAccountData)
}

#[inline(never)]
fn process_state_backed_match(accounts: &[AccountInfo]) -> ProgramResult {
    if accounts.len() != 3 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }

    let market_data = accounts[0]
        .try_borrow_data()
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

#[inline(never)]
fn decode_and_push_ask_page(
    account: &AccountInfo,
    pages: &mut Vec<hybrid_state::AskPage>,
) -> ProgramResult {
    let data = account
        .try_borrow_data()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    pages.push(hybrid_state::AskPage::default());
    hybrid_state::AskPage::decode_into(&data, pages.last_mut().unwrap())
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(())
}

#[inline(never)]
fn decode_and_push_boundary_page(
    account: &AccountInfo,
    pages: &mut Vec<hybrid_state::BoundaryPage>,
) -> ProgramResult {
    let data = account
        .try_borrow_data()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    let page = hybrid_state::BoundaryPage::decode_from(&data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    pages.push(page);
    Ok(())
}

#[inline(never)]
fn process_multipage_state_backed_match(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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
    if accounts.iter().any(|account| account.owner != program_id) {
        return Err(ProgramError::IncorrectProgramId);
    }

    let market_data = accounts[0]
        .try_borrow_data()
        .map_err(|_| ProgramError::AccountBorrowFailed)?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let market_key = accounts[0].key;
    for (index, account) in accounts[1..1 + ask_page_count].iter().enumerate() {
        let index_bytes = (index as u32).to_le_bytes();
        let (expected, _) = Pubkey::find_program_address(
            &[b"ask-page", market_key.as_ref(), &index_bytes],
            program_id,
        );
        if *account.key != expected {
            return Err(ProgramError::InvalidSeeds);
        }
    }

    let boundary_start = 1 + ask_page_count;
    for (index, account) in accounts[boundary_start..].iter().enumerate() {
        let index_bytes = (index as u32).to_le_bytes();
        let (expected, _) = Pubkey::find_program_address(
            &[b"boundary-page", market_key.as_ref(), &index_bytes],
            program_id,
        );
        if *account.key != expected {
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

fn validate_owner_page_bytes(data: &[u8], asks: &hybrid_state::AskPage) -> ProgramResult {
    validate_owner_page_header(data, asks.len(), &asks.reserved)
}

fn validate_bid_owner_page_bytes(data: &[u8], bids: &hybrid_state::BidPage) -> ProgramResult {
    validate_owner_page_header(data, bids.len(), &bids.reserved)
}

fn owner_tag(key: &Pubkey) -> [u8; 16] {
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&key.as_ref()[..16]);
    tag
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

#[inline(never)]
fn load_active_ask_page(account: &AccountInfo) -> Result<Box<hybrid_state::AskPage>, ProgramError> {
    let data = account.try_borrow_data()?;
    let mut page = Box::new(hybrid_state::AskPage::default());
    hybrid_state::AskPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

#[inline(never)]
fn load_active_bid_page(account: &AccountInfo) -> Result<Box<hybrid_state::BidPage>, ProgramError> {
    let data = account.try_borrow_data()?;
    let mut page = Box::new(hybrid_state::BidPage::default());
    hybrid_state::BidPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

#[inline(never)]
fn process_active_order(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    process_active_order_impl(program_id, accounts, data, false)
}

// Internal compact placement/cancellation candidate, deliberately not dispatched.
#[allow(dead_code)]
fn process_active_order_compact(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    process_active_order_impl(program_id, accounts, data, true)
}

#[inline(never)]
fn process_active_order_impl(
    program_id: &Pubkey,
    all_accounts: &[AccountInfo],
    data: &[u8],
    compact: bool,
) -> ProgramResult {
    let accounts = if compact {
        match data.first() {
            Some(6) if all_accounts.len() == 7 => &all_accounts[..5],
            Some(7) if all_accounts.len() == 5 => all_accounts,
            _ => return Err(ProgramError::InvalidInstructionData),
        }
    } else {
        all_accounts
    };
    if accounts.len() != 4 && accounts.len() != 5 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let maker_index = accounts.len() - 1;
    if !accounts[maker_index].is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| account.owner != program_id)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| !account.is_writable)
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let index_bytes = 0u32.to_le_bytes();
    let (expected_ask, _) = Pubkey::find_program_address(
        &[b"ask-page", accounts[0].key.as_ref(), &index_bytes],
        program_id,
    );
    if *accounts[1].key != expected_ask {
        return Err(ProgramError::InvalidSeeds);
    }

    let market_data = accounts[0].try_borrow_data()?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let page = if compact {
        let mut page = Box::new(hybrid_state::AskPage::default());
        hybrid_state::AskPage::decode_compact_into(&accounts[1].try_borrow_data()?, &mut page)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        page
    } else {
        load_active_ask_page(&accounts[1])?
    };
    let links = page.links();
    if links.page_index != 0 || links.prev_page.is_some() || links.next_page.is_some() {
        return Err(ProgramError::InvalidAccountData);
    }

    let owner_data = accounts[2].try_borrow_data()?;
    let owner_page_uninitialized = market.reserved2 == [0; 32]
        && market.ask_count == 0
        && owner_data.iter().all(|byte| *byte == 0);
    if compact {
        hybrid_state::compact_book_capacity(accounts[1].data_len(), owner_data.len())
            .map_err(|_| ProgramError::InvalidAccountData)?;
    } else if !owner_page_uninitialized {
        validate_owner_page_bytes(&owner_data, &page)?;
    }
    drop(owner_data);
    if compact {
        for (i, account) in accounts.iter().enumerate() {
            if accounts[i + 1..]
                .iter()
                .any(|other| account.key == other.key)
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        compact_book_resize::authenticate_head(
            program_id,
            &accounts[0],
            &accounts[1],
            &accounts[2],
            0,
        )?;
    }

    if market.ask_count as usize != page.len() {
        return Err(ProgramError::InvalidAccountData);
    }
    let sidecar_key = accounts[2].key.to_bytes();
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
            if compact {
                compact_book_resize::grow_for_insert(program_id, all_accounts, 0)?;
            }

            {
                let mut ask_data = accounts[1].try_borrow_mut_data()?;
                insert_slot(&mut ask_data, index, old_len, hybrid_state::ASK_ENTRY_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::ASK_ENTRY_BYTES;
                ask_data[start..start + 16].copy_from_slice(&entry.price_x64.to_le_bytes());
                ask_data[start + 16..start + 32]
                    .copy_from_slice(&entry.sqrt_price_x64.to_le_bytes());
                ask_data[start + 32..start + 40].copy_from_slice(&entry.base_qty.to_le_bytes());
                ask_data[start + 40..start + 48].copy_from_slice(&entry.sequence.to_le_bytes());
            }
            {
                let mut owners = accounts[2].try_borrow_mut_data()?;
                if owner_page_uninitialized {
                    owners[2..16].copy_from_slice(&page.reserved);
                }
                insert_slot(&mut owners, index, old_len, hybrid_state::ASK_OWNER_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::ASK_OWNER_BYTES;
                owners[start..start + hybrid_state::ASK_OWNER_BYTES]
                    .copy_from_slice(accounts[maker_index].key.as_ref());
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut_data()?;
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
                    .try_borrow_data()
                    .map_err(|_| ProgramError::AccountBorrowFailed)?;
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::ASK_OWNER_BYTES;
                if owners[start..start + hybrid_state::ASK_OWNER_BYTES]
                    != accounts[maker_index].key.to_bytes()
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
                let mut ask_data = accounts[1].try_borrow_mut_data()?;
                remove_slot(&mut ask_data, index, old_len, hybrid_state::ASK_ENTRY_BYTES);
            }
            {
                let mut owners = accounts[2].try_borrow_mut_data()?;
                remove_slot(&mut owners, index, old_len, hybrid_state::ASK_OWNER_BYTES);
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut_data()?;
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

#[inline(never)]
fn process_active_bid_order(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    process_active_bid_order_impl(program_id, accounts, data, false)
}

// Internal compact placement/cancellation candidate, deliberately not dispatched.
#[allow(dead_code)]
fn process_active_bid_order_compact(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    process_active_bid_order_impl(program_id, accounts, data, true)
}

#[inline(never)]
fn process_active_bid_order_impl(
    program_id: &Pubkey,
    all_accounts: &[AccountInfo],
    data: &[u8],
    compact: bool,
) -> ProgramResult {
    let accounts = if compact {
        match data.first() {
            Some(8) if all_accounts.len() == 7 => &all_accounts[..5],
            Some(9) if all_accounts.len() == 5 => all_accounts,
            _ => return Err(ProgramError::InvalidInstructionData),
        }
    } else {
        all_accounts
    };
    if accounts.len() != 4 && accounts.len() != 5 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let maker_index = accounts.len() - 1;
    if !accounts[maker_index].is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| account.owner != program_id)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    if accounts[..maker_index]
        .iter()
        .any(|account| !account.is_writable)
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let index_bytes = 0u32.to_le_bytes();
    let (expected_bid, _) = Pubkey::find_program_address(
        &[b"bid-page", accounts[0].key.as_ref(), &index_bytes],
        program_id,
    );
    if *accounts[1].key != expected_bid {
        return Err(ProgramError::InvalidSeeds);
    }

    let market_data = accounts[0].try_borrow_data()?;
    let market = hybrid_state::MarketHeader::decode_from(&market_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    drop(market_data);

    let page = if compact {
        let mut page = Box::new(hybrid_state::BidPage::default());
        hybrid_state::BidPage::decode_compact_into(&accounts[1].try_borrow_data()?, &mut page)
            .map_err(|_| ProgramError::InvalidAccountData)?;
        page
    } else {
        load_active_bid_page(&accounts[1])?
    };
    let links = page.links();
    if links.page_index != 0 || links.prev_page.is_some() || links.next_page.is_some() {
        return Err(ProgramError::InvalidAccountData);
    }

    let bid_count = market.bid_count();
    let expected_tag = market.bid_owner_tag();
    let supplied_tag = owner_tag(accounts[2].key);
    let owner_data = accounts[2].try_borrow_data()?;
    let owner_page_uninitialized = expected_tag == [0; 16]
        && bid_count == 0
        && owner_data.len() == hybrid_state::BID_OWNER_PAGE_BYTES
        && owner_data.iter().all(|byte| *byte == 0);
    if compact {
        hybrid_state::compact_book_capacity(accounts[1].data_len(), owner_data.len())
            .map_err(|_| ProgramError::InvalidAccountData)?;
    } else if !owner_page_uninitialized {
        validate_bid_owner_page_bytes(&owner_data, &page)?;
    }
    drop(owner_data);
    if compact {
        for (i, account) in accounts.iter().enumerate() {
            if accounts[i + 1..]
                .iter()
                .any(|other| account.key == other.key)
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        compact_book_resize::authenticate_head(
            program_id,
            &accounts[0],
            &accounts[1],
            &accounts[2],
            1,
        )?;
    }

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
            if compact {
                compact_book_resize::grow_for_insert(program_id, all_accounts, 1)?;
            }

            {
                let mut bid_data = accounts[1].try_borrow_mut_data()?;
                insert_slot(&mut bid_data, index, old_len, hybrid_state::BID_ENTRY_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::BID_ENTRY_BYTES;
                bid_data[start..start + 16].copy_from_slice(&entry.price_x64.to_le_bytes());
                bid_data[start + 16..start + 32]
                    .copy_from_slice(&entry.sqrt_price_x64.to_le_bytes());
                bid_data[start + 32..start + 40].copy_from_slice(&entry.base_qty.to_le_bytes());
                bid_data[start + 40..start + 48].copy_from_slice(&entry.sequence.to_le_bytes());
            }
            {
                let mut owners = accounts[2].try_borrow_mut_data()?;
                if owner_page_uninitialized {
                    owners[2..16].copy_from_slice(&page.reserved);
                }
                insert_slot(&mut owners, index, old_len, hybrid_state::BID_OWNER_BYTES);
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::BID_OWNER_BYTES;
                owners[start..start + hybrid_state::BID_OWNER_BYTES]
                    .copy_from_slice(accounts[maker_index].key.as_ref());
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut_data()?;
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
                let owners = accounts[2].try_borrow_data()?;
                let start = hybrid_state::PAGE_HEADER_BYTES + index * hybrid_state::BID_OWNER_BYTES;
                if owners[start..start + hybrid_state::BID_OWNER_BYTES]
                    != accounts[maker_index].key.to_bytes()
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
                let mut bid_data = accounts[1].try_borrow_mut_data()?;
                remove_slot(&mut bid_data, index, old_len, hybrid_state::BID_ENTRY_BYTES);
            }
            {
                let mut owners = accounts[2].try_borrow_mut_data()?;
                remove_slot(&mut owners, index, old_len, hybrid_state::BID_OWNER_BYTES);
            }
            {
                let mut market_bytes = accounts[0].try_borrow_mut_data()?;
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

#[inline(never)]
fn process_state_backed_plan(accounts: &[AccountInfo]) -> ProgramResult {
    if accounts.len() != 3 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }

    let market_data = accounts[0].try_borrow_data()?;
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

#[inline(never)]
fn process_init_custody(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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

    if market.owner != program_id || *token_program.key != TOKEN_PROGRAM_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    if !market.is_signer || !market.is_writable {
        return Err(ProgramError::MissingRequiredSignature);
    }
    let mut market_header = hybrid_state::MarketHeader::decode_from(&market.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if market_header.ask_count != 0
        || market_header.bid_count() != 0
        || market_header.collateralized_active()
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let (expected_custody, custody_bump) =
        Pubkey::find_program_address(&[b"custody", market.key.as_ref()], program_id);
    if *custody.key != expected_custody {
        return Err(ProgramError::InvalidSeeds);
    }
    let (vault_authority, _) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);

    let base_decimals = mint_decimals(base_mint)?;
    let quote_decimals = mint_decimals(quote_mint)?;
    if base_decimals != data[1] || quote_decimals != data[2] || base_mint.key == quote_mint.key {
        return Err(ProgramError::InvalidInstructionData);
    }

    let (base_vault_mint, base_vault_owner) = token_account_fields(base_vault)?;
    let (quote_vault_mint, quote_vault_owner) = token_account_fields(quote_vault)?;
    if base_vault_mint != base_mint.key.to_bytes()
        || quote_vault_mint != quote_mint.key.to_bytes()
        || base_vault_owner != vault_authority.to_bytes()
        || quote_vault_owner != vault_authority.to_bytes()
        || base_vault.key == quote_vault.key
    {
        return Err(ProgramError::InvalidAccountData);
    }

    create_program_pda(
        program_id,
        payer,
        custody,
        system_program,
        &[b"custody", market.key.as_ref()],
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
        market: market.key.to_bytes(),
        base_mint: base_mint.key.to_bytes(),
        quote_mint: quote_mint.key.to_bytes(),
        base_vault: base_vault.key.to_bytes(),
        quote_vault: quote_vault.key.to_bytes(),
        total_base: 0,
        total_quote: 0,
    };
    store_custody(custody, &state)?;
    market_header.enable_collateralized_active();
    let mut market_data = market.try_borrow_mut_data()?;
    market_header
        .encode_into(&mut market_data)
        .map_err(|_| ProgramError::InvalidAccountData)
}

#[inline(never)]
fn process_init_maker_balance(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    if accounts.len() != 6 {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let market = &accounts[0];
    let custody = &accounts[1];
    let balance = &accounts[2];
    let maker = &accounts[3];
    let payer = &accounts[4];
    let system_program = &accounts[5];
    if !maker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    load_custody(program_id, market, custody)?;

    let (expected, bump) = Pubkey::find_program_address(
        &[b"maker-balance", market.key.as_ref(), maker.key.as_ref()],
        program_id,
    );
    if *balance.key != expected {
        return Err(ProgramError::InvalidSeeds);
    }
    create_program_pda(
        program_id,
        payer,
        balance,
        system_program,
        &[b"maker-balance", market.key.as_ref(), maker.key.as_ref()],
        bump,
        hybrid_state::MAKER_BALANCE_BYTES,
    )?;
    let state = hybrid_state::MakerBalance::new(bump, market.key.to_bytes(), maker.key.to_bytes());
    store_maker_balance(balance, &state)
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

#[inline(never)]
fn process_deposit(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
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
    if !maker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    let mut custody = load_custody(program_id, market, custody_account)?;
    let mut balance = load_maker_balance(program_id, market, balance_account, maker)?;
    let (source_mint, source_owner) = token_account_fields(source)?;
    if source_owner != maker.key.to_bytes() {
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
    if mint.key.to_bytes() != expected_mint
        || vault.key.to_bytes() != expected_vault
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

#[inline(never)]
fn process_withdraw(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    cu_marker("M86CU withdraw entry");
    cu_marker("M86CU withdraw calibration");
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
    if !maker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    cu_marker("M86CU withdraw input");
    #[cfg(not(feature = "cu-cached-pda"))]
    let mut custody = load_custody(program_id, market, custody_account)?;
    #[cfg(feature = "cu-cached-pda")]
    let mut custody = withdraw_cached_pda::load_custody(program_id, market, custody_account)?;
    cu_marker("M86CU withdraw custody");
    #[cfg(not(feature = "cu-cached-pda"))]
    let mut balance = load_maker_balance(program_id, market, balance_account, maker)?;
    #[cfg(feature = "cu-cached-pda")]
    let mut balance = withdraw_cached_pda::load_maker(program_id, market, balance_account, maker)?;
    cu_marker("M86CU withdraw maker");
    let (destination_mint, destination_owner) = token_account_fields(destination)?;
    if destination_owner != maker.key.to_bytes() {
        return Err(ProgramError::InvalidAccountData);
    }
    cu_marker("M86CU withdraw destination");
    let (expected_authority, authority_bump) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
    if *vault_authority.key != expected_authority {
        return Err(ProgramError::InvalidSeeds);
    }

    cu_marker("M86CU withdraw authority");
    let (expected_mint, expected_vault, decimals) = if asset == 0 {
        (custody.base_mint, custody.base_vault, custody.base_decimals)
    } else {
        (
            custody.quote_mint,
            custody.quote_vault,
            custody.quote_decimals,
        )
    };
    if mint.key.to_bytes() != expected_mint
        || vault.key.to_bytes() != expected_vault
        || destination_mint != expected_mint
    {
        return Err(ProgramError::InvalidAccountData);
    }

    cu_marker("M86CU withdraw asset");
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

    cu_marker("M86CU withdraw arithmetic");
    let bump = [authority_bump];
    let seeds: &[&[u8]] = &[b"vault-authority", market.key.as_ref(), &bump];
    #[cfg(feature = "cu-classic-cpi")]
    use research_classic_transfer::transfer as withdrawal_transfer;
    #[cfg(not(feature = "cu-classic-cpi"))]
    use transfer_checked as withdrawal_transfer;
    withdrawal_transfer(
        vault,
        mint,
        destination,
        vault_authority,
        token_program,
        (amount, decimals),
        Some(seeds),
    )?;
    cu_marker("M86CU withdraw spl");
    #[cfg(not(feature = "cu-inplace-withdraw"))]
    {
        store_maker_balance(balance_account, &balance)?;
        cu_marker("M86CU withdraw maker_store");
        store_custody(custody_account, &custody)?;
    }
    #[cfg(feature = "cu-inplace-withdraw")]
    {
        let (free, total) = if asset == 0 {
            (balance.free_base, custody.total_base)
        } else {
            (balance.free_quote, custody.total_quote)
        };
        let mut maker_data = balance_account.try_borrow_mut_data()?;
        let mut custody_data = custody_account.try_borrow_mut_data()?;
        hybrid_state::withdrawal_fields::store_withdrawal_fields(
            &mut maker_data,
            &mut custody_data,
            asset,
            free,
            total,
        )
        .map_err(|_| ProgramError::InvalidAccountData)?;
        cu_marker("M86CU withdraw maker_store");
    }
    cu_marker("M86CU withdraw custody_store");
    Ok(())
}

const MAX_SWAP_MAKER_ACCOUNTS: usize = 8;
#[inline(never)]
fn load_owner_page_box(
    account: &AccountInfo,
) -> Result<Box<hybrid_state::AskOwnerPage>, ProgramError> {
    let data = account.try_borrow_data()?;
    let mut page = Box::new(hybrid_state::AskOwnerPage::default());
    hybrid_state::AskOwnerPage::decode_into(&data, &mut page)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    Ok(page)
}

#[inline(never)]
fn plan_active_buy(
    opcode: u8,
    sqrt_price_x64: u128,
    asks: &[hybrid_engine::LimitAsk],
    amount: u64,
    limit: u64,
) -> Result<Box<hybrid_engine::ActiveOnlyBuyPlan>, ProgramError> {
    let plan = if opcode == 15 {
        let plan = hybrid_engine::plan_buy_active_exact_in(sqrt_price_x64, asks, amount)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        if plan.amount_in != amount || plan.amount_out < limit {
            return Err(ProgramError::InsufficientFunds);
        }
        plan
    } else {
        let plan = hybrid_engine::plan_buy_active_exact_out(sqrt_price_x64, asks, amount)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        if plan.amount_out != amount || plan.amount_in > limit {
            return Err(ProgramError::InsufficientFunds);
        }
        plan
    };
    if plan.fill_count == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    Ok(Box::new(plan))
}

fn process_buy_swap(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    if data.len() != 17 || !matches!(data[0], 15 | 16) || accounts.len() < 12 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let mut mapped = Vec::with_capacity(accounts.len());
    mapped.extend(
        [0, 1, 4, 5, 6, 7, 8, 9, 10, 2, 3]
            .iter()
            .map(|&i| accounts[i].clone()),
    );
    mapped.extend(accounts[11..].iter().cloned());
    let mut instruction = [0u8; 18];
    instruction[0] = data[0] + 8;
    instruction[1] = 1;
    instruction[2..].copy_from_slice(&data[1..]);
    multipage_buy::process_multipage_buy(program_id, &mapped, &instruction)
}

/// Exact-in (17): base input and minimum quote output.
/// Exact-out (18): quote output and maximum base input.
/// Both use the same bounded account prefix as the buy execution path:
/// market, custody, bid page, bid-owner page, taker, taker-base,
/// taker-quote, base vault, quote vault, authority, token program,
/// then the maker-balance PDAs for the resting bids touched.
#[inline(never)]
fn plan_active_sell(
    opcode: u8,
    sqrt_price_x64: u128,
    bids: &[hybrid_engine::LimitAsk],
    amount: u64,
    limit: u64,
) -> Result<Box<hybrid_engine::ActiveOnlySellPlan>, ProgramError> {
    let plan = if opcode == 17 {
        let plan = hybrid_engine::plan_sell_active_exact_in(sqrt_price_x64, bids, amount)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        if plan.amount_in != amount || plan.amount_out < limit {
            return Err(ProgramError::InsufficientFunds);
        }
        plan
    } else {
        let plan = hybrid_engine::plan_sell_active_exact_out(sqrt_price_x64, bids, amount)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        if plan.amount_out < amount || plan.amount_in > limit {
            return Err(ProgramError::InsufficientFunds);
        }
        plan
    };
    if plan.fill_count == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    Ok(Box::new(plan))
}

#[inline(never)]
fn process_sell_swap(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    if data.len() != 17 || !matches!(data[0], 17 | 18) || accounts.len() < 12 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let mut mapped = Vec::with_capacity(accounts.len());
    mapped.extend(
        [0, 1, 4, 5, 6, 7, 8, 9, 10, 2, 3]
            .iter()
            .map(|&i| accounts[i].clone()),
    );
    mapped.extend(accounts[11..].iter().cloned());
    let mut instruction = [0u8; 18];
    instruction[0] = data[0] + 8;
    instruction[1] = 1;
    instruction[2..].copy_from_slice(&data[1..]);
    multipage_sell::process_multipage_sell(program_id, &mapped, &instruction)
}

#[inline(never)]
fn process_init_passive_pool(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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
    if market.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }
    load_custody(program_id, market, custody)?;
    let mut market_state = hybrid_state::MarketHeader::decode_from(&market.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market.is_writable || !market_state.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let (expected, bump) =
        Pubkey::find_program_address(&[b"passive-pool", market.key.as_ref()], program_id);
    if *pool_account.key != expected {
        return Err(ProgramError::InvalidSeeds);
    }
    create_program_pda(
        program_id,
        payer,
        pool_account,
        system_program,
        &[b"passive-pool", market.key.as_ref()],
        bump,
        hybrid_state::passive::PASSIVE_POOL_BYTES,
    )?;
    let state = hybrid_state::passive::PoolAccount {
        bump,
        market: market.key.to_bytes(),
        pool: hybrid_state::passive::PassivePool::default(),
    };
    state
        .encode_into(&mut pool_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    market_state.flags |= MARKET_FLAG_AGGREGATE_GUARD;
    market_state
        .encode_into(&mut market.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

/// Read the SPL Token amount only after the token-account owner and
/// initialized state have been checked.
fn checked_token_amount(account: &AccountInfo) -> Result<u64, ProgramError> {
    token_account_fields(account)?;
    let data = account.try_borrow_data()?;
    Ok(u64::from_le_bytes(
        data[64..72]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
    ))
}

fn check_passive_vault_coverage(
    custody: &hybrid_state::CustodyState,
    pool: &hybrid_state::passive::PassivePool,
    base_vault: &AccountInfo,
    quote_vault: &AccountInfo,
) -> ProgramResult {
    pool.verify_vault_coverage(
        custody.total_base,
        custody.total_quote,
        checked_token_amount(base_vault)?,
        checked_token_amount(quote_vault)?,
    )
    .map_err(|_| ProgramError::InsufficientFunds)
}

/// Create a position PDA and transfer the owner's base and quote principal
/// into the existing SPL Token vaults. The owner can later redeem the
/// original principal. Passive trading and fee distribution remain disabled.
/// Instruction: 20 | nonce:u64 | lower:u128 | upper:u128 | liquidity:u128
///                | base:u64 | quote:u64. Exactly 73 bytes.
#[inline(never)]
fn process_open_passive_position(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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
    if !lp.is_signer || !lp.is_writable {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if pool_account.owner != program_id || !pool_account.is_writable {
        return Err(ProgramError::IncorrectProgramId);
    }
    let custody = load_custody(program_id, market, custody_account)?;
    let mut pool =
        hybrid_state::passive::PoolAccount::decode_from(&pool_account.try_borrow_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    let (expected_pool, pool_bump) =
        Pubkey::find_program_address(&[b"passive-pool", market.key.as_ref()], program_id);
    if *pool_account.key != expected_pool
        || pool.market != market.key.to_bytes()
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
        owner: lp.key.to_bytes(),
        lower_sqrt_price_x64: u128_field(9)?,
        upper_sqrt_price_x64: u128_field(25)?,
        liquidity: u128_field(41)?,
        base_principal: u64_field(57)?,
        quote_principal: u64_field(65)?,
    };
    position
        .validate()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let market_state = hybrid_state::MarketHeader::decode_from(&market.try_borrow_data()?)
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
            market.key.as_ref(),
            lp.key.as_ref(),
            &nonce_bytes,
        ],
        program_id,
    );
    if *position_account.key != expected_position {
        return Err(ProgramError::InvalidSeeds);
    }
    let (expected_authority, _) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
    if *base_vault.key != Pubkey::new_from_array(custody.base_vault)
        || *quote_vault.key != Pubkey::new_from_array(custody.quote_vault)
        || *base_mint.key != Pubkey::new_from_array(custody.base_mint)
        || *quote_mint.key != Pubkey::new_from_array(custody.quote_mint)
        || *token_program.key != TOKEN_PROGRAM_ID
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // Reject account aliasing before token CPIs. A source cannot also be
    // a reserve vault or the other source.
    if source_base.key == source_quote.key
        || source_base.key == base_vault.key
        || source_base.key == quote_vault.key
        || source_quote.key == base_vault.key
        || source_quote.key == quote_vault.key
        || base_vault.key == quote_vault.key
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let (source_base_mint, source_base_owner) = token_account_fields(source_base)?;
    let (source_quote_mint, source_quote_owner) = token_account_fields(source_quote)?;
    let (vault_base_mint, vault_base_owner) = token_account_fields(base_vault)?;
    let (vault_quote_mint, vault_quote_owner) = token_account_fields(quote_vault)?;
    if source_base_owner != lp.key.to_bytes()
        || source_quote_owner != lp.key.to_bytes()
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
    create_program_pda(
        program_id,
        lp,
        position_account,
        system_program,
        &[
            b"passive-position",
            market.key.as_ref(),
            lp.key.as_ref(),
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
        market: market.key.to_bytes(),
        nonce,
        position,
    };
    state
        .encode_into(&mut position_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    pool.encode_into(&mut pool_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)
}

#[inline(never)]
fn process_close_passive_position(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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

    if !lp.is_signer || !lp.is_writable {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if pool_account.owner != program_id
        || position_account.owner != program_id
        || !pool_account.is_writable
        || !position_account.is_writable
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    let custody = load_custody(program_id, market, custody_account)?;
    let mut pool =
        hybrid_state::passive::PoolAccount::decode_from(&pool_account.try_borrow_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;
    let mut state =
        hybrid_state::passive::PositionAccount::decode_from(&position_account.try_borrow_data()?)
            .map_err(|_| ProgramError::InvalidAccountData)?;

    let (expected_pool, pool_bump) =
        Pubkey::find_program_address(&[b"passive-pool", market.key.as_ref()], program_id);
    let nonce_bytes: [u8; 8] = data[1..9]
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let (expected_position, position_bump) = Pubkey::find_program_address(
        &[
            b"passive-position",
            market.key.as_ref(),
            lp.key.as_ref(),
            &nonce_bytes,
        ],
        program_id,
    );
    if *pool_account.key != expected_pool
        || *position_account.key != expected_position
        || pool.bump != pool_bump
        || state.bump != position_bump
        || state.nonce != u64::from_le_bytes(nonce_bytes)
        || pool.market != market.key.to_bytes()
        || state.market != market.key.to_bytes()
        || state.position.owner != lp.key.to_bytes()
    {
        return Err(ProgramError::InvalidSeeds);
    }
    let (expected_authority, authority_bump) =
        Pubkey::find_program_address(&[b"vault-authority", market.key.as_ref()], program_id);
    if *vault_authority.key != expected_authority
        || *base_vault.key != Pubkey::new_from_array(custody.base_vault)
        || *quote_vault.key != Pubkey::new_from_array(custody.quote_vault)
        || *base_mint.key != Pubkey::new_from_array(custody.base_mint)
        || *quote_mint.key != Pubkey::new_from_array(custody.quote_mint)
        || *token_program.key != TOKEN_PROGRAM_ID
    {
        return Err(ProgramError::InvalidAccountData);
    }
    // A withdrawal destination cannot be a reserve vault. Token-account
    // aliases must never be used to satisfy two different claims.
    if dest_base.key == dest_quote.key
        || dest_base.key == base_vault.key
        || dest_base.key == quote_vault.key
        || dest_quote.key == base_vault.key
        || dest_quote.key == quote_vault.key
        || base_vault.key == quote_vault.key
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
        || dest_base_owner != lp.key.to_bytes()
        || dest_quote_owner != lp.key.to_bytes()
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
    let seeds: &[&[u8]] = &[b"vault-authority", market.key.as_ref(), &bump];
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
    pool.encode_into(&mut pool_account.try_borrow_mut_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if state.position.liquidity != 0 {
        return state
            .encode_into(&mut position_account.try_borrow_mut_data()?)
            .map_err(|_| ProgramError::InvalidAccountData);
    }
    // Retain the rent-exempt, program-owned PDA as a permanent tombstone.
    // The zeroed data cannot decode and create_program_pda cannot recreate
    // an existing program-owned account, even with the same owner and nonce.
    position_account.try_borrow_mut_data()?.fill(0);
    Ok(())
}
