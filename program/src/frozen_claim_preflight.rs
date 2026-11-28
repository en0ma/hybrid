//! Opcode 38: read-only maker claim preflight for the first Hybrid launch.
//!
//! This does NOT establish a trusted epoch root (no sealer instruction exists)
//! and does not authorize payouts, SPL CPI or claim-bit updates. A successful
//! preflight is never a withdraw capability. In particular, the supplied
//! genesis hash MUST be authenticated by the final deployment configuration;
//! a transaction-supplied genesis alone does not prove cluster identity.
//!
//! Accounts: [market, frozen epoch PDA, maker balance PDA, maker signer].
//! Instruction: 38 | genesis[32] | seat u32LE | weight u64LE |
//!              six claim amounts u64LE | proof depth u8 | siblings[32*N].
//! N must equal the deterministic Merkle height for maker_count.
use super::*;

const CLAIM_PREFIX_BYTES: usize = 1 + 32 + 4 + 8 + 6 * 8 + 1;
const MAX_MERKLE_DEPTH: usize = 12;

#[inline(never)]
pub(super) fn process_frozen_claim_preflight(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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
    program_id: &Pubkey,
    accounts: &[AccountInfo],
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
    if !maker.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if market.owner != program_id
        || epoch_account.owner != program_id
        || balance_account.owner != program_id
    {
        return Err(ProgramError::IncorrectProgramId);
    }
    // Opcode 38 retains its read-only account-meta policy. Opcode 40 may
    // inherit market writability from other instructions in the transaction.
    if (!allow_claim_writes
        && (market.is_writable || epoch_account.is_writable || balance_account.is_writable))
        || (allow_claim_writes && (!epoch_account.is_writable || !balance_account.is_writable))
    {
        return Err(ProgramError::InvalidAccountData);
    }
    if market.key == epoch_account.key
        || market.key == balance_account.key
        || epoch_account.key == balance_account.key
        || maker.key == epoch_account.key
        || maker.key == balance_account.key
    {
        return Err(ProgramError::InvalidAccountData);
    }

    let market_state = hybrid_state::MarketHeader::decode_from(&market.try_borrow_data()?)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if !market_state.collateralized_active() {
        return Err(ProgramError::InvalidAccountData);
    }
    let epoch_data = epoch_account.try_borrow_data()?;
    let epoch = hybrid_state::frozen_epoch::FrozenEpochView::decode(&epoch_data)
        .map_err(|_| ProgramError::InvalidAccountData)?;
    if epoch.header.market != market.key.to_bytes() || epoch.header.program != program_id.to_bytes()
    {
        return Err(ProgramError::InvalidAccountData);
    }
    let epoch_id = epoch.header.epoch_id.to_le_bytes();
    let (expected, bump) = Pubkey::find_program_address(
        &[b"frozen-epoch", market.key.as_ref(), &epoch_id],
        program_id,
    );
    if *epoch_account.key != expected || epoch.header.bump != bump {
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
        || balance.owner != maker.key.to_bytes()
        || balance.market != market.key.to_bytes()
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
    let mut hash = claim_leaf_hash(&epoch.header.commitment, maker.key, data);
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
fn claim_leaf_hash(commitment: &[u8; 32], maker: &Pubkey, data: &[u8]) -> [u8; 32] {
    solana_program::hash::hashv(&[
        b"HYBRID_MAKER_PUBKEY_CLAIM_V1\0",
        commitment,
        &data[33..37],
        maker.as_ref(),
        &data[37..93],
    ])
    .to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_leaf_matches_legacy_field_hash() {
        for seed in 0u32..128 {
            let commitment = [seed as u8; 32];
            let maker = Pubkey::new_from_array([255 - seed as u8; 32]);
            let seat = match seed {
                0 => 0,
                1 => u32::MAX,
                _ => seed.wrapping_mul(0x9e37_79b9),
            };
            let weight = match seed {
                0 => 0,
                1 => u64::MAX,
                _ => u64::from(seed).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            };
            let amounts: [u64; 6] = core::array::from_fn(|i| {
                weight.rotate_left((i * 11) as u32) ^ (i as u64)
            });
            let seat_bytes = seat.to_le_bytes();
            let maker_bytes = maker.to_bytes();
            let weight_bytes = weight.to_le_bytes();
            let atom_bytes = amounts.map(u64::to_le_bytes);
            let mut data = [0u8; CLAIM_PREFIX_BYTES];
            data[0] = 40;
            data[33..37].copy_from_slice(&seat_bytes);
            data[37..45].copy_from_slice(&weight_bytes);
            for (i, bytes) in atom_bytes.iter().enumerate() {
                data[45 + 8 * i..53 + 8 * i].copy_from_slice(bytes);
            }
            let expected = solana_program::hash::hashv(&[
                b"HYBRID_MAKER_PUBKEY_CLAIM_V1\0",
                &commitment,
                &seat_bytes,
                &maker_bytes,
                &weight_bytes,
                &atom_bytes[0],
                &atom_bytes[1],
                &atom_bytes[2],
                &atom_bytes[3],
                &atom_bytes[4],
                &atom_bytes[5],
            ])
            .to_bytes();
            assert_eq!(claim_leaf_hash(&commitment, &maker, &data), expected);
            // Instruction mode and proof depth are not part of the leaf.
            data[0] = 38;
            data[93] = 12;
            assert_eq!(claim_leaf_hash(&commitment, &maker, &data), expected);
        }
    }
}
