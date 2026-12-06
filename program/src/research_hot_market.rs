//! Shared integrated-market processor. Isolated Pinocchio builds remain research-only.
//! The default candidate uses the standard Solana AccountInfo/CPI backend.
#[cfg(not(any(
    feature = "cu-pinocchio-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
)))]
use super::integrated_dispatch::AccountAccess;
#[cfg(not(any(
    feature = "cu-pinocchio-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
)))]
use super::TOKEN_PROGRAM_ID as TOKEN_ID;
#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
use hybrid_state::hot_market_probe::HotLazyMarket;
#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
use hybrid_state::hot_market_probe::HotPassiveMarket;
use hybrid_state::{hot_market_probe::HotMarket, StateError};
#[cfg(any(
    feature = "cu-pinocchio-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
))]
use pinocchio::{
    account::AccountView,
    address::Address,
    cpi::{Seed, Signer},
    error::ProgramError,
    ProgramResult,
};
#[cfg(all(
    any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    any(
        feature = "cu-hot-compact-cpi",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )
))]
use pinocchio_token::instructions::Transfer;
#[cfg(any(
    feature = "cu-pinocchio-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
))]
use pinocchio_token::instructions::TransferChecked;
#[cfg(any(
    feature = "cu-pinocchio-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
))]
use pinocchio_token::ID as TOKEN_ID;
#[cfg(not(any(
    feature = "cu-pinocchio-probe",
    all(
        feature = "native-integrated",
        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
    )
)))]
use solana_program::{
    account_info::AccountInfo as AccountView, entrypoint::ProgramResult,
    program_error::ProgramError, pubkey::Pubkey as Address,
};
use solana_program::{pubkey::Pubkey, rent::Rent, sysvar::Sysvar};

fn map_state(e: StateError) -> ProgramError {
    match e {
        StateError::InvalidOwner => ProgramError::InvalidSeeds,
        StateError::Unauthorized => ProgramError::InsufficientFunds,
        _ => ProgramError::InvalidAccountData,
    }
}

// Keep the existing two-seat cap unless the dedicated research build
// explicitly enables the eight-seat layout-6 experiment. Layout 5
// remains capped at two in every build.
fn passive_seat_cap() -> u8 {
    if cfg!(any(
        any(
            feature = "cu-hot-passive-eight",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ))
    )) {
        8
    } else {
        2
    }
}
fn initialize(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, base_mint, quote_mint, base, quote, authority, token] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    // A two-seat diagnostic cap bounds scratch allocations in the SBF
    // bump allocator. Wider native layouts are not on-chain enabled.
    let lazy = cfg!(any(
        any(
            feature = "cu-hot-lazy",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ))
    )) && matches!(data, [47, 5, 1 | 2]);
    let passive = cfg!(any(
        any(
            feature = "cu-hot-passive",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ))
    )) && data.len() == 19
        && data[..2] == [47, 6]
        && (1..=passive_seat_cap()).contains(&data[2]);
    if data != [47]
        && data != [47, 1]
        && data != [47, 2]
        && data != [47, 3]
        && data != [47, 4]
        && !lazy
        && !passive
    {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !market.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.is_writable()
        || !market.owned_by(program_id)
        || token.address() != &TOKEN_ID
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let pid = Pubkey::new_from_array(*program_id.as_array());
    let (expected, bump) =
        Pubkey::find_program_address(&[b"vault-authority", market.address().as_array()], &pid);
    if authority.address().as_array() != &expected.to_bytes() {
        return Err(ProgramError::InvalidSeeds);
    }
    let mut decimals = [0; 2];
    for (i, (mint, vault)) in [(base_mint, base), (quote_mint, quote)]
        .into_iter()
        .enumerate()
    {
        if !mint.owned_by(&TOKEN_ID) || !vault.owned_by(&TOKEN_ID) {
            return Err(ProgramError::IncorrectProgramId);
        }
        let m = mint.try_borrow()?;
        let v = vault.try_borrow()?;
        if m.len() != 82
            || m[45] != 1
            || !matches!(&m[0..4], [0, 0, 0, 0] | [1, 0, 0, 0])
            || !matches!(&m[46..50], [0, 0, 0, 0] | [1, 0, 0, 0])
            || v.len() != 165
            || v[..32] != *mint.address().as_array()
            || v[32..64] != *authority.address().as_array()
            || v[64..72] != [0; 8]
            || v[72..76] != [0; 4]
            || v[108] != 1
            || v[109..113] != [0; 4]
            || v[121..129] != [0; 8]
            || v[129..133] != [0; 4]
        {
            return Err(ProgramError::InvalidAccountData);
        }
        decimals[i] = m[44];
    }
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let rent = Rent::get().map_err(|e| ProgramError::from(u64::from(e)))?;
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let rent = Rent::get()?;
    if !rent.is_exempt(market.lamports(), market.data_len()) {
        return Err(ProgramError::InvalidAccountData);
    }
    let keys = [
        *market.address().as_array(),
        *base_mint.address().as_array(),
        *quote_mint.address().as_array(),
        *base.address().as_array(),
        *quote.address().as_array(),
        *authority.address().as_array(),
    ];
    let mut bytes = market.try_borrow_mut()?;
    #[cfg(any(
        any(
            feature = "cu-hot-passive",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ))]
    if passive {
        let sqrt = u128::from_le_bytes(data[3..19].try_into().unwrap());
        return hybrid_state::hot_market_probe::initialize_passive_market(
            &mut bytes,
            usize::from(data[2]),
            keys,
            bump,
            decimals,
            sqrt,
        )
        .map_err(map_state);
    }
    #[cfg(any(
        any(
            feature = "cu-hot-lazy",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ))]
    if lazy {
        return hybrid_state::hot_market_probe::initialize_lazy_market(
            &mut bytes,
            usize::from(data[2]),
            keys,
            bump,
            decimals,
        )
        .map_err(map_state);
    }
    if data == [47, 4] {
        hybrid_state::hot_market_probe::initialize_multi_order(&mut bytes, keys, bump, decimals)
            .map_err(map_state)
    } else if data == [47, 3] {
        hybrid_state::hot_market_probe::initialize_multi_price(&mut bytes, keys, bump, decimals)
            .map_err(map_state)
    } else if data == [47, 2] {
        hybrid_state::hot_market_probe::initialize_two_sided(&mut bytes, keys, bump, decimals)
            .map_err(map_state)
    } else if data.len() == 2 {
        hybrid_state::hot_market_probe::initialize_trading(&mut bytes, keys, bump, decimals)
            .map_err(map_state)
    } else {
        hybrid_state::hot_market_probe::initialize(&mut bytes, keys, bump, decimals)
            .map_err(map_state)
    }
}

