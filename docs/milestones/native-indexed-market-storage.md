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

## Direct claim transition increment

Head 735a256 passed ordinary exact-head verification, core CI, empirical
paired benchmarks and independent review. The merge gate rejected the
intentional draft state only. Implement direct indexed journal and LP
liability reconciliation, including duplicate IDs, historical owner and
generation, shared price validity, claimed roster masks, per-seat pending
debits and aggregate reserve equality. Claim computes all checked
accounting and both vault-floor checks before any writes. It changes
only the claim bitmap, pending row and two aggregate counters; an empty
pending row is removed in place and the shifted epoch offset adjusted.
Historical rows remain present. The test compares the exact imported
layout-6 bytes after every direct claim across both assets, two epochs,
an overlapping maker and a live LP range, with wrong owner, insufficient
vaults, corrupted aggregate and replay failure atomicity.

This is state-level execution, not live token transfer or rent
recovery. Ordinary active seat/order accounting, batch atomicity,
passive/mixed transitions, on-chain account authentication, signed
growth and shrink, and funded exact-head CU/rent tests remain. No new
default layout selection. No production authorization.

## Atomic indexed batch claims

Head 6150f2e passed core CI and independent review; the review gate
rejected draft status. Add a bounded batch planner on the immutable
indexed view. It stages at most eight payouts, four epoch bitmaps and
eight pending pairs, with checked reserve and floor reductions and
duplicate-claim rejection. Only after all rows validate does it update
epoch bits, compact the pending section once, shift the remaining suffix
once and publish payouts. No fixed-layout reconstruction or full-account
scratch buffer. Historical rosters are retained. Tests compare payouts and
exact bytes to the layout-6 batch reference and require unchanged
account/output on late invalid owner or duplicate claim.

Ready for review does not enable layout 7, imply funded rent recovery
or authorize merge of an incomplete live trading implementation.
Direct active order transitions, passive/mixed execution, on-chain
authentication and actual resize remain outstanding under #87.

## Ordinary indexed trading transitions

Head 9714a0d passed exact-head Main Verification and clean independent
review. Add ordinary custody/lock reconciliation, including unique
append-only seat owners, order sequences, same-maker price ticks, crossed
book rejection, per-seat resting locks and aggregate ordinary custody.
Direct registration, collateral deposit/withdrawal, place and cancel
operate on indexed records, preserving epoch and LP ledgers. All fallible
arithmetic, authorization and capacity checks precede mutation. Pending
spent balances cannot be withdrawn or cancelled. Tests compare exact
bytes and floor outputs with layout 6, exercise both sides, and require
unchanged state on duplicate owner/tick, wrong sequence and locked
withdrawal. State-only; matching/fill and funded processor integration
remain outstanding. No default activation or acceptance claim.

## Direct active matching and epoch sealing

030b242 received a clean independent review but failed initial rustfmt;
dac9771 applied only the CI formatter output. Add an indexed active
matching path with sorted price/sequence rows, shared ASK/BID pro-rata
allocators, checked partial lock release and bid dust refund, immutable
epoch roster sealing, reconciled reusable slots, and actual projected
vault floors. It stages in caller-provided compact scratch and commits
only after full ordinary/journal/LP reconciliation. No layout-6
reconstruction. Scratch can be dirty on rejection; original account
bytes cannot. Allocation vectors are bounded by the eight-seat,
two-order-per-side geometry, not yet SBF-profiled. Parity tests cover
both sides, two price ticks, 14 fill sizes and four limits (112 cases),
including exact successful bytes and rejection atomicity. New tests
and independent review pending. No passive/mixed execution, live CPI,
rent recovery, or default activation enabled.

## Indexed passive and mixed execution

Head 0a02247 received a clean exact-head review and existing empirical
benchmarks passed. Core CI stopped at rustfmt, corrected at 0ff0b0e.
Do not treat the new active differential cases as passed yet.

Implement direct funded-range accounting (state only), redemption of
principal and attributed fees to free custody, and passive swaps using
only the occupied range rows and existing segmented pricing engine.
Standalone swaps reject any executable-side active order. Mixed routes
reuse two caller-owned compact buffers, enforce active-at-or-better-
than-spot priority and next-active-price guards, check aggregate limits
and both projected vault floors, and commit once. No full fixed-layout
reconstruction. New tests exercise eight LPs, standalone swaps, active
plus three passive legs in both directions, late-limit rollback, and
redemption, with exact layout-6 state and output parity. SBF allocator
and compute limits remain unmeasured. No live account authentication,
CPI, rent changes or layout-7 dispatch yet. Remaining work: exact-head
verification, bounded runtime profiling, initializer and authenticated
resize/settlement processor, SDK and signed funded evidence.

