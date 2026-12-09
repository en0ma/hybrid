# M87 native indexed market storage: first implementation increment

Base PR #90 merge 6e8fac808e545c90ec88c0c4a850bc94a8ba7de5. Tracks #87; not production authorization.

Layout 7 uses the existing integrated magic with a different layout tag.
Current dispatch rejects this tag rather than routing it to layout 6 or
legacy instructions. No new instruction or live account migration is
authorized by this change.

The record store has a fixed 404-byte prefix: original 320-byte market
header, immutable sponsor key (32), passive sqrt price (16), nine u32
occupancy masks (36). Packed sections store seats, orders (same logical
row ordering as layout 6), pending collateral, four epoch headers, four
epoch rosters, and passive positions. A rank/popcount locates any row
directly using the section mask and bounded section offsets. No whole
market reconstruction or heap allocation in direct read/edit. Replacement
does not shift unrelated rows; insertion/deletion shifts a bounded packed
suffix. Account capacity and actual used length are separate during an
edit; persisted data must have exact logical length. All structural edit
errors precede mutation, and deleted tail bytes are cleared.

The store binds a market and sponsor, enforces bounded indices and masks,
exact lengths, and prevents orphan epoch rows. It is not a proof of
financial solvency or authorization. Raw record editing must never be
exposed as an instruction. Reference import uses the existing full
layout-6 loader; it is for parity and potential explicit migration
tooling, not the settlement hot path.

With full eight-seat occupancy the upper bound is 6100 bytes. Empty
market is 404 bytes; eight resting makers with one order each use
1364 bytes (1694 including two 165-byte vaults). This is serialized
size, not allocated live rent. All historical owners remain stored.
No CU or mainnet rent claim is made before funded tests.

Tests compare indexed rows against actual layout-6 one/eight-maker
resting, pending and paid transitions and verify rank, bounds,
in-place deletion, zeroed tail and error atomicity.

Next: implement direct liability reconciliation and authenticated
claim/settlement transitions using the indexed store, including mixed
assets, reused epochs, live LP, and batch semantics. Port order and
passive transitions; add explicit signed layout-7 initialization and
rent-funded grow/shrink with bound recipient, checked caps, surplus
preservation and CPI rollback. Only then enable new live markets,
verify full funded workloads and compare exact-head binary/CU/rent
results. Preserve layout 6 and legacy routing. #87 remains open;
M85 independent security/launch acceptance remains separate.