fn claim(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, maker] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if data.len() != 3 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id) || !market.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    let index = u16::from_le_bytes([data[1], data[2]]);
    let mut bytes = market.try_borrow_mut()?;
    #[cfg(any(
        any(
            feature = "cu-hot-lazy",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ))]
    if is_lazy_layout(bytes.get(296)) {
        return load_lazy(&mut bytes, market.address())?
            .claim_seat(index, maker.address().as_array())
            .map_err(map_state);
    }
    HotMarket::load(&mut bytes, market.address().as_array())
        .map_err(map_state)?
        .claim_seat(index, maker.address().as_array())
        .map_err(map_state)
}

fn amount(account: &AccountView, mint: &[u8], owner: &[u8]) -> Result<u64, ProgramError> {
    if !account.owned_by(&TOKEN_ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let d = account.try_borrow()?;
    if d.len() != 165 || d[..32] != *mint || d[32..64] != *owner || d[108] != 1 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(u64::from_le_bytes(
        d[64..72]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
    ))
}

// A successful classic SPL Transfer/TransferChecked can change
// token amounts, delegate allowance, and native lamports, but cannot
// change mint, token authority, token program ownership or initialization.
// Only used immediately after a single fixed-program transfer between
// pairwise-distinct accounts that were fully authenticated pre-CPI.
// Both vault balances are still actually read, not inferred.
#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn amount_after_classic_transfer(account: &AccountView) -> Result<u64, ProgramError> {
    if !account.owned_by(&TOKEN_ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let d = account.try_borrow()?;
    if d.len() != 165 || d[108] != 1 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(u64::from_le_bytes(
        d[64..72]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)?,
    ))
}

fn order(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, maker] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id) || !market.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    if !matches!((data[0], data.len()), (6 | 8, 51) | (7 | 9, 19)) {
        return Err(ProgramError::InvalidInstructionData);
    }
    let index = u16::from_le_bytes([data[1], data[2]]);
    let generation = u64::from_le_bytes(data[3..11].try_into().unwrap());
    let n = u64::from_le_bytes(data[11..19].try_into().unwrap());
    let mut bytes = market.try_borrow_mut()?;
    #[cfg(any(
        any(
            feature = "cu-hot-lazy",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ))]
    if is_lazy_layout(bytes.get(296)) {
        let mut m = load_lazy(&mut bytes, market.address())?;
        let bid = matches!(data[0], 8 | 9);
        return if matches!(data[0], 6 | 8) {
            let price = u128::from_le_bytes(data[19..35].try_into().unwrap());
            let sqrt = u128::from_le_bytes(data[35..51].try_into().unwrap());
            m.place(
                bid,
                index,
                generation,
                maker.address().as_array(),
                n,
                price,
                sqrt,
            )
            .map_err(map_state)
        } else {
            m.cancel(bid, index, generation, maker.address().as_array(), n)
                .map_err(map_state)
        };
    }
    let mut m = HotMarket::load(&mut bytes, market.address().as_array()).map_err(map_state)?;
    if matches!(data[0], 6 | 8) {
        let price = u128::from_le_bytes(data[19..35].try_into().unwrap());
        let sqrt = u128::from_le_bytes(data[35..51].try_into().unwrap());
        if data[0] == 6 {
            m.place_ask(
                index,
                generation,
                maker.address().as_array(),
                n,
                price,
                sqrt,
            )
            .map_err(map_state)
        } else {
            m.place_bid(
                index,
                generation,
                maker.address().as_array(),
                n,
                price,
                sqrt,
            )
            .map_err(map_state)
        }
    } else if data[0] == 7 {
        m.cancel_ask(index, generation, maker.address().as_array(), n)
            .map_err(map_state)
    } else {
        m.cancel_bid(index, generation, maker.address().as_array(), n)
            .map_err(map_state)
    }
}

fn trade(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    // The compact ABI is available in the default integrated candidate
    // and explicit compact research builds. Initialization and deposits retain
    // TransferChecked and the exact classic mint validation.
    let (market, taker, base, quote, taker_base, taker_quote, mints, authority, token) =
        match accounts {
            [m, t, b, q, tb, tq, bm, qm, a, p] => (m, t, b, q, tb, tq, Some((bm, qm)), a, p),
            #[cfg(any(
                any(
                    feature = "cu-hot-compact-cpi",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ),
                not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))
            ))]
            [m, t, b, q, tb, tq, a, p] => (m, t, b, q, tb, tq, None, a, p),
            _ => return Err(ProgramError::NotEnoughAccountKeys),
        };
    if data.len() != 17 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !taker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id)
        || token.address() != &TOKEN_ID
        || !market.is_writable()
        || accounts[2..6].iter().any(|a| !a.is_writable())
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let bid = data[0] == 49;
    let fill = u64::from_le_bytes(data[1..9].try_into().unwrap());
    let limit = u64::from_le_bytes(data[9..17].try_into().unwrap());
    let (quote_in, floors, bump, decimals) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut m = HotMarket::load(&mut bytes, market.address().as_array()).map_err(map_state)?;
        if base.address().as_array() != m.vault(0)
            || quote.address().as_array() != m.vault(1)
            || mints.is_some_and(|(bm, qm)| {
                bm.address().as_array() != m.mint(0) || qm.address().as_array() != m.mint(1)
            })
            || authority.address().as_array() != m.authority()
            || (mints.is_none() && !m.is_trading())
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let balances = [
            amount(base, m.mint(0), m.authority())?,
            amount(quote, m.mint(1), m.authority())?,
        ];
        for (a, mint) in [(taker_base, m.mint(0)), (taker_quote, m.mint(1))] {
            if !a.owned_by(&TOKEN_ID) {
                return Err(ProgramError::IncorrectProgramId);
            }
            let b = a.try_borrow()?;
            if b.len() != 165
                || b[..32] != *mint
                || b[32..64] != *taker.address().as_array()
                || b[108] == 0
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let (q, f) = if bid {
            m.execute_bid(fill, limit, balances)
        } else {
            m.execute_ask(fill, limit, balances)
        }
        .map_err(map_state)?;
        (q, f, m.authority_bump(), [m.decimals(0), m.decimals(1)])
    };
    let b = [bump];
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(market.address().as_array().as_slice()),
        Seed::from(b.as_slice()),
    ];
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_array().as_slice(),
        b.as_slice(),
    ];
    if let Some((base_mint, quote_mint)) = mints {
        if bid {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: taker_base,
                mint: base_mint,
                to: base,
                authority: taker,
                amount: fill,
                decimals: decimals[0],
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                taker_base,
                base_mint,
                base,
                taker,
                token,
                (fill, decimals[0]),
                None,
            )?;
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: quote,
                mint: quote_mint,
                to: taker_quote,
                authority,
                amount: quote_in,
                decimals: decimals[1],
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                quote,
                quote_mint,
                taker_quote,
                authority,
                token,
                (quote_in, decimals[1]),
                Some(&seeds),
            )?;
        } else {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: taker_quote,
                mint: quote_mint,
                to: quote,
                authority: taker,
                amount: quote_in,
                decimals: decimals[1],
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                taker_quote,
                quote_mint,
                quote,
                taker,
                token,
                (quote_in, decimals[1]),
                None,
            )?;
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: base,
                mint: base_mint,
                to: taker_base,
                authority,
                amount: fill,
                decimals: decimals[0],
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                base,
                base_mint,
                taker_base,
                authority,
                token,
                (fill, decimals[0]),
                Some(&seeds),
            )?;
        }
    } else {
        // Classic SPL only: immutable mint decimals verified by signed
        // init; exact source/destination mint and owner checks above.
        // No Token-2022, unchecked casts or supplied authority bumps.
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        {
            if bid {
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: taker_base,
                    to: base,
                    authority: taker,
                    amount: fill,
                }
                .invoke()?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(taker_base, base, taker, token, fill, None)?;
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: quote,
                    to: taker_quote,
                    authority,
                    amount: quote_in,
                }
                .invoke_signed(&[Signer::from(&seeds)])?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(
                    quote,
                    taker_quote,
                    authority,
                    token,
                    quote_in,
                    Some(&seeds),
                )?;
            } else {
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: taker_quote,
                    to: quote,
                    authority: taker,
                    amount: quote_in,
                }
                .invoke()?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(taker_quote, quote, taker, token, quote_in, None)?;
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: base,
                    to: taker_base,
                    authority,
                    amount: fill,
                }
                .invoke_signed(&[Signer::from(&seeds)])?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(base, taker_base, authority, token, fill, Some(&seeds))?;
            }
        }
        #[cfg(all(
            not(any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )),
            any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )
        ))]
        return Err(ProgramError::InvalidInstructionData);
    }
    let mut bytes = market.try_borrow_mut()?;
    let m = HotMarket::load(&mut bytes, market.address().as_array()).map_err(map_state)?;
    if amount(base, m.mint(0), m.authority())? < floors[0]
        || amount(quote, m.mint(1), m.authority())? < floors[1]
    {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}