## Direct initialization and rent movement plan

dca27d6 received a clean independent review. Main Verification stopped
at formatting; 6d9b668 applied the exact CI correction. New state-level
tests remain pending. Add zero-only exact 404-byte initialization with
distinct immutable account keys and sponsor, bounded seat capacity and
monotonic counters, without a fixed-layout temporary. Add checked rent
planning over reconciled old and next indexed states: immutable account
graph/sponsor binding, actual minimum/balance observations (supplied by
the future runtime adapter), signed capped growth, deterministic refund
to the bound sponsor and preservation of donated surplus. Tests cover
initializer byte parity, duplicate init, unsigned/capped/insufficient
growth, underfunded prestate, refund and sponsor substitution.

The plan is not arbitrary state replacement authorization or live rent
recovery. The runtime adapter must derive next state only from authenticated
instructions, source observations from actual accounts/sysvars, perform
System CPI for growth, resize and refund, verify token CPI balances and
rollback on failure. Layout-7 remains excluded from default dispatch.

## Isolated signed runtime slice

04ae60e passed all five PR workflows and clean independent review.
Extend the existing isolated compact-storage probe ELF (not default)
with explicit layout-7 initialization (47,7,count,sqrt), signed seat
registration (12), placement/cancellation (6–9) with trailing u64
growth cap, and classic SPL TransferChecked deposits/withdrawals
(13/14, asset,index,generation,amount). Initialization validates
distinct graph, canonical vault PDA, mint/vault shape, empty vaults,
rent and both market/sponsor signatures. Ordinary growth uses actual
Rent::get, signed System transfer, AccountInfo::resize, bound refund,
surplus preservation and exact post-lamport checks. Collateral validates
the actual two vaults and external token account and verifies exact
post-CPI balances and floors. All errors propagate to runtime rollback.
No arbitrary replacement or new default dispatch. The isolated
entrypoint accepts only this subset, not trade/claim/passive routes yet.
A dedicated signed funded fixture and exact ELF verification remain
required before claiming live resize or token CPI evidence.

## Signed active trades and individual claims

Exact head da60eff passed all seven PR workflows, clean independent
review and the isolated funded maker lifecycle (run 48281183378).
That fixture verified signed growth from 404 to 476 to 524 bytes,
shrink to 476, sponsor rent debits/refund, preserved 37 donated
lamports, SPL deposit/withdrawal and negative cases.

Extend the isolated processor with opcodes 50/51 (active ASK/BID
fill, limit, growth cap) and 52 (seat, generation, epoch). The twelve
account ABI binds both mints/vaults, both actor token accounts, signer,
vault PDA, token program and distinct bound sponsor/System program.
State derives exact payout asset/amount; preflight checks both observed
vaults and external balances; actual System resize/refund and checked
SPL CPIs occur atomically with exact post-balance verification.
The funded fixture exercises both sides, epoch reuse, trade growth
and shrink, individual claim refunds, capped growth, replay and late
transaction failure after real resize and token CPIs. Expected sizes
524 -> 636 -> 620 (ask) and 668 -> 636 -> 620 (bid with reuse).
These extended results are pending. No default routing or production
authorization. Batch payout and passive/mixed runtime remain.

The cc2c987 isolated funded run 48304242442 reached the late-trade
simulation: System CPI, both SPL CPIs and the indexed trade returned
success (38,728 program CU in that simulation); the deliberate empty-
account invalid opcode returned NotEnoughAccountKeys rather than
InvalidInstructionData. Correct the expected second-instruction error
for both late-failure cases. This is a fixture assertion correction,
not a successful finalized late-failure receipt yet. Main Verification
also stopped at one rustfmt hunk, corrected here. Independent review
of cc2c987 reported no major issues. Existing funded layout-6 and
empirical paired regression workflows passed.

## Signed indexed batch payout

