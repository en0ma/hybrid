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


## Exact-head verification and benchmark build identity (2026-12-09)

Head 3a628bf passed all eight ordinary PR workflows and clean independent
code review. All 12 funded setup probes passed in run
[48175754602](https://github.com/en0ma/hybrid/actions/runs/48175754602),
but the strict comparison correctly rejected mixed Hybrid ELF hashes
(0b6a3e64… and d45a0f84…). Manifest ELF hash was identical. Do not
attribute the divergence to any specific compiler or runner variable
without evidence, and do not aggregate this run into a competitive claim.
Build the ordinary default and pinned Manifest executables once in a
dedicated job, seal both ELFs, Surfpool and head identity with SHA-256,
then download and verify the same artifact in every paired probe.
Keep exact-head, bytecode and identical-build auditor checks unchanged.
New complete distribution verification pending.

### Shared-build probe provenance fix

At 507888f, the shared build and checksum verification succeeded, but
all 12 probes failed before execution because the runner-local pinned
Manifest source checkout was absent. Independent review identified this
same P1 issue. Restore the pinned checkout in each probe, verify its
HEAD, and continue using the sealed shared binaries without rebuilding.
Retain the source identity checks in the receipt runner and the
strict comparison auditor. No acceptance result from the failed run.