#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn is_lazy_layout(layout: Option<&u8>) -> bool {
    layout == Some(&5)
        || (cfg!(any(
            any(
                feature = "cu-hot-passive",
                all(
                    feature = "native-integrated",
                    any(
                        target_os = "solana",
                        feature = "integrated-pinocchio-candidate"
                    )
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(
                        target_os = "solana",
                        feature = "integrated-pinocchio-candidate"
                    )
                )
            ))
        )) && layout == Some(&6))
}

#[cfg(all(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn load_lazy<'a>(bytes: &'a mut [u8], market: &Address) -> Result<HotLazyMarket<'a>, ProgramError> {
    // Reject wider layouts before any scratch allocation.
    if bytes.len() < 320 || !matches!(&bytes[12..14], [1, 0] | [2, 0]) {
        return Err(ProgramError::InvalidAccountData);
    }
    HotLazyMarket::load(bytes, market.as_array()).map_err(map_state)
}

#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
enum Integrated<'a> {
    Lazy(HotLazyMarket<'a>),
    Passive(HotPassiveMarket<'a>),
}
#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
impl Integrated<'_> {
    fn mint(&self, asset: usize) -> &[u8] {
        match self {
            Self::Lazy(m) => m.mint(asset),
            Self::Passive(m) => m.mint(asset),
        }
    }
    fn vault(&self, asset: usize) -> &[u8] {
        match self {
            Self::Lazy(m) => m.vault(asset),
            Self::Passive(m) => m.vault(asset),
        }
    }
    fn authority(&self) -> &[u8] {
        match self {
            Self::Lazy(m) => m.authority(),
            Self::Passive(m) => m.authority(),
        }
    }
    fn authority_bump(&self) -> u8 {
        match self {
            Self::Lazy(m) => m.authority_bump(),
            Self::Passive(m) => m.authority_bump(),
        }
    }
    fn decimals(&self, asset: usize) -> u8 {
        match self {
            Self::Lazy(m) => m.decimals(asset),
            Self::Passive(m) => m.decimals(asset),
        }
    }
    fn claim_seat(&mut self, index: u16, owner: &[u8; 32]) -> Result<(), StateError> {
        match self {
            Self::Lazy(m) => m.claim_seat(index, owner),
            Self::Passive(m) => m.claim_seat(index, owner),
        }
    }
    // Preserve explicit authenticated seat and order fields.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        qty: u64,
        price: u128,
        sqrt: u128,
    ) -> Result<(), StateError> {
        match self {
            Self::Lazy(m) => m.place(bid, index, generation, owner, qty, price, sqrt),
            Self::Passive(m) => m.place(bid, index, generation, owner, qty, price, sqrt),
        }
    }
    fn cancel(
        &mut self,
        bid: bool,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        seq: u64,
    ) -> Result<(), StateError> {
        match self {
            Self::Lazy(m) => m.cancel(bid, index, generation, owner, seq),
            Self::Passive(m) => m.cancel(bid, index, generation, owner, seq),
        }
    }
    fn credit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        n: u64,
        vaults: [u64; 2],
    ) -> Result<[u64; 2], StateError> {
        match self {
            Self::Lazy(m) => m.credit(asset, index, generation, owner, n, vaults),
            Self::Passive(m) => m.credit(asset, index, generation, owner, n, vaults),
        }
    }
    fn debit(
        &mut self,
        asset: u8,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        n: u64,
        vaults: [u64; 2],
    ) -> Result<hybrid_state::hot_market_probe::WithdrawalPlan, StateError> {
        match self {
            Self::Lazy(m) => m.debit(asset, index, generation, owner, n, vaults),
            Self::Passive(m) => m.debit(asset, index, generation, owner, n, vaults),
        }
    }
    fn execute(
        &mut self,
        bid: bool,
        fill: u64,
        limit: u64,
        vaults: [u64; 2],
    ) -> Result<(u64, [u64; 2], Vec<u64>), StateError> {
        match self {
            Self::Lazy(m) => m.execute(bid, fill, limit, vaults),
            Self::Passive(m) => m.execute_active(bid, fill, limit, vaults),
        }
    }
    fn claim(
        &mut self,
        id: u64,
        index: u16,
        generation: u64,
        owner: &[u8; 32],
        vaults: [u64; 2],
    ) -> Result<(u8, u64, [u64; 2]), StateError> {
        match self {
            Self::Lazy(m) => m.claim(id, index, generation, owner, vaults),
            Self::Passive(m) => m.claim(id, index, generation, owner, vaults),
        }
    }
}
#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn load_passive<'a>(
    bytes: &'a mut [u8],
    market: &Address,
) -> Result<HotPassiveMarket<'a>, ProgramError> {
    if bytes.len() < 320 || bytes[13] != 0 || !(1..=passive_seat_cap()).contains(&bytes[12]) {
        return Err(ProgramError::InvalidAccountData);
    }
    HotPassiveMarket::load(bytes, market.as_array()).map_err(map_state)
}
#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn load_lazy<'a>(bytes: &'a mut [u8], market: &Address) -> Result<Integrated<'a>, ProgramError> {
    if bytes.len() < 320 {
        return Err(ProgramError::InvalidAccountData);
    }
    if bytes[296] == 6 {
        Ok(Integrated::Passive(load_passive(bytes, market)?))
    } else {
        if !matches!(&bytes[12..14], [1, 0] | [2, 0]) {
            return Err(ProgramError::InvalidAccountData);
        }
        Ok(Integrated::Lazy(
            HotLazyMarket::load(bytes, market.as_array()).map_err(map_state)?,
        ))
    }
}