Add isolated opcode 59 (one to six claims). Authenticate the common
market, mint/vault graph, PDA, sponsor, System and Token programs;
require each maker signature and validate each destination against
the signed maker and declared asset. Repeated owners are permitted
for multiple epochs; shared-account aliases and duplicate destinations
are rejected. Derive all payouts and per-claim floors from indexed
state, commit a single shrink/refund, perform checked SPL CPIs and
verify every observed destination and both vault balances. Any failure
propagates to transaction rollback. Extend funded fixture with a
same-maker two-asset two-epoch batch, invalid last claim, late
instruction failure, successful refund and replay. Expected pending
780 bytes and paid 764 bytes (one shared pending row removed).
No funded proof of this new path yet. Six-claim multi-maker packet,
CU and runtime bounds still require measurement. Default unchanged.

## Signed passive and mixed runtime

03ede46 passed isolated funded run 48308630516: signed active
trades, individual claims, mixed-asset batch payout, epoch reuse,
replay and finalized late rollback. Independent review was clean;
Main Verification stopped at three rustfmt hunks, corrected in
b39874b.

Extend the isolated twelve-account settlement ABI with range open
(53, index/generation/lower/upper/liquidity/cap), redeem (54,
index/generation), passive BUY/SELL (55/56, gross/min/cap), and
mixed BUY/SELL (57/58, leg count, max input, min output, cap, then
kind/u64 quantity per leg). The common authenticated account graph
and actual vault observations apply to all routes. Range transitions
move only internal custody; trade routes share aggregate checked SPL
CPIs and post-balance checks, and the existing rent commit. The
fixture exercises range growth, mixed buy with one active and one
passive leg, late rollback, epoch payout, passive sell, redemption
and final free-custody withdrawal with mint conservation. Full
four-leg/eight-maker SBF heap/packet/CU limits still need funded
coverage; three maximum-size compact buffers in mixed execution
are not yet profiled. New paths pending exact-head verification.
No default activation or production deployment.

## Eight-maker funded diagnostic

bd1a463 passed isolated funded runtime run 48310139211 and clean
independent review. Finalized transaction CU: ASK 41922, BID 42590,
two-claim batch 27053, LP open 49606, mixed buy 66181, passive sell
45568, LP redemption 24052. These are not paired acceptance results;
the AccountInfo adapter and repeated validation remain expensive.
f4cf3a0 corrects the one CI rustfmt hunk.

Add a second isolated workflow lane for eight funded makers, bundled
registration/deposit/place, signed full fill, six-then-two claims,
invalid last claim rollback, exact external token conservation and
rent debits/refunds. Expected market bytes 1364 resting, 1812 pending,
1716 after six claims, 1684 paid; vaults add 330 bytes. A real signed
lookup table is created/extended to support the six-owner transaction
packet; table allocation/rent and both setup receipts are explicitly
recorded, included in lifecycle cost and separate from market/vault
footprint. No fabricated lookup table or unsigned payouts. Report
actual transaction bytes, CU, fees and rent; no performance gate
relaxation and no Manifest acceptance claim. New lane pending CI.

## First funded eight-maker result and geometry optimization

Exact head 33feea7 passed both indexed funded lanes (48316353929),
all seven PR workflows and clean independent review. Actual
market+vault footprint/rent: resting 1694 bytes / 10556240 lamports,
pending 2142 / 12832080, six paid 2046 / 12344400, paid 2014 /
12181840. The observed final pending-row refund was 650240 lamports
across eight claims. Execute 90196 CU, batch six 45688, batch two
30976; settlement 166860 CU / 65000 lamports / 2234 wire bytes,
max packet 973. Full successful lifecycle including real ALT setup
599628 CU / 230000 lamports / 11431 wire bytes / 16 transactions.
ALT create+extend 21586 CU / 10000 lamports / 1128 wire bytes.
ALT allocation/rent remains separate from reported market footprint.
The storage target is reached at resting/paid but not at pending,
and compute/fees are far above the default layout-6 and Manifest
reference. No claim of competitive acceptance.

Replace repeated per-edit full structural reloads during active
execution with a private transition-scoped geometry cursor. It
copies masks/starts from the authenticated initial view, updates
only suffix starts after insert/delete, and skips absent epoch rows
when clearing reusable slots. The public edit API still checks the
serialized header, and the final active transition reloads and
reconciles the entire resulting financial state. No rent, token,
custody, price or replay checks are removed. Add differential cursor
geometry and error-atomicity tests across every section and high
logical slots; existing active differential tests remain. Exact-head
funded CU measurement pending. Default dispatch unchanged.

