//! Authenticated layout routing for the candidate compact book ABI.
//! No public compact initializer or migration is dispatched yet. Keep
//! unsupported operations fail-closed rather than fall through to legacy
//! fixed-size writes. Existing aggregate coverage remains in the entrypoint.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CompactRoute {
    AskMaker,
    BidMaker,
    InitMaker,
    Deposit,
    Withdraw,
    ClaimPreflight,
    InitReserve,
    ClaimPayout,
    AskSeal,
    BidSeal,
    MultipageSeal,
}

fn route(opcode: u8) -> Result<CompactRoute, ProgramError> {
    match opcode {
        6 | 7 => Ok(CompactRoute::AskMaker),
        8 | 9 => Ok(CompactRoute::BidMaker),
        12 => Ok(CompactRoute::InitMaker),
        13 => Ok(CompactRoute::Deposit),
        14 => Ok(CompactRoute::Withdraw),
        38 => Ok(CompactRoute::ClaimPreflight),
        39 => Ok(CompactRoute::InitReserve),
        40 => Ok(CompactRoute::ClaimPayout),
        41 => Ok(CompactRoute::AskSeal),
        42 => Ok(CompactRoute::BidSeal),
        44 | 45 => Ok(CompactRoute::MultipageSeal),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

/// Only program-owned, authenticated market header bytes can select the
/// compact ABI. Do not treat short account size or instruction flags as
/// opt-in. Legacy accounts still reach their original validation paths.
pub(super) fn is_compact_market(
    program_id: &Pubkey,
    account: Option<&AccountInfo>,
) -> Result<bool, ProgramError> {
    let Some(market) = account else {
        return Ok(false);
    };
    if market.owner != program_id || market.data_len() != hybrid_state::MARKET_HEADER_BYTES {
        return Ok(false);
    }
    let bytes = market.try_borrow_data()?;
    let flags = u16::from_le_bytes([bytes[10], bytes[11]]);
    if flags & hybrid_state::MARKET_FLAG_COMPACT_BOOK == 0 {
        return Ok(false);
    }
    let header = hybrid_state::MarketHeader::decode_from(&bytes)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !header.collateralized_active() || !header.compact_book() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(true)
}

#[inline(never)]
pub(super) fn dispatch(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    let opcode = *data.first().ok_or(ProgramError::InvalidInstructionData)?;
    match route(opcode)? {
        CompactRoute::AskMaker => process_active_order_compact(program_id, accounts, data),
        CompactRoute::BidMaker => process_active_bid_order_compact(program_id, accounts, data),
        CompactRoute::InitMaker => process_init_maker_balance(program_id, accounts),
        CompactRoute::Deposit => process_deposit(program_id, accounts, data),
        CompactRoute::Withdraw => process_withdraw(program_id, accounts, data),
        CompactRoute::ClaimPreflight => {
            frozen_claim_preflight::process_frozen_claim_preflight(program_id, accounts, data)
        }
        CompactRoute::InitReserve => {
            lazy_reserve::initialize_market_lazy_reserve(program_id, accounts, data)
        }
        CompactRoute::ClaimPayout => {
            frozen_claim_payout::process_atomic_frozen_claim(program_id, accounts, data)
        }
        CompactRoute::AskSeal => {
            lazy_ask_execute::execute_and_seal_ask_compact(program_id, accounts, data)
        }
        CompactRoute::BidSeal => {
            lazy_bid_execute::execute_and_seal_bid_compact(program_id, accounts, data)
        }
        CompactRoute::MultipageSeal => {
            lazy_multipage_bid_execute::execute_and_seal_multipage_compact(
                program_id, accounts, data,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_is_exhaustive_and_fail_closed() {
        for opcode in 0u8..=255 {
            let supported = matches!(opcode, 6..=9 | 12..=14 | 38..=42 | 44 | 45);
            assert_eq!(route(opcode).is_ok(), supported, "opcode {opcode}");
        }
        assert_eq!(route(6), Ok(CompactRoute::AskMaker));
        assert_eq!(route(7), Ok(CompactRoute::AskMaker));
        assert_eq!(route(8), Ok(CompactRoute::BidMaker));
        assert_eq!(route(9), Ok(CompactRoute::BidMaker));
        assert_eq!(route(44), Ok(CompactRoute::MultipageSeal));
        assert_eq!(route(45), Ok(CompactRoute::MultipageSeal));
    }
}