#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn range_lifecycle(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    let [market, maker, base, quote, authority] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    if !matches!((data[0], data.len()), (53, 59) | (54, 11)) {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.is_writable()
        || !market.owned_by(program_id)
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let index = u16::from_le_bytes(data[1..3].try_into().unwrap());
    let generation = u64::from_le_bytes(data[3..11].try_into().unwrap());
    let mut bytes = market.try_borrow_mut()?;
    let mut m = load_passive(&mut bytes, market.address())?;
    if base.address().as_array() != m.vault(0)
        || quote.address().as_array() != m.vault(1)
        || authority.address().as_array() != m.authority()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let balances = [
        amount(base, m.mint(0), m.authority())?,
        amount(quote, m.mint(1), m.authority())?,
    ];
    if data[0] == 53 {
        let range = hybrid_engine::range_position::RangePosition {
            lower_sqrt_price_x64: u128::from_le_bytes(data[11..27].try_into().unwrap()),
            upper_sqrt_price_x64: u128::from_le_bytes(data[27..43].try_into().unwrap()),
            liquidity: u128::from_le_bytes(data[43..59].try_into().unwrap()),
        };
        m.open_range(
            index,
            generation,
            maker.address().as_array(),
            range,
            balances,
        )
        .map_err(map_state)?;
    } else {
        m.redeem(index, generation, maker.address().as_array(), balances)
            .map_err(map_state)?;
    }
    Ok(())
}

// Classic SPL CPI receives token accounts, mint and signer authority,
// never the program-owned market. Capture authenticated identity before
// releasing the borrow; verify real post-CPI token bytes and both floors.
#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
struct VaultBindings {
    base: [u8; 32],
    quote: [u8; 32],
    authority: [u8; 32],
}
#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
impl VaultBindings {
    fn new(base: &[u8], quote: &[u8], authority: &[u8]) -> Result<Self, ProgramError> {
        Ok(Self {
            base: base
                .try_into()
                .map_err(|_| ProgramError::InvalidAccountData)?,
            quote: quote
                .try_into()
                .map_err(|_| ProgramError::InvalidAccountData)?,
            authority: authority
                .try_into()
                .map_err(|_| ProgramError::InvalidAccountData)?,
        })
    }
    fn verify(&self, base: &AccountView, quote: &AccountView, floors: [u64; 2]) -> ProgramResult {
        if amount(base, &self.base, &self.authority)? < floors[0]
            || amount(quote, &self.quote, &self.authority)? < floors[1]
        {
            return Err(ProgramError::InsufficientFunds);
        }
        Ok(())
    }
}

#[cfg(any(
    any(
        feature = "cu-hot-passive",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn passive_trade(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    // The compact ABI is available in the default integrated candidate
    // and explicit compact research builds. Initialization and deposits retain
    // TransferChecked and the exact classic mint validation.
    let (market, taker, base, quote, taker_base, taker_quote, mints, authority, token) =
        match accounts {
            [m, t, b, q, tb, tq, bm, qm, a, p] => (m, t, b, q, tb, tq, Some((bm, qm)), a, p),
            #[cfg(any(
                any(
                    feature = "cu-hot-compact-cpi",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ),
                not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))
            ))]
            [m, t, b, q, tb, tq, a, p] => (m, t, b, q, tb, tq, None, a, p),
            _ => return Err(ProgramError::NotEnoughAccountKeys),
        };
    let mixed = cfg!(any(
        any(
            feature = "cu-hot-mixed",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(
                    target_os = "solana",
                    feature = "integrated-pinocchio-candidate"
                )
            )
        ))
    )) && matches!(data.first(), Some(57 | 58));
    if mixed {
        if data.len() < 18
            || !(2..=4).contains(&data[1])
            || data.len() != 18 + 9 * usize::from(data[1])
        {
            return Err(ProgramError::InvalidInstructionData);
        }
    } else if data.len() != 17 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !taker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id)
        || token.address() != &TOKEN_ID
        || !market.is_writable()
        || accounts[2..6].iter().any(|a| !a.is_writable())
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let bid = matches!(data[0], 56 | 58);
    let offset = if mixed { 2 } else { 1 };
    let fill = u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
    let limit = u64::from_le_bytes(data[offset + 8..offset + 16].try_into().unwrap());
    let (fill, quote_in, floors, bump, decimals, binding) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut m = load_passive(&mut bytes, market.address())?;
        if base.address().as_array() != m.vault(0)
            || quote.address().as_array() != m.vault(1)
            || mints.is_some_and(|(bm, qm)| {
                bm.address().as_array() != m.mint(0) || qm.address().as_array() != m.mint(1)
            })
            || authority.address().as_array() != m.authority()
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let balances = [
            amount(base, m.mint(0), m.authority())?,
            amount(quote, m.mint(1), m.authority())?,
        ];
        for (a, mint) in [(taker_base, m.mint(0)), (taker_quote, m.mint(1))] {
            if !a.owned_by(&TOKEN_ID) {
                return Err(ProgramError::IncorrectProgramId);
            }
            let b = a.try_borrow()?;
            if b.len() != 165
                || b[..32] != *mint
                || b[32..64] != *taker.address().as_array()
                || b[108] == 0
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        #[cfg(any(
            any(
                feature = "cu-hot-mixed",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        let (input, output, f) = if mixed {
            use hybrid_state::hot_market_probe::HotMixedLeg;
            let mut legs = [HotMixedLeg::Active { base: 0 }; 4];
            for (i, leg) in data[18..].as_chunks::<9>().0.iter().enumerate() {
                let n = u64::from_le_bytes(leg[1..9].try_into().unwrap());
                legs[i] = match leg[0] {
                    0 => HotMixedLeg::Active { base: n },
                    1 => HotMixedLeg::Passive { gross: n },
                    _ => return Err(ProgramError::InvalidInstructionData),
                };
            }
            let result = m
                .execute_mixed(!bid, &legs[..usize::from(data[1])], fill, limit, balances)
                .map_err(map_state)?;
            (result.input, result.output, result.floors)
        } else {
            let (priced, f) = m
                .swap_passive(!bid, fill, limit, balances)
                .map_err(map_state)?;
            (fill, priced.output, f)
        };
        #[cfg(all(
            not(any(
                feature = "cu-hot-mixed",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )),
            any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )
        ))]
        let (input, output, f) = {
            let (priced, f) = m
                .swap_passive(!bid, fill, limit, balances)
                .map_err(map_state)?;
            (fill, priced.output, f)
        };
        let (base_amount, quote_amount) = if bid {
            (input, output)
        } else {
            (output, input)
        };
        (
            base_amount,
            quote_amount,
            f,
            m.authority_bump(),
            [m.decimals(0), m.decimals(1)],
            VaultBindings::new(m.mint(0), m.mint(1), m.authority())?,
        )
    };
    let b = [bump];
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(market.address().as_array().as_slice()),
        Seed::from(b.as_slice()),
    ];
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_array().as_slice(),
        b.as_slice(),
    ];
    if let Some((base_mint, quote_mint)) = mints {
        if bid {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: taker_base,
                mint: base_mint,
                to: base,
                authority: taker,
                amount: fill,
                decimals: decimals[0],
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                taker_base,
                base_mint,
                base,
                taker,
                token,
                (fill, decimals[0]),
                None,
            )?;
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: quote,
                mint: quote_mint,
                to: taker_quote,
                authority,
                amount: quote_in,
                decimals: decimals[1],
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                quote,
                quote_mint,
                taker_quote,
                authority,
                token,
                (quote_in, decimals[1]),
                Some(&seeds),
            )?;
        } else {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: taker_quote,
                mint: quote_mint,
                to: quote,
                authority: taker,
                amount: quote_in,
                decimals: decimals[1],
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                taker_quote,
                quote_mint,
                quote,
                taker,
                token,
                (quote_in, decimals[1]),
                None,
            )?;
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: base,
                mint: base_mint,
                to: taker_base,
                authority,
                amount: fill,
                decimals: decimals[0],
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                base,
                base_mint,
                taker_base,
                authority,
                token,
                (fill, decimals[0]),
                Some(&seeds),
            )?;
        }
    } else {
        // Classic SPL only: immutable mint decimals verified by signed
        // init; exact source/destination mint and owner checks above.
        // No Token-2022, unchecked casts or supplied authority bumps.
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        {
            if bid {
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: taker_base,
                    to: base,
                    authority: taker,
                    amount: fill,
                }
                .invoke()?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(taker_base, base, taker, token, fill, None)?;
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: quote,
                    to: taker_quote,
                    authority,
                    amount: quote_in,
                }
                .invoke_signed(&[Signer::from(&seeds)])?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(
                    quote,
                    taker_quote,
                    authority,
                    token,
                    quote_in,
                    Some(&seeds),
                )?;
            } else {
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: taker_quote,
                    to: quote,
                    authority: taker,
                    amount: quote_in,
                }
                .invoke()?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(taker_quote, quote, taker, token, quote_in, None)?;
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: base,
                    to: taker_base,
                    authority,
                    amount: fill,
                }
                .invoke_signed(&[Signer::from(&seeds)])?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(base, taker_base, authority, token, fill, Some(&seeds))?;
            }
        }
        #[cfg(all(
            not(any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )),
            any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )
        ))]
        return Err(ProgramError::InvalidInstructionData);
    }
    binding.verify(base, quote, floors)
}