## Reconciliation scan reduction

Apply the two exact fbecf0d rustfmt corrections. Avoid the redundant
all-record zero scan when journal/pending/range reconciliation and
ordinary seat/order reconciliation already visit every occupied record
through checked row lookup. Standalone journal validation still checks
all occupied seat/order records for zero rows. Walk occupied order bits
rather than empty logical slots, detect duplicate sequences against only
previously encountered orders, and reuse the recorded locks from the
initial seat pass instead of re-reading seats. The rent planner retains
full before/after financial reconciliation; no authorization or economic
invariants are waived. Add zero-present record corruption coverage for
all nine sections. Exact-head funded performance and CI remain pending.

## Follow-up optimization after PR 91

PR 91 merged at 3f333aa with both funded lanes and all seven PR
checks passing at 01c7376. Exact-head isolated eight-maker settlement
151413 CU (execute 67955, six claims 48894, two claims 34564);
full successful lifecycle 564883 CU / 230000 lamports. Resting
market/vault footprint 1694 B / 10556240 lamports, pending 2142 B,
paid 2014 B. No default activation; #87 remains open.

First follow-up: combine batch claim mutation and rent planning
in a checked state transition. Compute the refund before any state
write; verify sponsor, ordinary custody, journal, actual rent
observations and checked recipient balances. Reuse the resulting
private runtime rent plan rather than running general rent planning
over both states again. General rent planner remains fully validating.
The specialized transition cannot accept arbitrary replacement bytes.
Add exact byte/payout/rent parity and atomic error tests for wrong
sponsor, underfunded market and refund overflow. Extend funded
workflow to main and the optimization branch. New measurements pending.

Remaining: optimize native adapter and active execution, reduce
signature/packet/fee overhead with explicit accounting, compact
pending/paid states without weakening replay safety, SDK integration,
four-leg/eight-maker funded limits, and unchanged 20-trial five-workload
paired acceptance. Default activation only after verified targets.

## Active execution rent-plan reuse (PR 92)

Funded predecessor 4512c9e (run 48341655223) passed both lanes:
execute 58910 CU, six claims 33038, two claims 18661, settlement
110609 CU, lifecycle 442295 CU. Against merged 01c7376 this is
26.9% lower settlement CU; fees and footprint unchanged. The negative
sponsor fixture was corrected at d21d43f; Main Verification passed.
These measurements are isolated diagnostics, not paired acceptance.

Reuse the already fully reconciled old and staged active states for
rent planning inside the checked active transition. Keep the general
rent planner fully validating; the private helper is only called
after both reconciliations. Growth caps, sponsor binding/signature,
actual minimum/balance arithmetic and prewrite failure atomicity
remain unchanged. The isolated runtime consumes the resulting plan,
retaining account authentication and actual CPI/postbalance checks.
Differential ASK/BID partial and multitick tests compare exact state,
payout and rent results, including invalid sponsor, underfunded
market and unauthorized growth. Mixed/passive/ordinary routes retain
their current rent path. No default activation. New funded data pending.

## Fee-payer and seeded-vault diagnostic (PR 92)

The e2b5576 active-rent change passed Main Verification and clean
independent review, but core PR Gate found a partially moved epoch
vector in its new differential test. 0294b95 borrows both vectors;
no runtime logic changed. Exact-head verification pending.

Add a third funded lane using the same eight-maker signed ABI:
rent sponsor is also transaction fee payer, and both SPL vaults
are created with payer-derived seeds and the unchanged vault PDA
token authority. Keep all eight maker signatures, taker signature,
market initialization signature, growth authorization, actual ALT
provisioning and account-graph checks. Distinct sponsor baseline
remains. Verify signer counts and real finalized fees, actual
rent/token conservation and failed-batch rollback. When sponsor is
payer, record both its raw lamport balance and a separate market
rent ledger that adds back observed transaction fees (including
failed transactions) and actual ALT rent; never treat fees as rent
refunds. No public RPC or SDK/default change.

Projected successful lifecycle fee savings: 60000 lamports
(230000 to 170000) from 12 eliminated redundant signatures:
2 vaults, 1 initialization, 8 maker bundles, 1 trade. Settlement
fees projected 65000 to 60000. These are not measurements or
acceptance; six independent maker signatures remain mandatory.
ALT rent/setup remains separately accounted. The original fixture
and fee variant have separate runners and exact-head artifacts.

