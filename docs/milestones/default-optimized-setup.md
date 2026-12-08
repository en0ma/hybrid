# M87 follow-up: default optimized integrated setup

Base `68aaf9183590bfd67c0637a2292d2d0073253d72` (merged PR #89). Tracks #87, not production authorization.

Promote the measured transaction setup optimization into the root SDK
rather than altering the on-chain ABI. New market plan uses the tested
payer-seeded classic SPL vault creation and signed layout-6 initialization,
with unchanged PDA token authority. New maker setup is one atomic
register/deposit/place transaction with a single maker signer and initial
generation 1. Individual low-level and explicit legacy instructions
remain usable. No automatic resubmission after partial market setup,
migration or token-2022 claim.

The existing signed M87 diagnostic now uses these actual SDK planners in
its bundled/seeded lanes, retaining the serial reference and matching
Manifest bundling. It validates exact signed wire shapes, maker rollback,
all external payouts, custody, fees, packets and rent. Existing historical
benchmarks keep their explicit configurations. SDK tests exercise both
directions, signers, packet size, seed derivation and malformed inputs.
Prior research observed eight-maker Hybrid lifecycle network fees
195,000 -> 105,000 lamports, versus equivalently bundled Manifest 95,000.
New exact-head measurements pending; no fee parity claim.

## Live compact storage integration boundary

Do not activate the M87 whole-market codec on each claim: measured
eight-maker pending encode/decode overhead 9,210 CU exceeds the 4,318 CU
batch6 advantage. Isolated mirror resizing is not live rent recovery.
Next implementation requires a versioned owned-market layout with
bounded indexed sections and direct record access, persistent
market/sponsor binding, signed growth with cap, permissionless shrink to
bound recipient, preservation of donated surplus, canonical validation
and atomic CPI rollback. Preserve layout 6 and legacy account routing;
do not silently convert funded markets. Exact-head funded mixed asset,
epoch, LP, partial/cancel/stress and batch evidence, heap/ELF bounds and
independent review are required before selecting a new default layout.
No on-chain code changes in this initial increment.

Keep #87 open: allocated footprint/rent, serial/partial/stress CU,
packet/fee parity and differentiated workload acceptance remain.
M85 independent production security/launch authorization separate.