#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn lazy_trade(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    // The compact ABI is available in the default integrated candidate
    // and explicit compact research builds. Initialization and deposits retain
    // TransferChecked and the exact classic mint validation.
    let (market, taker, base, quote, taker_base, taker_quote, mints, authority, token) =
        match accounts {
            [m, t, b, q, tb, tq, bm, qm, a, p] => (m, t, b, q, tb, tq, Some((bm, qm)), a, p),
            #[cfg(any(
                any(
                    feature = "cu-hot-compact-cpi",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ),
                not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))
            ))]
            [m, t, b, q, tb, tq, a, p] => (m, t, b, q, tb, tq, None, a, p),
            _ => return Err(ProgramError::NotEnoughAccountKeys),
        };
    if data.len() != 17 {
        return Err(ProgramError::InvalidInstructionData);
    }
    if !taker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id)
        || token.address() != &TOKEN_ID
        || !market.is_writable()
        || accounts[2..6].iter().any(|a| !a.is_writable())
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let bid = data[0] == 51;
    let fill = u64::from_le_bytes(data[1..9].try_into().unwrap());
    let limit = u64::from_le_bytes(data[9..17].try_into().unwrap());
    let (quote_in, floors, bump, decimals, binding) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut m = load_lazy(&mut bytes, market.address())?;
        if base.address().as_array() != m.vault(0)
            || quote.address().as_array() != m.vault(1)
            || mints.is_some_and(|(bm, qm)| {
                bm.address().as_array() != m.mint(0) || qm.address().as_array() != m.mint(1)
            })
            || authority.address().as_array() != m.authority()
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let balances = [
            amount(base, m.mint(0), m.authority())?,
            amount(quote, m.mint(1), m.authority())?,
        ];
        for (a, mint) in [(taker_base, m.mint(0)), (taker_quote, m.mint(1))] {
            if !a.owned_by(&TOKEN_ID) {
                return Err(ProgramError::IncorrectProgramId);
            }
            let b = a.try_borrow()?;
            if b.len() != 165
                || b[..32] != *mint
                || b[32..64] != *taker.address().as_array()
                || b[108] == 0
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let (q, f, _ids) = m.execute(bid, fill, limit, balances).map_err(map_state)?;
        (
            q,
            f,
            m.authority_bump(),
            [m.decimals(0), m.decimals(1)],
            VaultBindings::new(m.mint(0), m.mint(1), m.authority())?,
        )
    };
    let b = [bump];
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(market.address().as_array().as_slice()),
        Seed::from(b.as_slice()),
    ];
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_array().as_slice(),
        b.as_slice(),
    ];
    if let Some((base_mint, quote_mint)) = mints {
        if bid {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: taker_base,
                mint: base_mint,
                to: base,
                authority: taker,
                amount: fill,
                decimals: decimals[0],
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                taker_base,
                base_mint,
                base,
                taker,
                token,
                (fill, decimals[0]),
                None,
            )?;
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: quote,
                mint: quote_mint,
                to: taker_quote,
                authority,
                amount: quote_in,
                decimals: decimals[1],
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                quote,
                quote_mint,
                taker_quote,
                authority,
                token,
                (quote_in, decimals[1]),
                Some(&seeds),
            )?;
        } else {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: taker_quote,
                mint: quote_mint,
                to: quote,
                authority: taker,
                amount: quote_in,
                decimals: decimals[1],
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                taker_quote,
                quote_mint,
                quote,
                taker,
                token,
                (quote_in, decimals[1]),
                None,
            )?;
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: base,
                mint: base_mint,
                to: taker_base,
                authority,
                amount: fill,
                decimals: decimals[0],
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                base,
                base_mint,
                taker_base,
                authority,
                token,
                (fill, decimals[0]),
                Some(&seeds),
            )?;
        }
    } else {
        // Classic SPL only: immutable mint decimals verified by signed
        // init; exact source/destination mint and owner checks above.
        // No Token-2022, unchecked casts or supplied authority bumps.
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        {
            if bid {
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: taker_base,
                    to: base,
                    authority: taker,
                    amount: fill,
                }
                .invoke()?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(taker_base, base, taker, token, fill, None)?;
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: quote,
                    to: taker_quote,
                    authority,
                    amount: quote_in,
                }
                .invoke_signed(&[Signer::from(&seeds)])?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(
                    quote,
                    taker_quote,
                    authority,
                    token,
                    quote_in,
                    Some(&seeds),
                )?;
            } else {
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: taker_quote,
                    to: quote,
                    authority: taker,
                    amount: quote_in,
                }
                .invoke()?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(taker_quote, quote, taker, token, quote_in, None)?;
                #[cfg(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                ))]
                Transfer {
                    from: base,
                    to: taker_base,
                    authority,
                    amount: fill,
                }
                .invoke_signed(&[Signer::from(&seeds)])?;
                #[cfg(not(any(
                    feature = "cu-pinocchio-probe",
                    all(
                        feature = "native-integrated",
                        any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                    )
                )))]
                super::transfer_tokens(base, taker_base, authority, token, fill, Some(&seeds))?;
            }
        }
        #[cfg(all(
            not(any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )),
            any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )
        ))]
        return Err(ProgramError::InvalidInstructionData);
    }
    binding.verify(base, quote, floors)
}