## Isolated native indexed backend

bab61d7 passed all seven PR checks, independent review and all
three funded lanes (48346511327). Separate-sponsor settlement
107308 CU / 65000 lamports; co-sponsor seeded settlement 107304
CU / 60000 lamports / 2136 wire bytes. Successful lifecycle
452426 CU / 170000 lamports / 10480 wire bytes in fee lane;
failed batch separately 19503 CU / 35000 lamports. Resting
1694 B, pending 2142 B, paid 2014 B unchanged.

Port the isolated indexed instruction graph to Pinocchio 0.10.2,
using the existing dependency's checked AccountView borrow/resize
API, actual runtime Rent, checked native System transfer and SPL
TransferChecked, with stack-bounded PDA signer seeds. Preserve
account aliases, exact lengths, owner/signer/writable/executable
checks, token balances, growth cap, refunds and error mapping.
No raw-pointer adapter, unchecked resizing or arbitrary replacement
bytes. Same shared indexed financial state machine and instruction
formats. The initial separate native module deliberately mirrors
the AccountInfo control for independent comparison; consolidate
common runtime checks only after verified parity. Isolated feature
m87-native-indexed-probe cannot be combined with default entrypoints.
Funded matrix now runs all three fixtures on both backends, using
separate exact-head artifacts. Native SBF build, funded parity and
CU improvements not yet verified. No default dispatch change.

## First native funded result and parity fixture correction

At f5e65bd, both native eight-maker lanes and all three AccountInfo
lanes passed (48353696688). Native fee lane 87942 settlement CU
(47034 execute, 25927 batch six, 14981 batch two), lifecycle
375708 CU, versus same-head AccountInfo 111804 and 470426 CU.
Fees 60000 settlement and 170000 lifecycle, footprints unchanged.
Native full lifecycle aborted in simulation at the deliberately
invalid opcode-255 rollback sentinel (InvalidInstructionData vs
NotEnoughAccountKeys on the codec control). Replace all four
sentinels with supported register opcode 12 lacking accounts,
which both ordinary handlers reject as NotEnoughAccountKeys.
Exact error and rollback checks retained; apply 13 rustfmt hunks.
Independent review finding 4860246355 addressed; rerun pending.
No default change or competitive acceptance.

## Native parity verified and cached canonical authority

f111784 passed all six funded lanes (48359255449), including
four finalized late-failure rollback receipts in the native runtime.
Exact-head Main Verification and core PR Gate technical job passed;
independent review clean. The prior rollback thread was resolved
after confirming funded evidence. Native fee-optimized settlement
92442 CU (48534 execute, 27427 batch six, 16481 batch two),
393708 lifecycle CU; fees 60000/170000 lamports. The earlier
native 87942 CU was one diagnostic, not a median; differences
between random market keys may include canonical PDA search cost.

Native initializer still performs canonical PDA search and only
initializes a zeroed, owned signed market. Layout 7's bump and
authority fields are immutable in checked state transitions. No
migration/replacement instruction exists. For subsequent collateral,
settlement and batch paths use create_program_address with the stored
bump, after ownership and layout binding validation, and continue
checking derived/persisted/supplied authority and exact vault fields.
This avoids repeated variable-length bump searches without trusting
instruction-supplied bumps. AccountInfo control remains unchanged.
Funded snapshots now verify the canonical bump and bound authority,
record the bump in reports, and include a signed substituted-authority
rejection and exact rollback. New CI, review and measurements pending.
No default activation.

## Native direct active staging

9958b53 passed all seven PR checks, clean independent review and
all six funded lanes (48362657463). Native fee lane 88059 settlement
CU, 380589 lifecycle CU; same-head AccountInfo 120804 / 506426.
Native settlement fees 60000 and lifecycle fees 170000 lamports.
All wrong-authority and rollback checks passed.

Split active matching into immutable-source staging and a checked
copy-back wrapper. Existing state APIs and mixed routes retain their
behavior, full pre/post reconciliation and failure atomicity. Native
standalone active instructions now borrow the authenticated account
and stage directly into one 6100-byte buffer; release the borrow
before resizing or CPI. Avoid extra full-sized allocation and
copy-back. Walk only occupied orders on the requested side. Enable
the existing default hot-ask-prefix-fast state feature in the
isolated native backend (AccountInfo control retains its feature
set). Extend existing differential tests to compare direct staging,
rent plans and wrong-sponsor rejection. Exact-head verification pending.