#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn collateral_distinct(keys: [&[u8; 32]; 7], mint: Option<&[u8; 32]>) -> bool {
    // Exact all-pairs identity test, with fixed bounds. The optional
    // checked-CPI mint must also differ from every other account.
    keys[0] != keys[1]
        && keys[0] != keys[2]
        && keys[0] != keys[3]
        && keys[0] != keys[4]
        && keys[0] != keys[5]
        && keys[0] != keys[6]
        && keys[1] != keys[2]
        && keys[1] != keys[3]
        && keys[1] != keys[4]
        && keys[1] != keys[5]
        && keys[1] != keys[6]
        && keys[2] != keys[3]
        && keys[2] != keys[4]
        && keys[2] != keys[5]
        && keys[2] != keys[6]
        && keys[3] != keys[4]
        && keys[3] != keys[5]
        && keys[3] != keys[6]
        && keys[4] != keys[5]
        && keys[4] != keys[6]
        && keys[5] != keys[6]
        && mint.is_none_or(|m| {
            m != keys[0]
                && m != keys[1]
                && m != keys[2]
                && m != keys[3]
                && m != keys[4]
                && m != keys[5]
                && m != keys[6]
        })
}

#[cfg(any(
    any(
        feature = "cu-hot-lazy",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn lazy_collateral(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    if data.len() != 20 || !matches!(data[0], 13 | 14 | 52) || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let (market, maker, base, quote, destination, mint, authority, token) = match accounts {
        [m, k, b, q, d, mi, a, t] => (m, k, b, q, d, Some(mi), a, t),
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        [m, k, b, q, d, a, t] if data[0] != 13 => (m, k, b, q, d, None, a, t),
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !collateral_distinct(
        [
            market.address().as_array(),
            maker.address().as_array(),
            base.address().as_array(),
            quote.address().as_array(),
            destination.address().as_array(),
            authority.address().as_array(),
            token.address().as_array(),
        ],
        mint.map(|m| m.address().as_array()),
    ) {
        return Err(ProgramError::InvalidAccountData);
    }
    if !market.owned_by(program_id)
        || token.address() != &TOKEN_ID
        || !destination.owned_by(&TOKEN_ID)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    let deposit = data[0] == 13;
    let claim = data[0] == 52;
    let asset = usize::from(data[1]);
    let vaults = [base, quote];
    let vault = vaults[asset];
    // Destination-vault aliasing is already excluded by the exact
    // all-pairs predicate above.
    if !market.is_writable() || !vault.is_writable() || !destination.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    let amount_out = u64::from_le_bytes(
        data[2..10]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if amount_out == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let index = u16::from_le_bytes(
        data[10..12]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let generation = u64::from_le_bytes(
        data[12..20]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let (bump, decimals, floors, amount_out) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut state = load_lazy(&mut bytes, market.address())?;
        if base.address().as_array() != state.vault(0)
            || quote.address().as_array() != state.vault(1)
            || mint.is_some_and(|m| m.address().as_array() != state.mint(asset))
            || authority.address().as_array() != state.authority()
        {
            return Err(ProgramError::InvalidAccountData);
        }
        // Preserve rejection order for signed seat/amount errors before CPI.

        {
            let d = destination.try_borrow()?;
            if d.len() != 165
                || d[..32] != *state.mint(asset)
                || d[32..64] != *maker.address().as_array()
                || d[108] == 0
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let balances = [
            amount(base, state.mint(0), state.authority())?,
            amount(quote, state.mint(1), state.authority())?,
        ];
        let bump = state.authority_bump();
        let decimals = state.decimals(asset);
        // Stored binding comes from signed authenticated initialization.
        // CPI verifies signer seeds; no caller-provided bump is accepted.
        let (floors, payout) = if claim {
            let (actual, payout, floors) = state
                .claim(
                    amount_out,
                    index,
                    generation,
                    maker.address().as_array(),
                    balances,
                )
                .map_err(map_state)?;
            if actual != data[1] {
                return Err(ProgramError::InvalidAccountData);
            }
            (floors, payout)
        } else if deposit {
            (
                state
                    .credit(
                        data[1],
                        index,
                        generation,
                        maker.address().as_array(),
                        amount_out,
                        balances,
                    )
                    .map_err(map_state)?,
                amount_out,
            )
        } else {
            (
                state
                    .debit(
                        data[1],
                        index,
                        generation,
                        maker.address().as_array(),
                        amount_out,
                        balances,
                    )
                    .map_err(map_state)?
                    .floor_after,
                amount_out,
            )
        };
        (bump, decimals, floors, payout)
    };
    let bump_seed = [bump];
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(market.address().as_array().as_slice()),
        Seed::from(bump_seed.as_slice()),
    ];
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_array().as_slice(),
        bump_seed.as_slice(),
    ];
    if let Some(mint) = mint {
        if deposit {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: destination,
                mint,
                to: vault,
                authority: maker,
                amount: amount_out,
                decimals,
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                destination,
                mint,
                vault,
                maker,
                token,
                (amount_out, decimals),
                None,
            )?;
        } else {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: vault,
                mint,
                to: destination,
                authority,
                amount: amount_out,
                decimals,
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                vault,
                mint,
                destination,
                authority,
                token,
                (amount_out, decimals),
                Some(&seeds),
            )?;
        }
    } else {
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        #[cfg(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))]
        Transfer {
            from: vault,
            to: destination,
            authority,
            amount: amount_out,
        }
        .invoke_signed(&[Signer::from(&seeds)])?;
        #[cfg(not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        )))]
        super::transfer_tokens(
            vault,
            destination,
            authority,
            token,
            amount_out,
            Some(&seeds),
        )?;
        #[cfg(all(
            not(any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )),
            any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )
        ))]
        return Err(ProgramError::InvalidInstructionData);
    }
    // The preflight authenticated the same distinct vault account
    // identities. The only CPI above is to the fixed classic SPL
    // program, which cannot change their mint or authority during
    // transfer. Keep owner/length/state checks and both actual floors.
    let post = [
        amount_after_classic_transfer(base)?,
        amount_after_classic_transfer(quote)?,
    ];
    if post[0] < floors[0] || post[1] < floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}