Pending footprint remains 2142 B. Removing redundant pending debit
rows could theoretically save 128 B at eight makers but would require
a separately versioned representation and deriving per-seat liabilities
from historical epochs; no such change is made. Preserve full owner
binding, generation, claimed bits, prices and financial reconciliation.
Do not claim a pending footprint reduction before funded evidence.

## Explicit derived-pending layout candidate

41b6280 passed all seven PR workflows, six funded lanes and independent
review. Native fee lane 81384 settlement CU (40402 execute, 25962
batch six, 15020 batch two), 369414 lifecycle CU, 60000/170000
lamports. AccountInfo control 107319 settlement CU. Not paired
acceptance.

Introduce opt-in layout 8, accepted by the indexed state loader
alongside unchanged layout 7. The signed isolated native initializer
selects the tag explicitly; no live migration or default change.
Layout 8 forbids a persisted pending section, instead derives checked
per-seat debits from the authenticated unclaimed epoch rosters.
Preserve every owner/generation/sequence/weight/spent/payout/fee field,
claimed bits, aggregate credit/debit counters, active and LP checks.
The independent per-seat persisted debit redundancy is intentionally
removed only in layout 8, not the aggregate reconciliation. Layout 7
still checks its pending rows against the roster-derived totals.
Batch claims reuse reconciled derived totals in both layouts; layout 8
does not compact pending rows. Single claims use the same checked
batch transition. Active fills retain checked per-seat debit arithmetic.
Differential eight-maker and mixed-asset/epoch/live-LP batch tests,
replay, forbidden pending row and malformed mask coverage. New seventh
funded lane uses explicit layout 8 and fee-optimized setup, verifies
unchanged 1684-byte market during pending and paid states, exact rent
and token conservation, rollback, and zero pending mask. Projected
market+vault pending footprint 2014 B vs 2142 B, not yet measured.
No production deployment or migration. CI/review pending.

## Layout-8 funded evidence and full lifecycle lane

995689e passed all seven funded lanes (48390103284), clean
independent review. Layout 8 fee lane: 75395 settlement CU
(36689 execute, 24412 batch six, 14294 batch two), 364127
lifecycle CU; same-head layout 7 native 80054 / 370365 CU.
Settlement and successful lifecycle fees 60000 / 170000
lamports; failure 12395 CU / 35000 lamports separately.
Actual market+vault footprints 1694 resting, 2014 pending,
2014 paid B; rent 10556240 resting and 12181840 pending/paid
lamports. ALT allocation/rent excluded from those footprints.
This meets the eight-maker market/vault storage diagnostic
target, not paired Manifest acceptance. Main Verification and
PR Gate failed five rustfmt hunks; 17993ba applies them.

Add an eighth funded lane for full native layout-8 lifecycle,
retaining old controls. Explicitly check tag and absent pending
mask, known sizes at every snapshot, signed ASK/BID, single and
mixed-asset multi-epoch batch claims, replay, rent surplus, and
late rollback. The mixed route exercises one active plus three
passive legs (four-leg bound), with segment-specific fee
rounding accounted for; the old two-leg controls remain unchanged.
Full lifecycle result and exact-head core tests pending. This is
a single-maker live-range fixture, not the eight-maker/live-LP
four-leg acceptance workload. No migration/default change.

## Direct fixed-length native batch claim

d91b2c0 passed Main Verification and independent review; eight-lane
funded workflow and remaining PR checks still running at this change.
For layout 8 only, authenticate against the borrowed actual market
then run the shared fully checked batch/rent transition in the
program-owned writable account. No allocation of a market-sized
copy, no copy-back and no resize. Check exact unchanged length,
zero rent movement, observed balances and exemption. Release all
account borrows before CPI. Preserve the layout-7 copy/compaction
path, signed claim and destination binding, journal/ordinary
reconciliation, per-step floors, checked amounts and exact token
postbalances. Any error after mutation depends on runtime atomic
rollback, as existing late-CPI failures do. The full lifecycle fixture
now swaps the two payout asset tags and matching distinct valid
destination accounts; state claims succeed but payout-asset checks
must fail before token CPI. Verify finalized error, exact market hash,
sponsor rent and token balances. Prior four-lane late rollback checks
remain. New funded verification pending; no default change.