// Research-only compact classic SPL batch. The shared accounts come
// first, then one distinct signer/destination pair per claim. Six
// is the explicit research packet/fanout experiment; native capacity
// remains eight. The original opcode 52 is unchanged.
#[cfg(any(
    any(
        feature = "cu-hot-batch-claim",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ),
    not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))
))]
fn batch_claim(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    use hybrid_state::hot_market_probe::HotBatchClaim;
    const MAX: usize = 6;
    const ROW: usize = 19; // asset, epoch u64, index u16, generation u64
    if data.len() < 2 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let n = usize::from(data[1]);
    if n == 0 || n > MAX {
        return Err(ProgramError::InvalidInstructionData);
    }
    // Compact same-epoch form: shared asset and epoch, then index/generation.
    // Normalize into the original rows so every authentication check is shared.
    let mut expanded = [0u8; 2 + MAX * ROW];
    let data = if data.len() == 2 + n * ROW {
        data
    } else if data.len() == 11 + n * 10 {
        expanded[..2].copy_from_slice(&data[..2]);
        for i in 0..n {
            let start = 2 + i * ROW;
            expanded[start..start + 9].copy_from_slice(&data[2..11]);
            expanded[start + 9..start + ROW]
                .copy_from_slice(&data[11 + i * 10..21 + i * 10]);
        }
        &expanded[..2 + n * ROW]
    } else {
        return Err(ProgramError::InvalidInstructionData);
    };
    if accounts.len() != 5 + 2 * n {
        return Err(ProgramError::NotEnoughAccountKeys);
    }
    let market = &accounts[0];
    let base = &accounts[1];
    let quote = &accounts[2];
    let authority = &accounts[3];
    let token = &accounts[4];
    if !market.owned_by(program_id) || token.address() != &TOKEN_ID {
        return Err(ProgramError::IncorrectProgramId);
    }
    if !market.is_writable()
        || !base.is_writable()
        || !quote.is_writable()
        || accounts
            .iter()
            .enumerate()
            .any(|(i, a)| accounts[i + 1..].iter().any(|b| a.address() == b.address()))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let vaults = [base, quote];
    let (bump, payouts) = {
        let mut bytes = market.try_borrow_mut()?;
        if bytes.get(296) != Some(&6) {
            return Err(ProgramError::InvalidAccountData);
        }
        let mut state =
            HotPassiveMarket::load(&mut bytes, market.address().as_array()).map_err(map_state)?;
        if state.seat_count_for_batch() > usize::from(passive_seat_cap())
            || base.address().as_array() != state.vault(0)
            || quote.address().as_array() != state.vault(1)
            || authority.address().as_array() != state.authority()
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let balances = [
            amount(base, state.mint(0), state.authority())?,
            amount(quote, state.mint(1), state.authority())?,
        ];
        let mut claims = Vec::with_capacity(n);
        for (i, row) in data[2..].as_chunks::<ROW>().0.iter().enumerate() {
            let maker = &accounts[5 + 2 * i];
            let dest = &accounts[6 + 2 * i];
            if !maker.is_signer() {
                return Err(ProgramError::MissingRequiredSignature);
            }
            let asset = usize::from(row[0]);
            if asset > 1 {
                return Err(ProgramError::InvalidInstructionData);
            }
            if !dest.is_writable() || !dest.owned_by(&TOKEN_ID) {
                return Err(ProgramError::InvalidAccountData);
            }
            {
                let d = dest.try_borrow()?;
                // Preserve classic single-claim behavior: frozen destination
                // is rejected by the actual token CPI, atomically.
                if d.len() != 165
                    || d[..32] != *state.mint(asset)
                    || d[32..64] != *maker.address().as_array()
                    || d[108] == 0
                {
                    return Err(ProgramError::InvalidAccountData);
                }
            }
            claims.push(HotBatchClaim {
                epoch: u64::from_le_bytes(row[1..9].try_into().unwrap()),
                index: u16::from_le_bytes(row[9..11].try_into().unwrap()),
                generation: u64::from_le_bytes(row[11..19].try_into().unwrap()),
                owner: *maker.address().as_array(),
            });
        }
        let bump = state.authority_bump();
        let payouts = state.claim_batch(&claims, balances).map_err(map_state)?;
        if payouts.len() != n
            || payouts
                .iter()
                .zip(data[2..].as_chunks::<ROW>().0.iter())
                .any(|(p, r)| p.asset != r[0])
        {
            return Err(ProgramError::InvalidAccountData);
        }
        (bump, payouts)
    };
    let bump_seed = [bump];
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(market.address().as_array().as_slice()),
        Seed::from(bump_seed.as_slice()),
    ];
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_array().as_slice(),
        bump_seed.as_slice(),
    ];
    for (i, p) in payouts.iter().enumerate() {
        #[cfg(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))]
        Transfer {
            from: vaults[usize::from(p.asset)],
            to: &accounts[6 + 2 * i],
            authority,
            amount: p.amount,
        }
        .invoke_signed(&[Signer::from(&seeds)])?;
        #[cfg(not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        )))]
        super::transfer_tokens(
            vaults[usize::from(p.asset)],
            &accounts[6 + 2 * i],
            authority,
            token,
            p.amount,
            Some(&seeds),
        )?;
        // Both actual vault floors checked after every individual CPI.
        let post = [
            amount_after_classic_transfer(base)?,
            amount_after_classic_transfer(quote)?,
        ];
        if post[0] < p.floors[0] || post[1] < p.floors[1] {
            return Err(ProgramError::InsufficientFunds);
        }
    }
    Ok(())
}

pub(super) fn execute(
    program_id: &Address,
    accounts: &[AccountView],
    data: &[u8],
) -> ProgramResult {
    if *program_id.as_array() != super::ID.to_bytes() {
        return Err(ProgramError::IncorrectProgramId);
    }
    match data.first() {
        Some(47) => return initialize(program_id, accounts, data),
        Some(12) => return claim(program_id, accounts, data),
        Some(6..=9) => return order(program_id, accounts, data),
        Some(48 | 49) => return trade(program_id, accounts, data),
        #[cfg(any(
            any(
                feature = "cu-hot-lazy",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        Some(50 | 51) => return lazy_trade(program_id, accounts, data),
        #[cfg(any(
            any(
                feature = "cu-hot-lazy",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        Some(52) => return lazy_collateral(program_id, accounts, data),
        #[cfg(any(
            any(
                feature = "cu-hot-passive",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        Some(53 | 54) => return range_lifecycle(program_id, accounts, data),
        #[cfg(any(
            any(
                feature = "cu-hot-passive",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        Some(55 | 56) => return passive_trade(program_id, accounts, data),
        #[cfg(any(
            any(
                feature = "cu-hot-mixed",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        Some(57 | 58) => return passive_trade(program_id, accounts, data),
        #[cfg(any(
            any(
                feature = "cu-hot-batch-claim",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        Some(59) => return batch_claim(program_id, accounts, data),
        _ => {}
    }
    #[cfg(any(
        any(
            feature = "cu-hot-lazy",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ),
        not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))
    ))]
    if matches!(data.first(), Some(13 | 14)) {
        let market = accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
        let lazy = {
            let bytes = market.try_borrow()?;
            is_lazy_layout(bytes.get(296))
        };
        if lazy {
            return lazy_collateral(program_id, accounts, data);
        }
    }
    if data.len() != 20 || !matches!(data[0], 13 | 14) || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let (market, maker, base, quote, destination, mint, authority, token) = match accounts {
        [m, k, b, q, d, mi, a, t] => (m, k, b, q, d, Some(mi), a, t),
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        [m, k, b, q, d, a, t] if data[0] == 14 => (m, k, b, q, d, None, a, t),
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if !maker.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !market.owned_by(program_id)
        || token.address() != &TOKEN_ID
        || !destination.owned_by(&TOKEN_ID)
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    let deposit = data[0] == 13;
    let asset = usize::from(data[1]);
    let vaults = [base, quote];
    let vault = vaults[asset];
    if !market.is_writable()
        || !vault.is_writable()
        || !destination.is_writable()
        || destination.address() == base.address()
        || destination.address() == quote.address()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let amount_out = u64::from_le_bytes(
        data[2..10]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    if amount_out == 0 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let index = u16::from_le_bytes(
        data[10..12]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let generation = u64::from_le_bytes(
        data[12..20]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)?,
    );
    let (bump, decimals, floors) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut state = HotMarket::load(&mut bytes, market.address().as_array())
            .map_err(|_| ProgramError::InvalidAccountData)?;
        if base.address().as_array() != state.vault(0)
            || quote.address().as_array() != state.vault(1)
            || mint.is_some_and(|m| m.address().as_array() != state.mint(asset))
            || authority.address().as_array() != state.authority()
            || (mint.is_none() && !state.is_trading())
        {
            return Err(ProgramError::InvalidAccountData);
        }
        // Preserve rejection order for signed seat/amount errors before CPI.
        if !deposit {
            state
                .plan(
                    data[1],
                    index,
                    generation,
                    maker.address().as_array(),
                    amount_out,
                )
                .map_err(map_state)?;
        }
        {
            let d = destination.try_borrow()?;
            if d.len() != 165
                || d[..32] != *state.mint(asset)
                || d[32..64] != *maker.address().as_array()
                || d[108] == 0
            {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let balances = [
            amount(base, state.mint(0), state.authority())?,
            amount(quote, state.mint(1), state.authority())?,
        ];
        let bump = state.authority_bump();
        let decimals = state.decimals(asset);
        // Stored binding is trusted only for this seeded research fixture.
        // CPI verifies signer seeds; no caller-provided bump is accepted.
        let floors = if deposit {
            state
                .credit(
                    data[1],
                    index,
                    generation,
                    maker.address().as_array(),
                    amount_out,
                    balances,
                )
                .map_err(map_state)?
        } else {
            state
                .debit(
                    data[1],
                    index,
                    generation,
                    maker.address().as_array(),
                    amount_out,
                    balances,
                )
                .map_err(map_state)?
                .floor_after
        };
        (bump, decimals, floors)
    };
    let bump_seed = [bump];
    #[cfg(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    ))]
    let seeds = [
        Seed::from(b"vault-authority".as_slice()),
        Seed::from(market.address().as_array().as_slice()),
        Seed::from(bump_seed.as_slice()),
    ];
    #[cfg(not(any(
        feature = "cu-pinocchio-probe",
        all(
            feature = "native-integrated",
            any(target_os = "solana", feature = "integrated-pinocchio-candidate")
        )
    )))]
    let seeds = [
        b"vault-authority".as_slice(),
        market.address().as_array().as_slice(),
        bump_seed.as_slice(),
    ];
    if let Some(mint) = mint {
        if deposit {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: destination,
                mint,
                to: vault,
                authority: maker,
                amount: amount_out,
                decimals,
            }
            .invoke()?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                destination,
                mint,
                vault,
                maker,
                token,
                (amount_out, decimals),
                None,
            )?;
        } else {
            #[cfg(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))]
            TransferChecked {
                from: vault,
                mint,
                to: destination,
                authority,
                amount: amount_out,
                decimals,
            }
            .invoke_signed(&[Signer::from(&seeds)])?;
            #[cfg(not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )))]
            super::transfer_checked(
                vault,
                mint,
                destination,
                authority,
                token,
                (amount_out, decimals),
                Some(&seeds),
            )?;
        }
    } else {
        #[cfg(any(
            any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ),
            not(any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            ))
        ))]
        #[cfg(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        ))]
        Transfer {
            from: vault,
            to: destination,
            authority,
            amount: amount_out,
        }
        .invoke_signed(&[Signer::from(&seeds)])?;
        #[cfg(not(any(
            feature = "cu-pinocchio-probe",
            all(
                feature = "native-integrated",
                any(target_os = "solana", feature = "integrated-pinocchio-candidate")
            )
        )))]
        super::transfer_tokens(
            vault,
            destination,
            authority,
            token,
            amount_out,
            Some(&seeds),
        )?;
        #[cfg(all(
            not(any(
                feature = "cu-hot-compact-cpi",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )),
            any(
                feature = "cu-pinocchio-probe",
                all(
                    feature = "native-integrated",
                    any(target_os = "solana", feature = "integrated-pinocchio-candidate")
                )
            )
        ))]
        return Err(ProgramError::InvalidInstructionData);
    }
    // Verify real post-CPI amounts, not simply projected arithmetic.
    let mut bytes = market.try_borrow_mut()?;
    let state = HotMarket::load(&mut bytes, market.address().as_array())
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if amount(base, state.mint(0), state.authority())? < floors[0]
        || amount(quote, state.mint(1), state.authority())? < floors[1]
    {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}