## Direct claim funded result and four-leg fee expectation correction

6ed0b7b seven of eight funded lanes passed (48397090105).
Layout 8 settlement 75043 CU (36689 execute, 24236 batch six,
14118 batch two), lifecycle 360775 CU, fees 60000/170000.
The full derived lifecycle reached successful range redemption,
then failed the final expected protocol-fee assertion, as did
its predecessor. Passive fees use ceil rounding and accrue to
LP positions, redeemed with principal; splitting passive legs
cannot reduce the protocol's three quote atoms from active fills.
Restore exact final protocol balances [2,3] for both layouts.
No runtime or financial checks relaxed. Full funded rerun pending.

## Claimant-funded settlement diagnostic

7da852b passed all eight funded lanes (48399235065), including
four-leg mixed buy (55150 CU), wrong-asset rollback (8709 CU)
and final LP withdrawal. Layout 8 settlement 75043 CU, lifecycle
360775 CU, fees 60000/170000. Main Verification and PR Gate passed;
empirical paired workflow still running at inspection.
For the derived fee lane only, choose an already-required claimant
as fee payer for each batch, including the failed batch. Preserve
all eight owner signatures, sponsor identity, token destinations,
ALT and rent checks. Record actual fee payer per receipt and normalize
sponsor rent ledger using only fees actually paid by sponsor.
Expected successful settlement fees 50000, lifecycle 160000 lamports;
not measured yet. Other lanes unchanged. No runtime or default change.

## Bundled seeded vault setup

75adf44 passed all eight funded lanes (48401483922) and all seven
PR workflows, no unresolved review threads. The funded fixture
asserts 160000 successful lifecycle fees and ten settlement
signatures (50000 lamports at the fixture fee rate).
For layout 8 fee diagnostic only, bundle both seeded vault creates
and SPL initializations into one signed transaction, as in the
existing integrated setup planner. Preserve distinct vault addresses,
canonical authority, rent funding, exact signer count and packet
bound. Expected lifecycle fee 155000 lamports; settlement unchanged.
New funded verification pending. No runtime or default change.

## Atomic lookup table setup diagnostic

5263209 passed all eight funded lanes (48449251966) and seven PR
workflows; asserted successful lifecycle fees 155000 lamports.
Bundle ALT creation and extension in one transaction in the derived
fee lane only. Preserve finalized lookup readback, actual rent,
packet bound, signed authority and all settlement signatures.
Expected lifecycle fees 150000 lamports, settlement 50000 unchanged.
Fresh funded verification required; no default or runtime change.

## Paired maker setup diagnostic

95f78b7 passed eight funded lanes (48452306069) and seven PR
workflows, no unresolved review threads. Successful lifecycle
fees 150000 lamports. Bundle two makers' existing register,
deposit and place sequences per transaction in layout-8 fee lane.
Each maker still signs and the shared rent sponsor signs once
per pair. Four setup transactions instead of eight; expected
130000 lifecycle fees, settlement unchanged. Existing packet
bound, exact rent and token conservation assertions retained.
Fresh funded verification required; no runtime/default change.

## Lookup-assisted four-maker setup diagnostic

 d75c23a passed all eight funded lanes (48480861533) and seven PR
workflows, no unresolved review threads. Verified lifecycle fees
130000 lamports. Provision the finalized lookup table before maker
setup, include eight maker base destinations in the derived fee lane,
and group four makers per transaction using that table. Every owner
and sponsor still signs; expected two setup transactions and 120000
lifecycle fees. Sponsor baseline is observed after lookup provisioning
and normalized against actual lookup rent and fees. Other lanes retain
individual or paired setup as applicable (individual for non-derived).
Larger ALT rent is reported separately, not a capital-efficiency win.
Packet and compute bounds, actual signed execution and exact rent and
conservation checks must pass before accepting the change. No runtime
or default activation. Fresh verification pending.

## Bulk active epoch roster staging

02b0991 passed all eight funded lanes (48484381288) and seven PR
workflows, no unresolved review threads; lifecycle fees 120000.
Replace per-maker epoch roster insertion in staged active execution
with one rank-ordered section insertion per tick. Check slot geometry,
mask, duplicate seat, row presence and capacity before writing.
Retain full pre/post reconciliation and existing differential tests;
no account format, custody, fee or default change. Fresh funded
measurements and independent review pending.
