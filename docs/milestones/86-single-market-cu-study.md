# M86 — Single-market CU architecture study

Status: research and proposed experiments, not a release result. Source snapshot:
Hybrid `be694b5bb0701a440f16ed3125789c46f899be7d`; Manifest `d04b7aa90b098ba64ebcdf398e9a24d89a9114d8`.
Preserve all M86 gates, all supported Hybrid features, exact economic/security
semantics and the M85 dependency. Do not substitute a stripped market for
the feature-complete protocol or merge based on this study.

## Measured baseline and target

Same pinned Agave v4.3.0/Surfpool 1.8.0, trial 0, exact funded signed receipts,
external wallet maker payouts. The primary Hybrid fee is 100 bps, Manifest
zero; direct diagnostic uses the same fee as lazy. Direct, lazy, eager,
Manifest are separate fixtures with identical actor keys/order economics but
different market keys and mints; PDA bump variation confounds causal attribution.
The primary setup is seeded on Hybrid; signed setup must be included for final
acceptance. These are observations, not distributions.

| Case | Path | Execute CU | All payout CU | Settlement CU | Lifecycle CU | Final lamports |
|---|---|---:|---:|---:|---:|---:|
| 1 | Lazy | 64029 | 25894 | 89923 | 135152 | 40162480 |
| 1 | Direct | 60279 | 19080 | 79359 | 141088 | 37439600 |
| 1 | Manifest | 8599 | 3253 | 11852 | 41618 | 6553200 |
| 8 | Lazy | 96593 | 302836 | 399429 | 714801 | 48696880 |
| 8 | Direct | 102503 | 167640 | 270143 | 660515 | 45974000 |
| 8 | Manifest | 15136 | 26222 | 41358 | 137262 | 12242800 |

Evidence: [case 1](https://github.com/en0ma/hybrid/actions/runs/46199301912/job/141147674163)
and [case 8](https://github.com/en0ma/hybrid/actions/runs/46199301912/job/141147674255).
Observed direct improvement 11.7%/32.4% in settlement, still 6.70x/6.53x
Manifest. Direct execution actually costs more at eight makers in this
observation. One-maker lifecycle worsens. Eight-maker average direct payout
20,955 CU vs Manifest 3,277.75 CU. No competitive wins.

Provisional engineering budgets (not observed): 1 maker execution <= 7800,
payout <= 2800, total <= 10600; 8 maker execution <= 14500, all payouts <=
22700, total <= 37200. At 10% lower than same-run Manifest the exact
illustrative integer ceilings are 10666 and 37222. Final gate remains
concurrent median/p95 from at least 20 randomized paired fixtures per case;
do not use these constants as acceptance. Also test single-market partial
fill/cancel/replace, BID, mixed active/passive, and historical lazy liabilities.

## Source comparison

Manifest pinned source:
- [entrypoint](https://github.com/Bonasa-Tech/manifest/blob/d04b7aa90b098ba64ebcdf398e9a24d89a9114d8/programs/manifest/src/lib.rs)
  uses Pinocchio AccountView/entrypoint.
- [market](https://github.com/Bonasa-Tech/manifest/blob/d04b7aa90b098ba64ebcdf398e9a24d89a9114d8/programs/manifest/src/state/market.rs)
  has fixed market metadata, dynamic claimed seats/order nodes in one
  program-owned account; stores both vault addresses and bumps.
- [loaders](https://github.com/Bonasa-Tech/manifest/blob/d04b7aa90b098ba64ebcdf398e9a24d89a9114d8/programs/manifest/src/validation/loaders.rs)
  authenticate token accounts against fixed market metadata; classic SPL
  swap does not need mint accounts in the transaction.
- [swap](https://github.com/Bonasa-Tech/manifest/blob/d04b7aa90b098ba64ebcdf398e9a24d89a9114d8/programs/manifest/src/program/processor/swap.rs)
  uses existing or temporary seat, matches IOC, directly credits internal
  seats, transfers classic SPL tokens using transfer, signs using stored
  vault bump, releases temporary seat. Its direct exact-out contract has
  documented caller validation limitations; preserve Hybrid's stronger
  exact fill/limit checks, do not weaken them to copy Manifest.
- [withdraw](https://github.com/Bonasa-Tech/manifest/blob/d04b7aa90b098ba64ebcdf398e9a24d89a9114d8/programs/manifest/src/program/processor/withdraw.rs)
  locates seat (optional verified index hint), debits ledger and sends
  classic SPL transfer signed by vault itself with stored bump.

Hybrid direct opcode 48 uses Solana AccountInfo, separate market/custody/
reserve/book/owner/maker-balance accounts. For N makers there are N+4
explicit find_program_address calls on the path (head, custody, reserve,
authority, N makers), plus signed CPI's own seed verification. Opcode 14
withdraw explicitly finds custody, maker balance and vault authority
again; aggregate guarded markets require extra verification before/after.
Existing lazy path also creates epoch and commits proof root. Current
direct path calls general allocate_ask (5 u128 divisions per row,
two cumulative endpoint recomputations), allocates several Vecs,
decodes both book/owner pages, rewrites pages/market/custody/reserve and
maker balances, executes two transfer_checked CPIs. One external payout
adds another transfer_checked. Count of transfers is identical to
Manifest in one-maker ordinary two-transaction comparison. This is source
inspection; no exclusive CU claim for any operation. Even classic SPL
CPI costs must be measured, not assumed.

Current one-maker direct settlement account-key max 17 vs Manifest 10;
settlement packet bytes 1177 vs 849; eight-maker 4810 vs 3558.
Manifest architecture reduces repeated account validation/serialization
and address searches; its own tree matching is not free. Pinocchio alone
cannot be assumed to achieve 7x reduction. Lower-level runtime API,
state locality, exact bounded math, authenticated PDA caching and CPI
design must be evaluated together. Do not fork Manifest code blindly.

## P0: instrument first; publish a cost ledger

Create a compile-time profiling feature, separate profiled ELF SHA from
production default; use remaining-CU syscall checkpoints around entry,
account authentication (each PDA derivation separately), book decode,
price and pro-rata, maker read/write, aggregate reserve checks, each SPL
CPI, mutation/store, and return. Profile opcode 14 and 40 as well as
41,48 and legacy 16. Inspect nested runtime invocation consumption logs.
Measure marker overhead using adjacent markers. Log raw intervals and
reconcile sum to whole transaction; do not add nested CPI cost twice.
Run equivalent uninstrumented transactions for actual competition.
Pin keys/market/fixture and run alternatives on isolated fresh banks
with same market keys, mint keys and actor keys, not by cherry picking
bumps. Keep old artifacts, actual wire/fees, success and rejection logs.
Do not run full 100-case distribution while exploratory candidates lose.

First characterize classic SPL transfer and transfer_checked with
same accounts/signers/amount, signed versus unsigned CPI, entrypoint/
account count overhead and canonical derivation attempts by bump.
Do not treat a standalone token transaction as CPI cost. Collect
success and failed-withdraw CU; prove lower bound for remaining work.
Report separate inclusive/exclusive costs, repeated measures, uncertainty.
If measured unavoidable SPL+runtime cost exceeds the proposed ceiling,
redesign rather than pretend a target is proven.

## P1: equivalent classic SPL and authenticated PDA fast path

1. Use fixed canonical address bindings established by signed creation,
   and persisted canonical bumps with checked one-shot address
   verification rather than repeated search. Canonicality proved during
   trusted creation; reject attacker-selected/noncanonical bumps, wrong
   market/owner/type/key, forged or migrated fields. Legacy existing
   balances have stored bumps but verify initialization/history and
   compatibility before trusting them. For new market version persist
   authenticated vault authority bump, head/reserve bindings. Revalidate
   identities, owner and immutable fields; never trust an unowned byte
   array or caller-supplied bump. Compare fixed fixtures and adverse bumps.
2. Classic SPL-only transfer may replace transfer_checked only if
   authenticated source/destination mint, token program, decimals,
   vault/authority, signer and amount checks provide equivalent
   security. Explicitly reject unsupported Token-2022/extensions,
   wrong token account types/native/frozen cases per existing policy,
   aliasing and mint substitution. Preserve checked path when required.
   Do not assume all existing token semantics equivalent without tests.
3. Optimize payout first: 19080 CU vs 3253 single-maker; many makers
   multiply the gap. In-place checked ledger updates, fixed bindings,
   minimal account roster, no needless heap buffers/full account rewrite.
   Preserve old pending epoch credits and fees, checked debit, replay,
   SPL rollback and destination owner/signature.

## P2: hot path math and account locality

Use exact existing pro-rata semantics. For one authenticated weight,
allocation is exactly fill/proceeds/fee (no division); validate nonzero
weight and bounds. For all-fill rosters base allocation equals weight,
carry previous proceeds/fee prefix instead of recomputing prior
division. General partial allocation retains checked cumulative math;
differential fuzz full u64 bounds, zero fills, odd rosters, fractional
prices, overflow and rounding. Never special-case price=1 benchmark.

Prototype bounded in-place byte views, proven alignment/length and
borrow discipline; don't rewrite immutable headers or unused page tails.
Persist sufficient authenticated indices/links to avoid scanning unrelated
orders; mutation checks maintain validated invariants. Compare exact
bytes, order priority, linked page integrity, full/partial fills, no
stale indexes/owner substitutions. No unchecked unsafe casting.

If P1/P2 cannot reach target, build a separate feature-complete V2
single-market hot-state design: authenticated fixed market header with
mint/vault keys and bumps, custody totals, fee and aggregate liability
fields; dynamic compact book + indexed maker seats, same account or
bounded extension pages. This replaces repeated per-maker PDA/sidecar
lookups for hot work with authenticated indexed ledger references
(owner and market checks, generation/version tags against stale hints).
Keep passive position/boundary and frozen epoch extension state when
needed, with authoritative aggregate coverage in hot state. Do not
move security checks off-chain or ignore allocated extension state.
Maintain parallel legacy ABI, migration/versioning and safe recovery.
Measure write-lock contention/throughput separately; one huge writable
market can limit concurrency, so evaluate tradeoff before adoption.

## P3: low-overhead runtime

Prototype Pinocchio AccountView and CPI adapter on isolated candidate
branch with fixed account ABI and reference differential tests against
existing Solana AccountInfo handlers. Use safe supported API (no raw
syscall or unchecked pointer shortcut to bypass checks). Validate pinned
Agave compatibility, allocator, borrow aliasing, duplicate account metas,
CPI error propagation and SBF build/ELF. Port narrow payout then trade,
not every feature blindly. Consider common validated account abstractions
to preserve lazy/passive handlers. Measure instruction receipts before
choosing; maintain exact semantics even with alternate entrypoint.

## P4: full payout architecture and feature preservation

Keep one signed withdrawal per maker for apples-to-apples first target.
Optional batched claims/payouts may amortize verification and transaction
fees, or authorized automatic settlement to an explicitly bound maker
wallet; do not silently remove signer authorization, alter payout
timing/availability, custody/fee policy, or replace measured external
payout with internal credit. Report any alternative separately with
complete fee, wire, rent, external payout and failure/recovery cost.
Classic one-maker currently uses 3 SPL transfers across 2 transactions,
so batching alone is unlikely to deliver required CU reduction.
For lazy proofs retain immutable roots, pro-rata allocations, domain,
claim bitmap/replay, all cross-epoch and aggregate liabilities. Profile
batched proofs/claims with historical mixed epochs. For compressed
passive/hybrid benchmark independently, include boundary/price crossing
and real signed position open/close. Use feature-complete market
configuration with passive/lazy capability enabled; no special benchmark
only instruction or reduced feature acceptance.

## Decision gates

P0: obtain measured stage CU ledger and minimal CPI/runtime costs.
P1: payout < concurrent Manifest payout (or quantify why not) with
hostile SBF tests; run paired funded smoke.
P2/P3: same economic execution including full external settlement
beats Manifest across single market one/eight and partial workloads;
if not, publish failing result and revise design.
P4: preserve all differentiated paths and their funded regression
contracts, all five original workloads, 20 trials each, signed setup,
end-to-end CU/fees/bytes/rent, independent audit, explicit approval.
No public activation or reduction of existing M86 security gates.

Next deliverable: P0 profiling harness plus pinned same-key isolated
comparison, and payout microbenchmark. Existing be694b5 direct rollback
tests must pass and P1 review finding resolved before further public
candidate code. This study is staged separately to avoid invalidating
current exact-head CI; no program changes, no runtime test claim.

## First profiling experiment

Separate research branch, based on a0ed602 (active hostile test rustfmt
correction). Feature cu-profile adds compile-time-only checkpoint logging
to ordinary withdrawal 14 and direct execution 48. Default build has
no enabled logging. Each interval is inclusive of marker overhead and
nested CPI; adjacent entry/calibration marker estimates logging cost,
raw total remains authoritative and CPI not double counted. Finalized
receipt parser requires exact marker sequence and SPL nested consumption,
rejects missing/truncated logs. Dedicated push-triggered isolated local
Surfpool workflow uses same deterministic one-maker trial and all
original lazy/eager/direct diagnostics; profile ELF explicitly labeled,
never feeds competitive aggregate. No release build or public deployment.
Initial study is not yet a same-commit two-bank paired profiling experiment:
compare against prior trial-0 receipts cautiously; next add independently
fresh uninstrumented bank and exact identity checks, individual PDA
syscall and CPI microbenchmarks, then payout optimization. No local
Rust/SBF build. Research CI required.

## Verified profile and controlled PDA experiment

Run 46202662409 job 141158168252 passed. Instrumented direct execute
63,750 CU; withdrawal 21,531 CU. Book decode 6,448, compaction 4,025,
book writes 9,873 (20,346 total). Withdrawal custody 3,948, maker
6,808, authority 1,803 (12,559 inclusive; 58.3%), transfer section
3,140; actual nested SPL reported 105 CU in Surfpool (do not generalize
to validator execution). Each calibration 204 CU. Different eager
withdrawal custody 2,448 and maker 2,308, demonstrating bump-dependent
variation. Inclusive cost includes markers; not uninstrumented totals.

New research-only cu-cached-pda feature changes ONLY opcode 14 custody
and maker loaders to use their persisted canonical creation bumps with
one create_program_address, after owner/type/market/owner checks.
No changes to vault authority lookup, transfers, reserve, fees or
default builds. This relies on canonical initialization provenance;
a valid noncanonical program-owned account with a matching stored bump
would not be independently rejected. Do not promote before proving
canonical creation/mutation/migration invariants and adversarial SBF
coverage. Native key/bump substitution test added. CI matrix runs fresh
banks at the same exact commit, trial/key scheme: control, profile,
cached-pda. Comparison checks fixture addresses, toolchains, receipt
roster, wallet economics, footprint and final byte hashes if genesis
matches. Publish actual savings including negative results; not release
evidence. No local Rust or SBF validation. Active PR remains separate.

## Controlled PDA result and in-place book experiment

[Run 46204200178 comparison](https://github.com/en0ma/hybrid/actions/runs/46204200178/job/141164840203)
passed all three isolated builds and identity/economics/footprint checks.
Control execute/payout/settlement 60,275/19,085/79,360 CU;
cached PDA 60,275/13,081/73,356 CU, 6,004 CU savings (31.5% payout,
7.6% total). Manifest 8,599/3,253/11,852. No competitive win; canonical
provenance review still required. Next research feature cu-inplace-book
isolates existing standalone legacy ASK page/owner mutation, preserving
exact wire sizes, decoded link semantics, full zero-tail check, validated
price/sequence priority, nonzero owners, original direct same-tick/unique
maker checks, existing allocation, custody, reserve and SPL guarantees.
Borrow both pages exclusively, decode only live rows and validate all
fills before any writes, then forward compact only moved live rows,
update quantity fields and clear newly vacant slots. Release borrows
before CPI. Atomic rollback remains required; research-only, default
path unchanged. Differential native tests across all occupancies and
mixed fill patterns plus overfill and poisoned tails; exact-head isolated
fourth build measures same-key economic/byte evidence. No local build;
hostile real-SPL rollback and broader feature compatibility are still
required before promotion. No actual CU saving claimed yet.

## Staged classic SPL CPI comparison

Active a0ed602 core/SBF and empirical evidence passed; exact-head Codex
clean. Specific P1 rollback coverage thread resolved with test/job
evidence; rerun failed PR gate jobs 46202517495. No release acceptance.

Book experiment run 46205386682 still building. Stage this separate
child branch so it is not interrupted. Research-only cu-classic-cpi
selects existing classic SPL Transfer for opcode 14 and 48 only when
both token accounts are exact 165-byte classic initialized,
non-native, nondelegated, no-close-authority accounts, same supplied
authenticated mint; source authority matches; exact classic initialized
82-byte mint, matching decimals and valid option tags; no self-transfer,
zero amount, or unsupported token program. All other inputs retain
original TransferChecked. Keep all existing custody identity,
destination, signer, arithmetic, reserve and aggregate checks, account
roster and amounts. No ABI change. Native eligibility tests and a
fifth same-key isolated build compare exact receipt/economics and
report execute/payout/settlement CU deltas independently. The extra
eligibility checks may outweigh CPI savings; retain negative results.
Surfpool reports 105 nested SPL CU; real Agave SBF classic token
CPI comparison and malformed/frozen/native/delegate/authority rollback
tests are necessary before any promotion. This is not a Pinocchio
migration, no production or default build changes. No compilation
or measurement yet; promote for CI only after book experiment completes.

## Verified in-place book result and staged withdrawal field experiment

Run 46205386682 comparison job 141168634496 passed. Same-head control
execution/payout/settlement 60,234/19,085/79,319; in-place book
44,666/19,085/63,751, saving 15,568 CU (25.8% execution, 19.6% total).
Cached PDA same run 60,234/13,081/73,315. Manifest 8,599/3,253/11,852.
No competitive win. Native differential tests and controlled funded
identity/economics/footprint checks passed. Active PR a0ed602 all eight
workflows green, specific P1 review resolved. Classic CPI promoted
to research/m86-cu-profile at aec2468; separate verification pending.

Research-only cu-inplace-withdraw keeps existing authentication, checked
arithmetic, token CPI and guard; instead of serializing full ledgers after
CPI, acquire both mutable borrows and write only validated changed free
balance and custody total (legacy base offsets 80/176, quote 96/184).
Both lengths and asset checked before mutation; no unchecked casting,
no immutable header or locked-balance writes. Reference-byte parity
tests for both assets and malformed inputs. Staged separately while
classic comparison runs. Add standalone withdrawal field build and
combined cached-PDA + in-place-book + in-place-withdraw build, deliberately
exclude unverified classic CPI from combined. No additive savings claim:
combined must be measured on its own, with complete identical receipt
and state checks. Native/SBF execution not performed locally; require
candidate feature-specific hostile real-SPL and pending-epoch tests
before promotion. No ABI change or removal of any existing features.

## Classic CPI result and runtime/optimization-level probe

Run 46207727188 comparison job 141176940751 passed; classic
Transfer plus eligibility increases settlement from 79,319 to 79,817
CU (+498); execute +332 and payout +166. Retain TransferChecked.
Combined candidate 35d7cda promoted to research/m86-cu-profile.
Separate branch research/m86-pinocchio-probe starts a scoped runtime
experiment without changing the active PR or interrupting its
combined run. Pinned Manifest uses Pinocchio 0.10.2 and token 0.5.0
and default speed-oriented release opt level; Hybrid uses "z"
globally and for key packages. New optional research-only alternate
entrypoint implements ONLY unguarded legacy opcode 14 (reject all
other opcodes and guarded configurations). Same canonical PDA searches,
state codecs, checked debit, checked SPL CPI, full ledger encoding.
Pinocchio AccountView and safe checked CPI, no local unsafe cast.
This is NOT a full program, never deploy or use as competitive lifecycle.
Independent same-key seeded bank compares existing uninstrumented full
ELF, narrow Pinocchio ELF and existing full ELF compiled with only
opt-level "z" -> 3 (explicit build-time config diff; no budget change).
Both quote/base signed payouts, overdraw, substituted maker, missing
signature and frozen destination failures, complete per-transaction
account bytes, exact receipt fees/packet sizes and CU. Record actual
ELF sizes/hashes, config/lock hashes and toolchain. Scope is the runtime
and processor microbenchmark, not pure isolated entrypoint cost
because the narrow dispatcher differs and checks some stricter
fixture conditions. No release comparison or promotion; no local Rust
build. Optional dependency resolution and API compatibility require CI.
If successful next port full aggregate guard and add feature-complete
Pinocchio architecture before funded lifecycle comparison.

## Verified combined/runtime results and next controlled experiments

2026-11-29 UTC: [full combined comparison](https://github.com/en0ma/hybrid/actions/runs/46208911876/job/141180661179)
control 79,319 CU, combined 57,222 (44,666 execute +12,556 payout),
22,097 saved (27.9%); final account and wallet equivalence passed.
Partial withdrawal alone saves 550. Classic remains rejected (-498).
[Runtime probe](https://github.com/en0ma/hybrid/actions/runs/46209275564/job/141179854867)
control quote 17,586, speed 14,007, Pinocchio 13,559; all positive and
negative cases passed same-key rollback parity. Full speed ELF 473,960
bytes exceeds current 458,752-byte production ceiling; narrow Pinocchio
29,328-byte ELF is not a feature-complete comparison. No budget change.

Extend narrow Pinocchio probe with cached canonical bumps and partial
ledger writes in separate feature combinations, plus speed configuration.
Same canonical authority search, strict codecs, checked CPI and signed
negative/positive fixture; no new public instruction, no aggregate guard
port, no deploy. Cached provenance remains unproved for arbitrary
production state. Also add isolated full-program comparison of control,
combined, and speed-optimized combined with actual funded direct trade
and external wallet payout plus original lazy/Manifest benchmarks.
Exact-key economic and byte parity remains mandatory, actual ELF size
and over-budget condition reported. No additive savings inferred.
New changes are unverified until CI; no merge or production promotion.
Next architecture priority: authenticated versioned integrated market
hot state and indexed maker ledger, keeping all differentiated features
and guarded settlement. Do not compare withdrawal-only ELF as a complete
protocol.

## Verified speed experiment; integrated hot-state withdrawal

Run 46212376197 job 141190343291: combined-speed 41,932 CU
(32,525 execute, 9,407 payout), vs combined 57,222 and control 79,319;
ELF 483,360 > 458,752 budget by 24,608. No budget change.
Run 46212376106 job 141189440191: Pinocchio cached+field+speed
quote payout 9,968 CU, base 9,950; all six same-key legacy probe
modes passed. Still above Manifest and not production evidence.

New research/m86-hot-market branch: versioned 320-byte integrated
header with custody totals, lazy credits/debits, fee and passive
liabilities, vault/mint binding and authority bump/key; 72-byte
indexed seats with owner/generation, free and locked balances.
Exact size/version, owner, market identity, checked floor arithmetic,
both vault identities and actual before/after coverage, checked SPL
CPI, no unchecked casts or caller-selected bumps. Only two counters
change on withdrawal; historical liabilities untouched. Alternate
withdrawal-only Pinocchio ELF, eight accounts, explicit seat index and
generation. Unit tests cover stale/substituted hints, overflow/coverage
and exact field preservation. Independent seeded fixture with two
seats, nonzero aggregate liabilities, signed base/quote payouts and
failed overdraw, wrong signer, stale generation, wrong seat, invalid
index and frozen destination, full rollback and expected final bytes.
Size/speed builds compared on identical integrated fixtures. Do NOT
compare these as full lifecycle or attribute all changes to runtime;
fixture/ABI differs from prior legacy probe. No signed initializer,
seat lifecycle/uniqueness proof, book/trade, migration, claims or passive
handlers yet. Seeded binding provenance is not production proof.
No merge/deployment; fresh native and SBF evidence required. Next:
signed initialization and complete feature-preserving integration,
then actual trade and all external payout comparison.

## Signed market provenance and indexed seat lifecycle

Verified integrated run 46213240574 / compare 141192212813:
size 5,666 CU, speed 3,348 CU for either asset; historical Manifest
withdrawal 3,253 (95 CU gap). Seeded nonzero passive/lazy/fee liabilities
and adverse receipts verified; distinct fixture, not a competitive win.
New research-only opcode 47 initializes exact zero-filled rent-exempt
market signed by its keypair, authenticates canonical authority via
find_program_address, exact classic SPL mints and empty non-native,
nondelegated vaults, stores keys and canonical bump, no caller-selected
liabilities. Opcode 12 claims fixed-capacity seat with signed owner,
duplicate/occupied rejection, generation 1, no recycling. Opcode 13
credits exact authenticated seat and custody with signed TransferChecked,
pre/projected/post aggregate coverage. Existing withdrawal unchanged
in guarantees. Signed setup probe creates both vaults with System and
SPL InitializeAccount3, creates market and initializes atomically, tests
replay/duplicate owner/occupied seat, claims two seats, deposits actual
base/quote inventory then runs signed withdrawals/negative rollback.
Mints and maker source token wallets still seeded offline; no preseeded
market, custody, seat or vault balances in signed mode. Keep old seeded
liability probe as separate regression. Four arms compare exact matching
fixtures per pair, record actual signed setup receipt metrics, no fake
liabilities injected in signed mode. No trade, migration, seat recycle,
passive/epoch handlers or public activation. Require exact-head CI;
research-only, not production program or competitive lifecycle.

## Integrated ASK execution prototype

Signed run 46236571918 compare 141264923130 passed: speed market-init
8,820 CU, claim 873, deposit 3,064, payout 3,375. Seeded liability
regression passed. Next isolated integrated research layout explicitly
opts into 48-byte ASK row per seat (max 32), monotone sequence, same
tick only, one live order per maker. Preserve older withdrawal layout.
Signed place/cancel lock/unlock and sequence identity, on-chain full
roster sorted by sequence, existing cumulative pro-rata allocation,
100 bps fee, checked custody and liability floors, exact max-quote
limit and two checked SPL CPIs with actual post-CPI coverage. Native
partial fill/cancel/fee conservation test. Existing CI runs codec and
signed withdrawal regression; funded execution probe must be added
and verified before drawing compute conclusions. Not a complete book
replacement: multiple price levels, BID, multiple orders per seat,
lazy claims, passive paths and migration remain unimplemented in
this research ELF. Never deploy. No production or PR 86 changes.

## Funded paired integrated trade lane

22953ac exact-head run 46239906099 passed native integrated state tests
and four signed/seeded withdrawal regression lanes; funded trade not
executed by that run. New dedicated workflow runs signed market/vault
creation, maker claim, deposit, same-tick ASK placement, actual trade
and each external maker payout for 1 and 8 makers at original 100 atoms,
price 1 and original 100 bps fee; pinned Manifest full-fill comparison
uses the existing M84 parser and signed runner. Both size/speed builds
use identical deterministic fixture keys, signed receipts, exact
integrated ledger bytes after every successful stage, wallet and vault
conservation, rent footprint and transaction metrics. Price limit,
swapped vault and frozen outgoing token CPI are finalized negative
transactions with full observed-account rollback and CPI log ordering;
negative diagnostic receipts separate from successful lifecycle totals.
Shared fixture mints/source wallets seeded; actual market and vaults
created via signed instructions. Separate research comparison, not
acceptance of feature-complete M86; no deployment, no budget change.
Retain negative results and measure actual CU before optimizations.

## First funded competitive CU win; prefix arithmetic experiment

Exact b8dc417 comparison 46244214144 job 141290659422 passed.
Speed integrated 1 maker 7,313 execution +3,419 payout =10,732 CU
vs pinned Manifest 8,599+3,253=11,852 (-9.45%). Lifecycle 26,501
vs 43,118 CU; final 5,862,320 vs 6,553,200 lamports; settlement
989 vs 849 packet bytes, same 10,000 fees. Eight makers 19,034+
27,352=46,386 vs 15,136+26,222=41,358 (+12.16%); lifecycle
106,729 vs 137,262; final 10,129,520 vs 12,242,800 lamports;
4,230 vs 3,558 packet bytes, same 45,000 fees. All three negative
trade receipts passed rollback, including outgoing CPI after incoming
success. Research only: same tick ASK, one order per seat, trial 0;
no feature-complete or statistical M86 victory. No packet parity.

New optional hot-ask-prefix-fast feature isolates exact arithmetic
in the integrated research processor: reuse previous cumulative
proceeds/fee rather than repeat divisions, endpoints and equal
denominator fast paths, checked u64 multiplication with exact u128
fallback, singleton allocation. Preserve roster priority, fee, rounding,
overflow rejection and original allocation for default builds.
Differential native tests 8,192 reproducible trials across all 32
roster sizes, odd weights, partial/full fills, high u64 products,
invalid/overflow cases. CI compares size, speed, speed-fast at same
head for both workloads with exact receipt/state/rollback checks.
No claimed savings until measured. Next reduce packet bytes without
weakening mint/authority/aggregate coverage; preserve all differentiated
features and expand signed BID/multi-price/lazy/passive integration.

## Two funded ASK CU wins; compact classic-token ABI experiment

Exact a321549 run 46246855104 compare 141299481281 passed all
seven funded jobs, native 8,192 randomized differential allocations,
and signed/seeded withdrawal regression run 46246855084. Speed-fast
1 maker 6,386 execute +3,419 payout =9,805 CU vs 11,852 (-17.27%);
8 makers 12,547 execute +27,352 payout =39,899 vs 41,358 (-3.53%).
Original speed control 10,732/46,386; savings 927/6,487 CU.
Lifecycle 25,574/100,242 vs Manifest 43,118/137,262. Rent unchanged
5,862,320/10,129,520 vs 6,553,200/12,242,800; fees equal. Still
989/4,230 settlement packet bytes vs 849/3,558. Eight-maker target
37,200 not yet reached. Trial 0, restricted integrated ASK, not M86
acceptance.

New research feature cu-hot-compact-cpi adds explicit shorter account
roster for integrated trading layout ASK and withdrawal only. Existing
checked path remains available, initialization and deposits unchanged.
Classic SPL immutable mint decimals authenticated at signed init;
stored mint/vault/authority keys, token account owner/mint/authority
and state checks, both vault floors before/after, checked amount,
signer seeds and SPL Transfer enforcement remain. Omit two mint keys
from trade, one from each payout. No Token-2022 or public deployment.
The old legacy classic eligibility experiment regressed; this is
a different architecture with already-authenticated classic mint binding.
New wrong-mint taker token substitution negative across all builds,
existing limit/vault/frozen late CPI rollback tests. Size/speed/fast/
compact same-head paired comparisons require identical final account
bytes, economics, stages, fees; exact 66 + 33*n byte packet reduction
only for compact settlement. Expected 890/3,900 bytes still above
Manifest; further ABI improvement and full feature integration needed.
Actual CU, security parity on wider cases, and canonical signed
provenance require verification. No production change or budget increase.

## Compact packet result and two-sided market feature increment

Exact 9a17c32 funded run 46254569620 compare 141323698412 passed:
compact 1 maker 5,970 execute +3,303 payout=9,273 CU vs 11,852
(-21.76%), 8 makers 12,131+26,424=38,555 vs 41,358 (-6.78%).
Packets 890/3,900 vs 849/3,558, still +41/+342. Lifecycle CU
25,088/99,245 vs 41,618/137,262; wrong-mint and prior rollback
tests passed. Signed/seeded regressions 46254569624 passed.
Research-only trial 0, not M86 acceptance.

New opt-in layout flag 2 preserves old withdrawal and ASK-only
layouts; independent 48-byte ASK and BID per indexed seat (32 max).
Signed init [47,2], bid placement/cancel opcodes 8/9, direct BID
execution 49, same tick per side, reject crossed resting books.
Original allocate_bid_at_price preserves exact quote collateral cap,
rounding spill, base fee and sequence ordering. Immediate credit
releases old ceil lock minus remaining ceil lock; only surplus
returns to free quote, net base proceeds credited, checked custody
and both historical aggregate floors. Both checked and compact classic
SPL paths reverse CPI direction, retain authenticated token identities
and actual post-CPI coverage. Native test two-sided coexistence,
partial fill, price limit, cancellation, fee and locked collateral.
Existing exact-head funded ASK and withdrawal regressions run on
push. BID signed funded trade evidence is still required (native
test alone is not on-chain proof). Multi-price, multiple orders,
lazy claims, passive/mixed execution, migration and distribution
remain. No production change or budget increase.

## Funded two-sided BID feature regression
8fa963f ASK and withdrawal regressions still in progress at staging.
Separate branch research/m86-hot-bid-funded adds signed two-seat
market, actual quote/base deposits, noncrossing ASK alongside BID,
150-atom partial BID fill, cancel maker 0 remainder, finish 100 atoms,
cancel ASK, two base payouts and quote refund. Exact ledger bytes
and vault coverage after each stage; final 2 base fees, 0 quote;
external maker net 50/198 base and -50/-200 quote; taker -250/+250.
Seven finalized negatives: crossed ASK, locked quote, min quote,
swapped vaults, wrong mint, outgoing frozen CPI after incoming,
stale cancel. Full observed state rollback including wallet bytes.
Checked/compact builds compared with same deterministic keys and
explicit packet differences; no Manifest BID claim, no production
activation. Source wallet/mint seeding remains offline. Native and
funded evidence pending; multi-price and lazy/passive integration next.

## Funded BID verified; consolidate exact-head regression lanes

Exact head eee13c1 [BID comparison 46256911601](https://github.com/en0ma/hybrid/actions/runs/46256911601/job/141328990200) passed both checked and compact signed funded regressions, including all seven finalized negative cases with state rollback. Checked execution 10,683/8,159 CU, three payouts 3,443 each, settlement 29,171 CU, successful lifecycle 56,518 CU. Compact execution 10,267/7,743, three payouts 3,324 each, settlement 27,982 CU, successful lifecycle 55,439 CU. Compact saves 1,189 settlement CU in this fixture; no Manifest BID comparison. Research ELF 117,968 bytes is not a feature-complete program.

Parent 8fa963f [funded ASK comparison 46256596259](https://github.com/en0ma/hybrid/actions/runs/46256596259/job/141330031201) and [withdrawal regression 46256596263](https://github.com/en0ma/hybrid/actions/runs/46256596263) also passed. Compact ASK settlement 9,324/38,739 CU versus Manifest 11,852/41,358 for one/eight makers, respectively; settlement packets remain 890/3,900 versus 849/3,558. These are parent-head observations, not exact-head evidence for this increment.

Continue from research/m86-hot-bid-funded. Enable funded ASK and seeded/signed withdrawal regression workflows on pushes to this branch alongside existing funded BID workflow, without removing any matrix lanes or altering program behavior. Require all three exact-head results for further integrated feature increments. Next architecture increment: multi-price ASK/BID with explicit price ordering and sequence within a tick; preserve same-tick allocation/rounding, checked quote locks and aggregate floors, partial fill/cancel, limit enforcement and complete external payouts. Stage native differential and signed funded adversarial coverage before promotion. Multiple orders per seat, lazy and passive/mixed execution, migration, packet parity, signed equivalent end-to-end five-workload distributions and M85 remain outstanding. No production activation or M86 acceptance.

## Integrated multi-price ASK/BID candidate (layout 3)

Exact 35c826b passed [ASK](https://github.com/en0ma/hybrid/actions/runs/46263123736), [BID](https://github.com/en0ma/hybrid/actions/runs/46263123738), and [withdrawal](https://github.com/en0ma/hybrid/actions/runs/46263123725) regressions. New explicit initializer [47,3] opts into multi-price execution with the same two-sided physical capacity as layout 2, one order per seat per side. Older layouts retain their same-tick restrictions. Authenticate and validate all live rows including unfilled ticks, reject duplicate sequence, order best ASK ascending/BID descending and sequence within tick, independently use existing exact pro-rata (including BID ceil release and rounding redistribution) and per-tick 100 bps fees, as existing multilevel lazy planners do. Check complete requested fill, aggregate quote bound, checked sums, old and projected vault floors and all balance mutations before writing any bytes; existing atomic SPL processor verifies actual post-CPI coverage. Native tests exercise multi-tick priority, partial worse tick, aggregate limit/depth failure byte parity, cancellation and legacy restriction. This is a research-only layout, no default/production change. Fresh CI compilation/native tests and all old funded regressions required; add dedicated actual signed multi-price transactions and late CPI rollback before claiming verified multi-price execution. No local compilation or measured CU claim. Multiple orders per seat, lazy and passive paths remain outstanding.

## Dedicated funded multi-price regression staged

At 84b4bac, [BID](https://github.com/en0ma/hybrid/actions/runs/46265194630) and [withdrawal](https://github.com/en0ma/hybrid/actions/runs/46265194629) passed; [ASK](https://github.com/en0ma/hybrid/actions/runs/46265194627) still running at staging. Dedicated layout-3 fixture signs initialization, claims, both-asset deposits, and six noncrossing orders (older worse tick; newer same-price roster in reversed seat order). Buy 150 base across ASK 9/16 for gross 1700 plus 17 fee, sell 150 across BID 4/1 for 450 quote and one base fee. Cancel remaining worse tick on both sides and externally withdraw all six maker balances. Exact byte ledger/vault checks after each successful receipt, final wallet and mint conservation. Fifteen finalized negatives including crossed book, locked withdrawals, aggregate limits/depth, swapped vaults, wrong mints, stale cancels and both late outgoing frozen CPIs after successful incoming CPI. Full observed-account rollback required. Checked and compact exact-head SBF modes with same deterministic offline keys, equal final byte hashes, per-receipt fee and packet parity accounting for 66/33-byte compact differences. This is feature validation, not a Manifest comparison; source wallets/mints are seeded, market/vaults signed. No production changes, no local execution; fresh CI required. Multi-order seats, lazy/passive integration, and distribution evidence remain.

## Multi-price evidence gate correction

At a72232c both [funded multi-price probe jobs](https://github.com/en0ma/hybrid/actions/runs/46266543964) completed successfully, with the signed fixture's per-stage byte/economics and fifteen hostile rollback checks. However [compare job 141359971948](https://github.com/en0ma/hybrid/actions/runs/46266543964/job/141359971948) incorrectly invoked m86-compare-hot-bid.mjs and failed ENOENT; tee masked the exit status. The workflow's green conclusion is not valid cross-build evidence. Correct the auditor path, require pipefail and a nonempty result. No program changes or security relaxation; fresh exact-head evidence required. Audit other comparison workflows for masked failures before promotion. Do not claim measured cross-mode parity until corrected comparison passes.

Harden the other three active branch comparison steps identically (pipefail and nonempty evidence). Prior a72232c BID compare 141359437669 and withdrawal compare 141359036473 emitted real comparison JSON with no reported errors. Individual multi-price transaction logs report checked execute 8,991/13,405 and six payouts at 3,443 each (43,054 settlement CU); compact execute 8,577/12,989 and six payouts at 3,324 each (41,510 settlement CU). These are individual lane receipts only; cross-build identity parity is pending corrected audit. No competitive comparison.

## Multi-order seat candidate (layout 4)

Staged from c467085 on research/m86-hot-bid-funded while its corrected evidence runs are queued/running; this does not waive the independent comparison gate. Explicit initializer [47,4] permits two slots per side per seat, maximum 16 seats/32 rows per side. Existing placement ABI selects first empty slot; cancellation authenticates seat generation/owner and immutable global sequence, not a caller-selected slot. Distinct price per maker per side preserves the one-maker-per-tick pro-rata/rounding contract; same-tick duplicate orders intentionally rejected until a separately reviewed maker aggregation policy exists. Crossed orders rejected against all opposite rows. Multi-price executor checks complete cumulative locked collateral per seat, plans per-seat balance updates cumulatively across ticks, validates complete fill/slippage/aggregate vault coverage before committing any writes. Test repeated maker across both ticks, corrupted aggregate locks, cross-seat cancel, limit atomicity, partial remainder cancel, slot reuse and stale sequence. No new production ABI or deployed changes. Layout 3 uses the generalized multi-price scratch accumulator so require existing multi-price exact-head parity and measure CU changes; no speed claim. Native build and signed layout-4 funded hostile/rollback coverage remain pending. No advancement to lazy/passive until evidence gates pass.

## Layout-4 compatibility and dedicated funded multi-order fixture

Exact c467085 all four fail-closed regressions passed; [multi-price compare 141365681224](https://github.com/en0ma/hybrid/actions/runs/46267658845/job/141365681224) confirms checked/compact 43,054/41,510 CU and cross-mode byte/economic/rollback parity. Exact child e17ad1f also passed all four gates; [multi-price compare 141366261856](https://github.com/en0ma/hybrid/actions/runs/46268220631/job/141366261856) checked/compact 43,345/41,801 CU, +291 each, compact ELF 170,624 vs 160,368 bytes. Do not hide this overhead; not a competitive comparison. Fast-forward primary research/m86-hot-bid-funded through compatibility-verified child and add dedicated layout-4 signed fixture. Two makers, seat 0 orders at two ticks on each side, seat 1 at best tick; fill 150 each direction, cancel worse remainders, reuse slots with fresh sequences, cancel and pay four external balances. Expected final base/quote fees 1/17; maker wallet deltas 0/+1000 and -1/+250, taker 0/-1267. Twenty-three finalized negatives include duplicate tick, full slot, crossed book, cross-seat/stale/reused cancellation, locked withdrawal, slippage/depth, wrong mint/vault and both late CPI failures. Compare checked and compact exact-head signed receipts with independent final state/economics and fail-closed auditor. No local execution or new CU claim until CI passes. Same-price multi-order aggregation and lazy/passive integration remain outstanding. Research only.

## Integrated lazy settlement preflight (staged, no dispatch)

At fdd71d3 funded layout-4 and multi-price/ASK runs still in progress; BID and withdrawal passed at staging. Existing production lazy contract: per-tick immutable roster, claims debit spent locked collateral only once; BID releases rounding surplus immediately; pending proceeds outside ordinary custody and fees segregated. Add a read-only layout-4 planner that derives per-tick canonical sequence-ordered claim rows (seat index/generation, owner, sequence, weight, six totals, BID surplus) exclusively from owned book state. Run actual direct engine on scratch as an independent state oracle, compare exact order remainders and cumulative per-seat deltas, reference ASK allocation, check totals and preserve original bytes on success/failure. Native test repeated maker across two ticks, reserve floor equivalence with existing LazyReserve, reverse claim reconciliation and fee retention. Scratch immediate_reference is NOT lazy state; no public opcode, no root/PDA sealing, no claim execution. Next implement authenticated persistent pending-lock accounting (layout-4 resting lock equality currently excludes pending debits), canonical monotone epoch creation, immutable roster/root and replay-protected claim + external checked SPL CPI. Must not expose planner as a sealer or allow arbitrary caller totals. No compilation or runtime measurements yet; retain primary funded gates and stage on child branch until complete.

## Persistent integrated lazy native state candidate (layout 5)

At fdd71d3 all five primary funded gates passed; [multi-order compare 141378121838](https://github.com/en0ma/hybrid/actions/runs/46272203178/job/141378121838) checked/compact settlement 36,573/35,267 CU, ELF 167,656/170,624 bytes. Planner child 079d23c passed native and funded multi-order CI. Layout 5 is a native-only wrapper over the layout-4 resting ledger with separate per-seat pending spent locks, global debit/credit reserves, four reusable immutable roster slots and monotone epoch IDs. Direct oracle derives amounts; reserve credits are removed from free custody, spent lock is held separately; exact floors preserved. Canonical seat/owner/generation/epoch binding and claimed bitmap protect native claim transitions; fully claimed slots alone may be reused and old IDs cannot claim. Native mixed ASK/BID test covers four overlapping epochs, full journal rejection, pending-credit withdrawal rejection, wrong owner, other-vault undercoverage, cancel while claims pending, reverse/interleaved claims, replay and slot reuse. Deliberately rejects zero-debit or zero-credit nonzero claims; no dispatch, external CPI, Merkle commitment, PDA epoch or production integration. Fixed four-slot cap and full scratch copying are diagnostic, not performance-ready. Need exact-head CI and dedicated authenticated processor/SDK integration before any funded lazy claim or CU claim.

## Research-only lazy processor dispatch candidate

Native layout-5 candidate 796d6ac passed [CI](https://github.com/en0ma/hybrid/actions/runs/46280744377). Add separate `cu-hot-lazy` feature (not enabled by existing eager builds). Signed initializer [47,5,seat_count] caps on-chain diagnostic layouts to 1–2 seats, preserving native larger layout for tests. Existing signed seat/place/cancel/deposit/withdraw opcodes branch only for layout 5; explicit 50/51 lazy ASK/BID execute and 52 claim (asset, epoch ID, index, generation) are feature-gated. Claim derives amounts from immutable owned journal, checks actual payout asset, both vault identities/floors, signer and destination owner/mint, uses canonical authority and checked classic SPL or explicitly opted compact CPI, then verifies actual post-CPI coverage. Writes and CPI are atomic under Solana rollback. Eager 48/49 reject layout 5. No externally supplied claim amounts/root, no production ABI/default feature change. Journal is bounded and not canonical Merkle/PDA epoch interoperability; scratch allocation cost and SBF heap need empirical validation. Dedicated funded lazy test and adversarial receipts still required; no CU claim.

Dedicated signed layout-5 fixture staged: two makers, four simultaneous epochs, mixed ASK/BID taker transfers, six interleaved claim payouts, cancel resting remainders, slot reuse (epoch 5), seventh claim and ordinary quote refund. Final expected fee vaults 1 base / 21 quote; maker deltas -50/+1450 and -1/+250; taker +50/-1721. Exact full journal/ledger and vault bytes after each success; 27 hostile cases, including full journal, pending reserve withdrawal, wrong signer/asset, frozen claim destination, replay after slot recycle, two late trade CPI failures. Two build modes with independent fail-closed comparison. Source mints/wallets remain seeded offline, signed market/vault setup. No verified lazy CU yet; this is research-only and not Merkle/PDA or production parity evidence.

## Lazy funded gate correction

At bcffa2a both research ELFs compiled and all 11 native hot-market tests passed, but [funded lazy run 46282143906](https://github.com/en0ma/hybrid/actions/runs/46282143906) failed both lanes at deposit simulation with InvalidAccountData. Source inspection identifies the lazy collateral post-CPI validation still calling the eager HotMarket loader, which rejects layout 5 by design. Replace only that call with load_lazy; retain the actual two-vault post-transfer coverage check and full rollback. Existing eager compatibility passed. Fresh exact-head evidence required; do not promote or claim lazy CU. Passive integration deferred until funded lazy gate is clean.

## Funded lazy gate and native compressed passive integration

Exact 4cf96e7 [funded lazy compare 141433051527](https://github.com/en0ma/hybrid/actions/runs/46289635100/job/141433051527) passed both modes, 27 hostile rollbacks, exact journal/economic parity, plus eager compatibility. Checked/compact settlement CU 338,564/337,242; all lifecycle CU 563,241/562,711; ELF 263,984/266,832 bytes. This is a diagnostic mixed-epoch fixture, not directly comparable to eager fixture or Manifest. Scratch copies/full journal revalidation are a material performance blocker; no production capacity, Merkle/PDA interoperability or competitive claims. Fast-forward primary to verified lazy head. Native layout 6 stages one compressed range per indexed authenticated seat, using required_range_deposit and existing SegmentedPool/apply_priced_segment; no expanded ticks or supplied principal. Convert funded free custody to passive principal without moving tokens, segregate principal plus attributable LP fees in header 256/264, redeem current principal/fees to owner free custody. Existing lazy reserves and fees remain separate. Single-segment exact-in only; reject executable-side active orders and every range crossing, pending canonical mixed router. Native test overlapping ranges, active lazy epoch coexistence, passive BUY/SELL fee attribution, slippage/owner/vault rejection atomicity, redemption and historical claim. No processor dispatch, no funded passive CU or exact-out/multisegment parity yet. Stage child pending native CI.

## Feature-gated passive processor candidate

Native layout-6 candidate 7b7db0f passed [lazy/native CI](https://github.com/en0ma/hybrid/actions/runs/46293091110). Primary exact 4cf96e7 duplicate lazy rerun failed only platform-tools download (connection reset, job 141440885550); earlier exact-head paired gate and passive child gate remain successful. Add optional cu-hot-passive feature, signed [47,6,count,sqrt u128 LE] init (1–2 seat cap), 53 open range and 54 redeem to authenticated free custody with both-vault checks, 55/56 exact-in passive buy/sell using checked/compact classic SPL CPIs and post-CPI floor validation. Shared loader dispatches layout 5/6 only in this feature; existing lazy active execute/claim and signed custody operations support layout 6. Single-segment only; refuses active-side bypass. Separate feature preserves existing lazy builds. No funded runtime verification or CU claim yet; diagnostic heap and compute constraints remain. No public production entrypoint changes.

Signed layout-6 fixture staged: two overlapping funded ranges, active ASK lazy epoch followed by passive BUY/SELL, independently computed BigInt Q64 outputs 94/103, exact range principal/fees, redemption, historical claim and four ordinary external payouts. 16 hostile finalized negatives including range owner/collateral, bypass, slippage/boundary, swapped vault/wrong mint, both late outgoing frozen CPI failures, redemption/claim replay. Exact bytes and conservation, fail-closed comparison. Runtime evidence pending. No mixed routing or performance claim.

## Bounded atomic mixed-route native candidate

Exact b3dedd2 [funded passive compare 141454228645](https://github.com/en0ma/hybrid/actions/runs/46296696982/job/141454228645) passed both modes, 16 hostile rollbacks, final LP redemption, active historical claim and token conservation; exact lazy compatibility passed. Checked/compact settlement CU 304,383/303,053; lifecycle 661,887/661,349; ELF 345,176/350,096. Diagnostic fixture only; not Manifest comparison. Promote verified passive head to primary. Stage mixed native transition: 2–4 explicit active/passive legs, require both kinds, derive live best active price and eligible depth at spot using actual price_x64, active ties first, reject passive bypass or crossing next active price, reject active execution beyond spot, preserve current single-range-segment boundary restrictions. Aggregate actual input/output, verify both vault floors per leg and aggregate, all state writes on scratch until final commit. Native both-direction regression includes resting worse tick, active priority, slippage failure and historical claim. No new processor opcode yet, no automatic routing, no multisegment range crossings or exact-out support. Scratch copies and full journal validation remain expensive; requires further refactor before competitive gate.

## Feature-gated aggregate mixed execution

All seven primary funded regressions at b3dedd2 passed; native mixed candidate 4553c8a passed [funded passive compatibility](https://github.com/en0ma/hybrid/actions/runs/46300433704). Add optional cu-hot-mixed (implies cu-hot-passive), opcode 57 BUY / 58 SELL, wire [op,count,max_input LE u64,min_output LE u64, count*(kind u8,quantity LE u64)]. Active kind 0 base qty, passive kind 1 gross input; exact 2–4 legs. Same authenticated classic SPL accounts as passive; compute entire route state before exactly two aggregate transfers, actual post-CPI two-vault coverage, no per-leg CPI. Feature off rejects new opcodes. Native test verified, funded processor not yet verified. No production dispatch, cross-range or automatic route generation, no CU claim.

Dedicated signed mixed fixture staged: two funded overlapping ranges, BUY 100 active base + passive 94 output for 202 quote; SELL 100 active base + 101 passive gross for 503 quote. Two live historical epochs, two LP redemptions, two epoch claims, four free collateral payouts, exact bytes and independent integer oracle after each transition. 22 finalized negatives including wrong signer/range, priority, depth, both aggregate slippage bounds, mint/vault substitution and outgoing frozen CPI rollback after incoming success. Both successful mixed receipts must show exactly two SPL successes. Final fees 1/1, exact wallets and cross-mode evidence. Default 400k CU test ceiling and default heap; may fail if scratch allocations exhaust SBF heap. No competitive or runtime claim until CI passes.

## Mixed runtime blocker and allocation-reduction candidate

At d4a0e5e checked funded mixed job 141484679331 compiled and reached BUY frozen-destination negative after earlier signed setup/limit negatives, but returned ProgramFailedToComplete rather than expected SPL Custom 17. No successful mixed evidence, cause not proven by old terse simulation output. Do not promote. Preserve default heap, 400k test CU and hostile expectations. Remove converted eager-header scratch copies in lazy/passive loads by validating equivalent header invariants directly; validate layout 6 prefix privately and independently verify passive suffix; use fixed bounded journal scratch arrays (16 seats, 4 epochs), avoid active-edge full-copy, and stage only the lazy prefix for ordinary layout-6 mutations while revalidating journal and requiring passive liability equality. No changes to allocations, price rules, fees, CPI, wire or vault floors. Add full logs/units for failed simulation. Exact-head mixed/passive evidence required; allocation savings unmeasured. No production changes.

## Checked field-only historical claim update

Previous d4a0e5e both mixed modes failed at buy-frozen with ProgramFailedToComplete; passive compatibility compare 141486935641 passed (checked/compact settlement 305,382/304,052 CU). cde82dd mixed/passive runs still in progress when staging this next candidate. Claim now reconciles the entire existing journal before computing all three exact reserve counter decrements and projected floors; only after every check succeeds write the three counters and claimed bitmap. No whole-account scratch clone or redundant post-write scan: subtracting exactly the authenticated previously unclaimed row preserves the reconciliation invariant. Native regression independently constructs exact expected bytes for each interleaved claim, revalidates journal, and rejects corrupt global/per-seat reserves without mutation. Extend funded lazy workflow trigger to continuation mixed branch, preserving mixed/passive gates. Same wire, CPI, liabilities and limits. No measured savings or promotion until exact-head CI; no production change.

## Single-pass lazy allocation candidate

Exact 459991c passed funded mixed, lazy and passive checked/compact and comparator gates. Compact settlement CU: mixed 366,299 (377,221 at cde82dd, -2.90%); lazy 286,949 (337,242 at 4cf96e7, -14.91%); passive 281,889 (303,053 at b3dedd2, -6.98%). ELF 359,872/267,816/352,336 respectively. Mixed checked/compact 367,243/366,299; lazy 288,271/286,949; passive 283,219/281,889. [Mixed](https://github.com/en0ma/hybrid/actions/runs/46308231748/job/141490950775), [lazy](https://github.com/en0ma/hybrid/actions/runs/46308231703/job/141491368723), [passive](https://github.com/en0ma/hybrid/actions/runs/46308231713/job/141490667513). Mixed runtime failure resolved without changing limits. Promote verified head to primary. New candidate captures exact claim rows during existing checked multi-price matching pass, avoiding second sorting/allocation and additional eager scratch clone. Eager callers request no capture. Validate per-tick sums and aggregate totals before publishing plan; original independent two-pass oracle retained and compared across both sides, 14 fill quantities and 4 limit choices (112 cases), including error parity and exact eager reference bytes. No changes to custody, fee, journal, pricing, wire or CPI. Exact-head funded evidence required; performance unmeasured and competitive gate incomplete. Automatic routing, multirange and canonical epoch interoperability still outstanding.

## Competitive reentry: preserve the original Manifest wins

Original compact ASK full-fill signed paired evidence [46254569620](https://github.com/en0ma/hybrid/actions/runs/46254569620): 1 maker 9,273 vs 11,852 CU (-21.76%); 8 makers 38,555 vs 41,358 (-6.78%). Feature regression lifecycle totals are not comparable. New dedicated paired lane repeats the exact original full-fill economics, signed setup, external payouts, hostile rollbacks and pinned Manifest d04b7aa; measures current narrow compact layout 1 vs full cu-hot-mixed compact ELF using actual two-sided multi-order layout 4 (1/8 makers) and actual layout 6 lazy execution 50 + claim 52 (1 maker only). Records ELF cap, fees, packets, bytes/rent, lifecycle/settlement CU and direct ratio, with original historical reference; reports losses without hiding them. Layout 6 eight-maker is explicitly unmeasured because existing on-chain cap is two seats; no cap or limits raised to force a result. One trial only, not M86 gate; remaining workloads and randomized paired trials still required. Single-pass c283336 passed mixed/lazy/passive gates. No production changes.

## Competitive reentry preliminary receipt evidence and auditor correction

Exact 3539d97 all five funded probes succeeded [run 46318215553](https://github.com/en0ma/hybrid/actions/runs/46318215553); comparator failed ENOENT because workflow invoked the old hot-trade comparator. Correct invocation only, retain fail-closed audit and repeat exact-head benchmark. Preliminary settlement CU from signed finalized job logs (not independently audited aggregates): narrow 1/8 = 9,334/38,809; integrated eager layout 4 = 9,695/41,321; integrated lazy layout 6 one maker = 55,653 (33,527 execute + 22,126 claim); pinned Manifest = 11,852/41,358. Full-feature ELF 318,680 bytes vs narrow 175,104. All three funded feature regression workflows passed exact 3539d97. Lazy claim and execution are the primary measured gap; do not compare mixed lifecycle fixture totals with Manifest. Prioritize removing redundant layout-6 wrapper validation/copies while retaining complete journal reconciliation, both-vault checks, atomicity, and exact byte oracle. Integrated eager eight-maker margin is only 37 CU, well below 10% target. No eight-maker lazy evidence or full acceptance.

## Competitive-targeted layout-6 prefix borrow

Candidate after f7fe4f1 comparator-only fix: replace wrapper copy/validate/copy of entire lazy prefix with direct mutable borrow of exact canonical prefix using private layout-6 loader. Existing lazy ordinary and execute transitions preserve original layout discriminator and verify passive liability fields unchanged before committing; claim already writes only validated reserve counters and bitmap. Passive suffix excluded from mutable borrow, LP validation remains before ordinary wrapper, journal checks and vault floors unchanged. New native test checks failed active and claim byte rollback, successful active/claim exact vault totals, layout discriminator, entire LP suffix and liability bytes. Target measured 33,527 execute / 22,126 claim CU in one-maker integrated lazy paired fixture. No heap/cap/fee changes. Fresh paired and funded gates required. No measured improvement yet.

## Audited competitive baseline and post-CPI binding optimization

Exact ad65c03 [paired comparator 141537493577](https://github.com/en0ma/hybrid/actions/runs/46321258992/job/141537493577) succeeded. Settlement CU narrow 1/8 = 9,334/38,809, integrated eager 9,695/41,321, integrated lazy one maker 48,705 (30,036 execute + 18,669 claim) vs Manifest 11,852/41,358. Lazy reduction 12.49% from 55,653, still 4.11x Manifest. Full feature ELF 315,368 below 458,752 cap. All three funded feature gates passed: compact lazy 271,655, passive 248,090, mixed 318,108 settlement CU. Promote verified head to primary. New candidate captures exact authenticated base/quote mint and authority bytes before CPI, validates actual post-CPI token owner/mint/state/amount against same bindings and both floors. No market account passed to classic SPL CPI, so no need to repeat full journal or LP decode after CPI; no check of real vault amount removed. Apply only to lazy collateral, lazy trade, passive/mixed trade, preserve narrow eager path. Exact-head regression and paired auditor required. No change in state wire, caps, fees, authorization or production dispatch. No measured savings yet.

## Competitive journal scan optimization

Exact 07def0d passed all four child gates; all nine primary ad65c03 gates passed. [Audited paired comparison](https://github.com/en0ma/hybrid/actions/runs/46325004527/job/141545527044): integrated lazy one maker 40,453 CU (25,883 execute + 14,570 claim), down 16.94% from 48,705 and 27.31% from 55,653; Manifest 11,852. Narrow 9,334/38,809 and integrated eager 9,695/41,321 unchanged. Full ELF 316,424 bytes. Compact lazy/passive/mixed feature settlement 210,147/197,482/266,781. Promote verified 07def0d to primary. Candidate: use safe word-wise all-zero checks on empty epoch/claim/range bytes, return reusable-slot mask from full journal reconciliation instead of rescanning every slot and allocating a free-slot Vec, and remove one redundant journal scan in the private layout-6 ordinary wrapper (each target validates the journal before mutation; full public loader still validates). Retain exact reserve/canonical price/authentication checks, both vault floors, byte rollback and capacity. Native tests exercise nonzero bytes including unaligned slices and trailing bytes, reusable mask before/after claim, and corruption of empty slot. No change in layout, caps, fee, CPI, or production dispatch. New exact-head paired and feature evidence pending.

## Journal scan compile correction

Exact 7c34b20 failed before runtime in all four gates: Rust visibility `pub` was left before the helper when inserting it ahead of the public HOT_LAZY_EPOCHS constant; the preceding doc comment consequently did not document an item. Restore the original public constant and its doc comment, move the private zero-scan helper before the documented constant. No semantic changes, no relaxation of checks or capacity. All nine primary 07def0d workflows passed; retain that head until corrected candidate passes. [Failed build](https://github.com/en0ma/hybrid/actions/runs/46333325212/job/141567898870). No new runtime benchmark evidence yet.

## Competitive reconciliation reuse

Exact 51e176e passed all four child gates and primary 07def0d all nine. [Paired auditor 141714199017](https://github.com/en0ma/hybrid/actions/runs/46377508904/job/141714199017): one-maker integrated lazy 18,163 CU (11,540 execute + 6,623 claim), 55.10% below 40,453 and 67.36% below initial 55,653; Manifest 11,852. Narrow 9,334/38,809 and integrated eager 9,695/41,321 unchanged. Full feature ELF 315,144 bytes. Compact feature lifecycle settlement: lazy 158,473, mixed 127,307, passive 92,985. Promote 51e176e to primary. Candidate reuses full loader's reconciliation for layout-6 active/claim transitions within an exclusive borrow; no persisted proof or caller data. Private reconciled helpers retain all arithmetic, signer/row checks, projected floors and staged execution post-validation. Layout-5 public methods still reconcile on each call. Ephemeral reusable slot mask invalidated after successful execute/claim and refreshed by fully validated commit; recompute when stale. No LP suffix changes from prefix operations. Native test fills all four epoch slots, rejects fifth with exact rollback, claims/reuses first, rejects stale ID and corrupted fresh load. No capacity, fee, wire or production changes. New gates pending; remaining gap 6,311 CU to match Manifest.

## Incremental epoch seal reconciliation candidate

Exact 0fa0b71 passed four child gates; all nine primary 51e176e gates passed. [Audited comparison](https://github.com/en0ma/hybrid/actions/runs/46428646203/job/141890301620): integrated lazy one maker 15,754 CU (10,660 execute + 5,094 payout), down 13.26% from 18,163 and 71.69% from 55,653. Pinned Manifest 11,852, gap 3,902. Narrow 9,334/38,809 and integrated eager 9,695/41,321 unchanged. Full ELF 315,816. Compact feature settlement lazy 158,596 (+123 CU, 0.078%), mixed 118,158, passive 89,320. Promote exact verified head to primary. Next candidate reconciles new sealed rows in the staging loop, enforces unique maker mask and authentic preflight owner/generation/weight/sequence, nonzero debit/credit, bounds and exact per-tick totals, then aggregates global custody and reserves once. Prior reconciliation establishes old live rows and reusable slots; existing unclaimed rows untouched, reused slots had no outstanding claims. Per-seat pending increments and final floors remain checked. Full journal validation retained in native test builds as differential post-state oracle, not repeated in SBF. All staged failures remain atomic. No change to wire, capacity, fee, CPI or production. Candidate savings unmeasured; require exact-head native and funded gates, and dedicated independent review of incremental reconciliation proof before production.

## Allocation-free validation and bounded matching scratch candidate

Exact c4440e2 passed four child gates; all nine primary 0fa0b71 gates passed. [Paired auditor 141907037060](https://github.com/en0ma/hybrid/actions/runs/46433438791/job/141907037060): integrated lazy one maker 14,273 CU (9,179 execute + 5,094 payout), 9.40% below 15,754, 74.35% below 55,653, 2,421 CU above Manifest 11,852. Narrow 9,334/38,809 and integrated eager 9,695/41,321 unchanged. Full feature ELF 316,808; compact lazy/mixed/passive feature settlement 147,156/114,105/87,604. Promote c4440e2 to primary. New candidate uses bounded stack lock/weight scratch in multi-price matcher, wordwise empty order checks; splits passive validation into one shared checked row scan, which can omit position/index heap allocations when only custody verification is needed, retaining materialized book verification for pricing. Exclusive already-validated layout-6 prefix active/claim borrows use existing shape and binding proof, with no second header validation; all mutation paths preserve authenticated header shape and full commit checks. Native scan parity test includes funded range and corrupt fields. No layout, cap, fees or CPI changes. SBF stack size and CU impact not yet verified. Exact-head paired and feature gates required; independent review still outstanding.

## Exact shared price validation and wide empty scan candidate

Exact 4fda662 passed all four child gates. [Audited paired comparison](https://github.com/en0ma/hybrid/actions/runs/46451248738/job/141971463880): integrated lazy 13,538 CU (8,735 execute + 4,803 claim), 5.15% below 14,273 and 75.67% below 55,653, Manifest 11,852 gap 1,686. Integrated eager 9,551/40,556 (19.41%/1.94% better than Manifest); narrow 9,334/38,809 unchanged. Full feature ELF 315,752. Compact lazy/mixed/passive fixture settlement 146,393/106,425/82,708. Candidate computes exact integer-Q64-sqrt validity interval using checked domain bound k<=u32::MAX: floor(s*s/Q64)=k*k*Q64 and floor((s+1)^2/Q64)=lower+2*k; every other input and invalid case falls back to original validator. Reuse shared price/sqrt check per journal epoch while retaining nonzero row weight/sequence and all per-row reserve/identity checks. Wide zero scan ORs four words per loop and preserves exact trailing bytes. Native tests compare reference validity including boundaries, invalid zero fields, noninteger roots, overflow and existing bytewise corruption tests. No pricing semantics, layout, cap, fees or CPI changes. Pending exact-head funded and benchmark verification; independent review still outstanding.

## Bounded journal row scan candidate

Exact d7769be passed all four child gates; primary c4440e2 all nine passed. [Paired auditor 141983167954](https://github.com/en0ma/hybrid/actions/runs/46454654215/job/141983167954): integrated lazy one maker 12,531 CU (8,219 execute + 4,312 payout), 7.44% below 13,538 and 77.48% below initial 55,653. Pinned Manifest 11,852 (8,599 + 3,253), gap 679; lazy execute already 4.42% cheaper. Integrated eager 9,151/37,376 (22.79%/9.63% advantage), narrow 9,334/38,809 unchanged. Full feature ELF 316,224. Compact lazy/mixed/passive settlement 97,606/91,930/74,732. Promote verified d7769be to primary. Candidate validates journal via exact-sized epoch/row/seat slices, caches monotonic epoch and order sequence bounds, skips zero scan only if already-read spent is nonzero, and skips rereading known-zero epoch ID. No empty-byte or identity/reserve/price/bitmap check removed. Exact lengths established by authenticated loader and all transitions preserve shape. Native test corrupts every non-ID byte of an empty slot and every byte of an unused roster row after a funded native execution, verifies rejection, then successful claim/reuse. New exact-head gates required. No production, fee, cap or wire changes; independent review remains outstanding.

## Combined eight-seat capacity and bulk zero-scan candidate

Exact 553b4d3 passed four child gates and primary d7769be all nine. [Audited comparator](https://github.com/en0ma/hybrid/actions/runs/46461112577/job/142006732518): integrated lazy one maker 12,435 (8,208 execute + 4,227 payout), 96 CU below 12,531, 583 above Manifest 11,852. Full feature ELF 315,568. Narrow 9,334/38,809 and integrated eager 9,151/37,376 unchanged. Compact lazy/mixed/passive settlement 89,968/89,861/73,991. Promote verified 553b4d3 to primary. Separate capacity experiment 596486b [audited six-way comparator](https://github.com/en0ma/hybrid/actions/runs/46463305444/job/142016439285) passed: layout-6 eight-maker 67,503 CU (16,543 execute + 50,960 eight payouts), Manifest 41,358 (15,136 + 26,222). One-maker same-capacity ELF 12,537 vs 11,852, full ELF 316,312. Eight-seat full-fill signed setup and exact byte oracle work within existing 400k CU and default heap; no claim that all eight-seat mixed routes are certified. Merge the five capacity source/fixture/workflow files onto the verified bounded-scan head, retaining default cap two, explicit cu-hot-passive-eight flag, unchanged layout-5 cap, six paired shards and identical eager/lazy ELF assertion. New candidate uses static zero block and exact slice equality for all supported epoch/order/range sizes; fallback exact byte scan for larger inputs, no ignored padding. Extend bytewise corruption differential test to 704 and fallback 1345 bytes. Full paired and feature gates pending; no measured bulk scan savings or production changes. Independent security review and randomized full M86 acceptance outstanding.

## Epoch aggregate reconciliation and claim coverage candidate

Exact c3835b1 passed all four child gates and primary 553b4d3 all nine. [Six-way audited comparison](https://github.com/en0ma/hybrid/actions/runs/46479964608/job/142073451246): integrated lazy one/eight 12,176/58,953 (execute 8,049/15,745; payouts 4,127/43,208) vs pinned Manifest 11,852/41,358. Gaps 324/17,595 CU. Eight-maker improvement 12.67% vs isolated 67,503; one-maker down 2.08% vs 12,435. Integrated eager 9,170/37,487 (+19/+111 CU vs 553b4d3; both still beat Manifest), narrow 9,334/38,809 unchanged. Full feature ELF 316,744. Compact lazy/mixed/passive settlement 92,228/88,319/71,490; standalone lazy settlement increased 2,260 CU while lifecycle improved 4,598 CU. Promote c3835b1 to primary. Next candidate folds exact checked nonnegative sums per epoch then updates global credit/debit totals once, compares pending pairs in one bounded row scan, replaces redundant projected payout coverage arithmetic with the equivalent checked floor subtraction and both pre-vault coverage checks (if vault>=floor>=payout, vault-payout>=floor-payout). Native oracle asserts projected coverage, processor still verifies both actual post-CPI vault amounts. Full initial journal reconciliation, all row/price/owner/bitmap/overflow checks, and atomic mutation retained. Eight-maker reverse/interleaved claim test checks both deficient-vault rejections, exact rollback, full reconciliation after every payout, and residual custody/fees. No wire, fee, cap, production changes. New exact-head gates and independent review required; savings unmeasured.

## Classic transfer identity reuse and empty passive suffix candidate

Exact 663c985 passed all four child gates but is not a competitive improvement: [auditor](https://github.com/en0ma/hybrid/actions/runs/46505410105/job/142163012908) lazy one/eight 12,075/57,879 vs parent 12,053/57,836 (+22/+43), full ELF 316,904 vs 314,848; standalone lazy +268 CU, mixed/passive improved 209/133 CU. Do not promote this experiment; retain 3ec98aa, all four of its child gates green and all nine previous primary c3835b1 gates green. Start next candidate directly from 3ec98aa, preserving the faster shared scan. The lazy collateral processor authenticates both SPL vaults' program, length, state, mint and token authority before its sole fixed classic SPL Transfer/TransferChecked; the pairwise-distinct account graph prevents alias substitution, and that transfer cannot change mint or authority. Avoid copying three identity keys and rechecking immutable mint/authority after CPI; still borrow and read both actual vault amounts and verify program ownership, account length, initialized state and both projected floors. Trade paths keep full VaultBindings verification. Existing signed checked/compact claim, wrong asset, owner, frozen payout, rollback and replay regressions remain required. Empty passive suffix path accepts only a nonzero spot, zero passive liabilities and an exact all-zero suffix; all other inputs use complete scan. Native parity test perturbs each suffix/liability byte at 1/2/8/16 seats. No wire, fee, cap or production changes; exact-head gates pending, independent review required especially for the CPI identity preservation argument.

## First lazy competitive win and fixed-capacity journal scan candidate

Exact be71e39 passed all four child gates, and primary 3ec98aa all nine. [Audited six-way comparison](https://github.com/en0ma/hybrid/actions/runs/46508553815/job/142181808770): one-maker integrated lazy 11,794 CU (7,968 execute + 3,826 claim), first win against pinned Manifest 11,852 (58 CU, 0.49% advantage). Eight-maker lazy 53,685 CU (15,349 execute + 38,336 claims), 4,151 below 57,836, 12,327 above Manifest 41,358. One/eight full lifecycle 47,956/232,813 vs 41,618/137,262, still worse. Narrow 9,334/38,809 and eager 9,170/37,487 unchanged. Full feature ELF 314,800. Compact lazy/mixed/passive fixture settlement 90,905/86,191/69,580. Promote be71e39 to primary; independent security review of immutable CPI identity reuse still required. Next candidate specializes journal iteration for power-of-two capacities 1,2,4,8 and generic fallback for all other capacities. Identical checked algorithm, exact shape check, all rows and historical slots validated, no omitted checks. Const-sized loops allow compiler to reduce offset/index overhead; larger code and stack are measured by existing SBF and ELF gates. Native differential tests cover all supported 1..16 seats, both directions, claims in reverse order and deterministic corruptions. No change to fee, capacity, ABI, heap/CU budget or production. Candidate unmeasured; full randomized five-workload acceptance and eight-seat mixed route capacity outstanding.

## First-epoch direct reconciliation candidate

Exact a6912d3 passed all four child gates. [Six-way comparator](https://github.com/en0ma/hybrid/actions/runs/46523455061/job/142226128442): integrated lazy one/eight 11,554/51,564 CU (7,905/15,224 execute + 3,649/36,340 payout); Manifest 11,852/41,358. One-maker lead 298 CU (2.51%); eight-maker gap 10,206 CU, saving 2,121 vs be71e39. Full feature ELF 332,968 vs 314,800, under 458,752 cap. Compact lazy/mixed/passive 86,955/84,226/68,281. Narrow/eager unchanged. Profile one-maker finalized probe [job 142224134893](https://github.com/en0ma/hybrid/actions/runs/46525165062/job/142224134893) shows instrumented input 567, journal_pool 1,154, vault_auth 575, accounting 657, signer_seeds 224, token_cpi 1,525, post_vaults 279 CU; marker calibration 204, total 5,679. Includes instrumentation costs, not official benchmark. Eight-maker profile/audit pending. Candidate from a6912d3: for capacities one/eight, exact all-zero tail of slots 1..3 plus nonzero first epoch permits direct per-seat pending pair reconciliation against the sole epoch, avoiding cross-epoch scratch matrix and duplicate empty-slot scans. Every live row, historical claim bit, owner/gen, price/sequence, debit/credit bound and checked aggregate still validated; dirty or populated tail uses unchanged general scan. Static zero block covers entire supported journal, byte fallback for larger inputs. Differential tests across both directions, claimed/reused epoch, every tail-byte perturbation, larger zero block and fallback. No layout, fee, cap, CPI or production change. Exact-head gates pending; prior primary rerun not yet complete at checkpoint.

## Verified direct single-epoch reconciliation and fixed account alias checks

All nine a6912d3 primary reruns and four de2cd1a child gates passed. [Six-way comparison](https://github.com/en0ma/hybrid/actions/runs/46527448989/job/142240195550): lazy one/eight 11,411/49,728 (7,909/15,220 execute + 3,502/34,508 payout), Manifest 11,852/41,358, one-maker 3.72% win, eight-maker gap 8,370. ELF 343,584, narrow/eager unchanged. Feature fixture settlement unchanged. Promote de2cd1a. [Two-trial full-fill smoke](https://github.com/en0ma/hybrid/actions/runs/46529726542/job/142257015611) on a6912d3 passed; five configurations won both paired trials, eight-maker lazy lost both; Manifest medians 11,850/41,264.5, Hybrid medians identical to trial zero. Packet totals and lifecycle fees not competitive; integrated footprint/rent and lazy lifecycle CU also worse. Full 20 trials and remaining three workloads still outstanding. Candidate replaces dynamic nested iteration over lazy collateral account views with fixed seven-identity all-pairs comparisons plus optional mint against all seven, same rejection order and no omitted pair. Remove redundant destination-vault comparisons only because all-pairs already excludes them. New signed checked/compact finalized negative claims for destination aliasing either vault and vault-vault alias, exact rollback and auditor receipt order required. No account, ABI, journal, fee, CPI or production change. Candidate savings pending; independent review required.

## Fixed account authentication results and narrower first-epoch row scan

Exact a7525f8 passed all four child gates including three new finalized account-alias rollback tests. [Six-way comparator](https://github.com/en0ma/hybrid/actions/runs/46535258798/job/142266581778): integrated lazy one/eight 11,231/48,288 CU (7,909/15,220 execute + 3,322/33,068 payout); pinned Manifest 11,852/41,358. One-maker lead 621 CU, eight-maker deficit 6,930. Savings exactly 180 per claim. Narrow/eager unchanged; full ELF 346,376; compact lazy/mixed/passive 85,515/83,146/67,381. Two previous primary reruns still in progress; defer promotion until complete. Separate two-market e68442d narrow shard passed, integrated shards pending. New experiment derived from verified a7525f8: single-epoch only, compare owner+generation in one 40-byte equality, explicitly require nonzero per-row sequence and weight, validate shared canonical price exactly once, read BID-only fee only on BID, use scalar expected pending debit and exact pair comparison. All historical rows, reserve/bitmap checks, exact all-zero tail proof and generic multi-epoch fallback retained. Native differential corruption test expands to every live epoch/pending/reserve byte in both directions and capacities 1/8. No ABI, fee, capacity, custody or CPI changes. New exact-head results pending; independent review outstanding.

## Eight-seat side-specialized single-epoch candidate

Exact 20e32b62 passed four payout-branch gates. [Audited six-way comparison](https://github.com/en0ma/hybrid/actions/runs/46538655981/job/142277839542): integrated lazy one/eight 11,235/48,116 CU (7,909/15,220 execute + 3,326/32,896 payout), Manifest 11,852/41,358; one-maker +4 CU, eight-maker -172 CU versus a7525f8, gap 6,758 CU. Integrated ELF 346,184 bytes; compact lazy/mixed/passive settlements 85,515/83,146/67,381 unchanged. Primary a7525f8 passed all nine; 20e32b62 promoted to primary and its nine reruns still in progress at checkpoint. [Earlier instrumented eight-maker profile](https://github.com/en0ma/hybrid/actions/runs/46525165062/job/142234801776) attributed 16,960 CU to journal/pool loading across eight payouts (instrumented older head, not comparable to current uninstrumented totals).

New isolated candidate specializes the exact single-epoch scan at eight seats by the authenticated persisted ASK/BID side. The one-seat runtime-side implementation and general multi-epoch fallback remain. Fixed-side scan checks the stored side and all existing row identity/generation, canonical price, weight, sequence, debit/credit, historical bitmap, checked sums and exact zero-tail invariants; both pending words are compared at compile-time side offsets. No change to wire, ABI, fees, capacity, CPI, custody or production dispatch. New differential test covers sparse rosters, both directions, out-of-order claims, every first-epoch/pending/reserve/seat-identity byte and invalid side against the general scanner. Exact-head native/SBF and four funded/paired gates required; CU/ELF impact unmeasured. Independent security review and full M86 acceptance remain outstanding.

## Current-baseline remaining-workload diagnostics

Exact 10826bb6 passed all nine primary gates and reproduced 11,235/47,164 CU lazy settlement. [Primary comparator](https://github.com/en0ma/hybrid/actions/runs/46559858938/job/142350182365). Prior two-market, partial fill/cancel/replace/retry and adverse-price shared-collateral stress signed diagnostic branches passed on older research heads: [two-market](https://github.com/en0ma/hybrid/actions/runs/46536623335), [partial](https://github.com/en0ma/hybrid/actions/runs/46543410962), [stress](https://github.com/en0ma/hybrid/actions/runs/46544091352). Older randomized three-workload smoke [audit](https://github.com/en0ma/hybrid/actions/runs/46540512188/job/142297303923) still failed multiple lifecycle/packet/rent/fee criteria; eight-maker lazy lost on settlement and two-market lazy only narrowly won. These are not acceptance results.

Port the three already tested fixture and auditor sets without changing their contracts, pins, or thresholds to an isolated benchmark-only child of 10826bb6. Only workflow branch triggers change. Run trial zero on the verified processor/state source; no production or research execution logic changes. Exact-head diagnostic receipt audits required. This is not the 20-trial distribution study; the randomized five-workload aggregation, matched costs, full feature coverage and independent review remain outstanding. Defer the costly full distribution until competitive blockers are resolved. The payout and accounting candidates remain separate.

## Partial-fill lifecycle target and isolated order-mutation candidate

Exact b0a1b501 passed four child gates but [paired comparator](https://github.com/en0ma/hybrid/actions/runs/46560061141/job/142355594437) reports one/eight lazy 11,233/47,227 vs 11,235/47,164 on 10826bb6; eight-maker +63 CU (payout +64, execute -1), ELF 348,184 (-72). Do not promote fixed-section candidate; retain 10826bb6. [Refreshed partial audit](https://github.com/en0ma/hybrid/actions/runs/46563163513/job/142358170496) on identical processor/state baseline: eager/lazy/Manifest settlement 9,967/12,337/11,898; full lifecycle 35,049/71,511/54,481; cancellation+replacement 2,037/5,930/2,256; rent 7,934,960/13,543,280/7,366,000 lamports. Lazy lifecycle is a material blocker beyond full-fill payout. Accounting candidate remains independent and pending.

Next isolated candidate from benchmark-only c58b8e58 (processor/state identical to verified 10826bb6): reuse the exclusive integrated layout-6 loader's journal/pool validation for placement and cancellation only. Both existing eager scratch mutations preserve seat identity, all historical rows and pending counters, passive suffix/liabilities, and advance the monotonic sequence or leave it unchanged; retain checked scratch transition, full eager header validation, precommit passive liability equality and all original input/funds/order checks. No persisted proof, no public arbitrary callback, no changes to standalone lazy or credit/debit/seat-claim paths. Native test builds recheck invariants; differential test compares complete bytes and outcomes with old ordinary path with a live range and pending epoch, both directions, wrong generation, cancel and subsequent claim. Trigger partial and four child gates. Actual native/SBF performance and independent review pending; not release acceptance.

## Verified order mutation and independent accounting combination

Exact b65b6f07 passed five child gates: [paired comparator](https://github.com/en0ma/hybrid/actions/runs/46564468950/job/142365522788), [partial](https://github.com/en0ma/hybrid/actions/runs/46564469031/job/142362809169), [lazy](https://github.com/en0ma/hybrid/actions/runs/46564469042), [mixed](https://github.com/en0ma/hybrid/actions/runs/46564469076), [passive](https://github.com/en0ma/hybrid/actions/runs/46564469175). Lazy one/eight settlement unchanged 11,235/47,164, lifecycle 46,256/213,516 (saves 555/4,920); partial settlement unchanged 12,337, mutation 4,231 vs 5,930, lifecycle 68,678 vs 71,511. Integrated ELF 349,744 (+1,488), within unchanged budget; compact lazy/mixed/passive 85,514/83,142/67,377. Promoted b65b6f07 to primary after previous 10826bb6 nine green; primary exact-head reruns required.

Independent accounting candidate 306fc942 [paired audit](https://github.com/en0ma/hybrid/actions/runs/46562850849/job/142360068258) passed: lazy one/eight settlement 11,231/47,132 vs 11,235/47,164, all savings in payouts, ELF 348,144 (-112). Combine only this verified Rust claim-row change and native byte oracle with the promoted order-mutation base, without importing divergent workflow or documentation history. Seven isolated gates include full-fill comparator, three feature gates, partial, two-market and stress. Combined effect unmeasured, no promotion without results.

All three refreshed trial-zero workload diagnostics on c58b8e58 passed. [Two-market](https://github.com/en0ma/hybrid/actions/runs/46563163782/job/142359515205): eager/lazy/Manifest settlement 18,742/23,293/23,704, lifecycle 60,290/101,943/98,236, rent 13,187,680/20,177,760/13,106,400 lamports. [Stress](https://github.com/en0ma/hybrid/actions/runs/46563163642/job/142359893039): settlement 19,936/24,676/23,732, successful lifecycle 71,600/142,188/135,864, rejected CU 1,560/6,174/7,158, rent 15,869,920/27,086,560/14,732,000. Stress lazy settlement/lifecycle/rent still fail; rejected cost lower. Packet/fee/rent nonregression, full five-workload 20-trial distribution, differentiated feature performance and independent security review remain outstanding. No production or acceptance claim.

## Combined baseline verified; collateral mutation proof reuse

Exact b65b6f07 passed all nine primary gates, reproducing its child comparator. Exact 2501ba74 passed all seven combined gates. [Full-fill comparator](https://github.com/en0ma/hybrid/actions/runs/46583670077/job/142436185091): lazy one/eight settlement 11,231/47,132, payout 3,322/31,908, full lifecycle 46,252/213,484; Manifest 11,852/41,358 settlement, 41,618/137,262 lifecycle. Integrated ELF 349,632. Compact lazy/passive/mixed settlement 85,486/67,373/83,134. [Partial](https://github.com/en0ma/hybrid/actions/runs/46583669926/job/142430267111) lazy settlement 12,333, lifecycle 68,674, mutation 4,231. [Two-market](https://github.com/en0ma/hybrid/actions/runs/46583669906/job/142433319462) lazy settlement 23,285, lifecycle 100,825. [Stress](https://github.com/en0ma/hybrid/actions/runs/46583669921/job/142434509368) lazy settlement 24,668, lifecycle 137,682, rejected 6,170, mutation 7,294 vs Manifest 23,732/135,864/7,158/4,466. Promoted 2501ba74 to primary; nine exact-head reruns pending. No acceptance: eight-maker lazy settlement deficit 5,774 CU; lifecycle, packet, rent and fee blockers remain, as do full randomized five-workload trials and independent review.

Next isolated candidate extends already verified layout-6 private reconciled scratch mutation to collateral credit/debit. These change only authenticated free balance and custody total; preserve all pending reserves, historic roster, seat identity, passive suffix/liabilities, sequence and epoch metadata. Retain eager header checks, precommit passive-liability equality, checked arithmetic and both vault floors, existing processor token authentication/CPI/post-transfer checks, full exclusive load and native post-transition validation. Standalone lazy and seat claim remain unchanged. New differential test with both sides, live range and unclaimed epoch compares full bytes and exact results against previous rescanned path, exercises low other-vault, overflow, bad generation, deposits/withdrawals both assets and subsequent claim. Run nine isolated gates including withdrawal and BID; no predicted CU savings claimed. Independent review pending.

## Collateral reuse verified; sequential single-epoch scan experiment

Exact 2501ba74 passed nine primary gates. Exact d6d8223a passed nine isolated gates: [full fill](https://github.com/en0ma/hybrid/actions/runs/46597633412/job/142484365034), [partial](https://github.com/en0ma/hybrid/actions/runs/46597633370/job/142476722154), [two-market](https://github.com/en0ma/hybrid/actions/runs/46597633327/job/142482146865), [stress](https://github.com/en0ma/hybrid/actions/runs/46597633530/job/142481816296). Lazy settlement unchanged 11,231/47,132/12,333/23,285/24,668 CU; lifecycle improved to 45,715/208,708/67,576/99,751/135,486 from 46,252/213,484/68,674/100,825/137,682. Stress successful lifecycle now 378 CU below Manifest 135,864, rejected CU 4,480 vs 7,158. Compact mixed/passive improve to 78,954/64,269; standalone lazy unchanged 85,486. Integrated ELF 351,560 bytes (+1,928) within unchanged cap. Rent, packet, fee and lazy settlement blockers remain; no full acceptance. Promoted d6d8223a after prior primary green; exact-head primary reruns pending.

Next isolated candidate replaces per-seat indexed slices in the existing one/eight-seat single-epoch scan with zipped sequential exact row/seat/pending iterators. Explicit exact section lengths prevent truncation or ignored trailing bytes; retain exact zero-tail proof, side specialization, every historical row/identity/price/sequence/weight/bitmap check, checked sums, both pending words and generic fallback. This is distinct from rejected b0a1b501 fixed-array conversion; no change to custody, CPI, fees, format or production. Extend existing sparse/out-of-order differential test with short/long section rejection including whole-row truncation. Seven child gates including partial, two-market and stress; actual savings unmeasured. Full randomized acceptance and independent review remain outstanding.

## Sequential journal scan verified; fixed-side claim accounting experiment

Exact d6d8223a passed nine primary gates; exact 2e20e82c passed seven isolated gates. [Paired comparator](https://github.com/en0ma/hybrid/actions/runs/46620644856/job/142565358644): lazy one/eight settlement 11,231/47,032 (previous 11,231/47,132), payout 3,322/31,808, execution 7,909/15,224, lifecycle 45,715/208,608. Integrated ELF 351,512 (-48). Partial/two-market/stress and standalone lazy/passive/mixed totals unchanged. Promoted 2e20e82c to primary with exact-head reruns pending. Eight-maker settlement deficit 5,674 CU vs Manifest 41,358, strict win needs 5,675; target 37,222 needs 9,810. No acceptance; lifecycle, packet, fee, rent, randomized trials and independent security review remain outstanding.

Next isolated experiment dispatches authenticated claim row side once into a private const-specialized accounting helper. Both lanes retain exact checked custody floors, both pre-vault checks, checked credit/debit/pending subtraction and payout-floor subtraction, original mutation order, and post-CPI checks. No change to public ABI, persisted state, token CPI or caller trust. Invalid side fails closed; valid row identity, generation, replay and amount checks precede dispatch. Extend native exact-byte oracle in both directions and one/eight seats to reject short opposite vault as well as short payout vault. Seven child gates; no savings or compilation claim pending CI.

## Six-maker batch milestone; initialization lifecycle experiment on serial baseline

Primary 3ace71c5 all nine exact-head gates green. Isolated signed batch six commit 067232bf [all six probes and audit passed](https://github.com/en0ma/hybrid/actions/runs/46653740955/job/142672954848). Same-ELF eight-maker serial / 3+3+2 / 6+2 settlement 46,642 / 39,170 / 36,939 vs Manifest 41,358. Six-lane 10.69% below Manifest at trial zero; payout 21,729 vs 26,222; settlement total bytes 2,216 vs 3,558, max 1,176 vs 462; fee 45,000 equal. Lifecycle 198,523 vs 135,762; rent 34,269,680 vs 12,242,800. ELF 361,928. All six rejection tests passed, late frozen sixth CPI rolled back five successful prior transfers. One-maker serial 11,170 vs batch 11,714; native mixed epoch/range suite 30 green at 540e95daa. Keep additive batch separate from original serial and do not declare acceptance. Full distributions, max packet, lifecycle, rent, signed mixed assets/epochs/live ranges and independent review remain outstanding.

[Six-lane signed receipt log](https://github.com/en0ma/hybrid/actions/runs/46653740955/job/142664495591) successful initialization 111,624 CU Hybrid (110,554 market/seat, 1,070 SPL vaults) vs 42,933 Manifest; deposits 31,064 vs 24,694, placements 18,896 vs 26,777, execute 15,210 vs 15,136, payouts 21,729 vs 26,222. Initialization is the largest remaining lifecycle opportunity. Separate child of verified serial primary 3ace71c5 changes only initialization zero checks: base uses existing exact bulk zero helper (large-input fallback unchanged), layout 4 checks only order suffix before base initializer, layout 5 checks pending/journal suffix before layout 4, layout 6 checks LP suffix before layout 5. Each disjoint section is checked once; all fallible checks still precede first write, all length/capacity/key/sqrt checks retained. Native independent clean-byte oracle plus every dirty byte and invalid keys at 1/8/max seats across layouts 0/4/5/6, rejects atomically. No changes to ABI, capacity, custody, orders, claims, batch, production or benchmark contract. Seven child gates; measure lifecycle setup savings and ensure settlement and feature metrics no worse before promotion. No local compile or performance claim.

## Initialization scan evidence and passive toolchain retry

Exact eb0c1edc passed six of seven isolated gates. [Full fill](https://github.com/en0ma/hybrid/actions/runs/46746264487/job/143005710261): settlement unchanged across all six lanes, lazy lifecycle one/eight 25,286/120,056 (previous 45,679/208,320; Manifest 41,618/137,262), ELF 352,680 (+592). Narrow lifecycle 22,921/94,653, eager 20,397/86,890. [Partial](https://github.com/en0ma/hybrid/actions/runs/46746264430/job/143001402823) lazy lifecycle 37,451, [two-market](https://github.com/en0ma/hybrid/actions/runs/46746264495/job/143002673049) 58,893, [stress](https://github.com/en0ma/hybrid/actions/runs/46746264778/job/143003894146) 75,236; settlement and stress rejections unchanged. Trial-zero lifecycle wins in all five lazy configurations, not randomized acceptance. Mixed and standalone lazy settlement unchanged. Passive [compare](https://github.com/en0ma/hybrid/actions/runs/46746264693/job/143001760635) failed closed on Wrong report. Both funded probes passed. Downloaded original artifacts 15540633769 (fast) and 15539449034 (compact) directly from the run: complete true, same head/run/Node/Solana/Surfpool and Surfpool digest, but host rustc 1.100.0 (0ef1bc386 2026-11-09) versus 1.100.1 (20ddd0171 2026-11-25). Unaccepted receipt sums fast/compact settlement 66,375/64,233 (unchanged), lifecycle 157,466/155,328. Pin both passive probe lanes to observed 1.100.1 and assert exact host version before build. SBF/Agave and Surfpool pins unchanged. Do not weaken auditor or declare failed gate green. Exact retry head seven gates pending; primary 3ace71c5 unchanged. Keep six-signer experiment separate pending complete initialization acceptance and same-ELF combination. Full randomized, rent, packet maximum, signed mixed-asset batch and independent security review still outstanding.

## Native batch verified; isolated signed compact batch experiment

Native eb0fa72b [29 tests passed](https://github.com/en0ma/hybrid/actions/runs/46647262951/job/142641689898). Primary 3ace71c5 full-fill rerun reproduces 11,195/46,744 CU; seven of nine gates complete at this checkpoint. [Two-trial mutation smoke](https://github.com/en0ma/hybrid/actions/runs/46642794340/job/142644584391) passed all eight probes and three aggregation tests on older 2e20e82c. Partial eager/lazy/Manifest settlement medians 9,967/12,333/11,817; stress 19,936/24,668/23,764; successful stress lifecycle medians 72,350/136,236/123,140. Trial-zero stress lifecycle win did not survive randomized median; retain all failures including packet/fee/rent. No acceptance.

New feature cu-hot-batch-claim adds research-only opcode 59 for layout 6, three distinct maker signer/destination pairs per signed transaction (native limit eight, signed limit three to retain existing receipt-auditor signature cap). Exact account/data lengths, all pairwise identities distinct, ownership and writable requirements, authenticated journal/pool, both classic SPL vaults, every owner signer and destination mint/authority, and derived payout asset agreement checked. Checked batch transition stages all rows; fixed classic transfer CPI per maker, both actual vault floors checked after each, transaction atomicity rolls back state and every prior transfer if later CPI fails. No public/default feature routing, no change to opcode 52. Separate signed diagnostic compares one/eight maker serial vs batch groups of at most three using identical full-feature ELF, same fixture, exact byte and wallet oracle, pinned Manifest and original trade rejections. Additional finalized failures for missing signer, destination alias, late bad generation, late frozen token destination (successful prior CPI required), replay; report all costs, never fold batch evidence into original serial acceptance. Original validator remains unchanged; separate batch validator retains economics and requires exact grouped payout roster and rejection evidence. Signed compile, packet size, rollback and CU unverified; mixed asset/epoch and live LP signed batches and independent review remain pending. No production changes.

## Mixed-epoch/asset native batch coverage

Exact 3ace71c5 primary all nine green, comparator reproduced 11,195/46,744. Exact dc86bcdb [signed batch diagnostic](https://github.com/en0ma/hybrid/actions/runs/46650355121) at checkpoint: one-maker serial and batch probes passed; eight-maker serial/batch in progress, no final audit or performance claim yet. Keep primary unchanged.

Isolated test-only child of dc86bcdb extends the native batch oracle with eight-seat account, three live epochs (ASK/BID/ASK), an already claimed historical roster row, three distinct claimant owners, live passive range with fees from both passive directions, and out-of-order mixed-asset payouts. Compare every payout and final account bytes against independently reloaded serial claims, assert passive suffix/liability and protocol fee preservation, reject prior claim late in batch and either short vault without modifying state or ephemeral slot mask; reload and reuse a fully claimed slot, reject old epoch and claim new epoch, then redeem the range. No implementation/ABI/build feature change. Native exact-head test pending; signed mixed-asset/epoch and LP batch rollback evidence still required. No promotion or release acceptance.

## Signed batch win; six-signer packet experiment

Exact dc86bcdb [signed batch comparator](https://github.com/en0ma/hybrid/actions/runs/46650355121/job/142660813686) all four probes and audit passed. Same-ELF serial/batch one maker settlement 11,170/11,714 vs Manifest 11,852; eight maker 46,642/39,170 vs 41,358 (5.29% below Manifest, 16.02% below same-ELF serial). Eight payout 31,432/23,960 vs 26,222, settlement transactions 9/4 vs 9, packet bytes 3,900/2,498 vs 3,558, max packet 460/729 vs 462, settlement fees all 45,000. Lifecycle serial/batch 208,226/200,754 vs corresponding Manifest 137,262/135,762 (fixture timing varies); rent 34,269,680 vs 12,242,800. ELF 361,928 within budget. Every signed negative passed including late successful CPI rollback, no omitted actual payouts. Native 540e95daa [30 tests green](https://github.com/en0ma/hybrid/actions/runs/46652427498/job/142659859701) including mixed epoch/asset/LP and reuse. Primary 3ace71c5 nine green; keep unchanged. First additive batched lazy settlement win, not original serial or M86 acceptance; requires 1,948 further CU savings for trial-zero 10% target, plus lifecycle/rent/packet-max/independent review and randomized trials.

Next isolated candidate from 540e95daa increases signed opcode 59 batch bound to six, no native bound or account format changes. Measure serial, 3+3+2, 6+2 across identical full-feature ELF and original one/eight fixtures. Larger signature allowance is explicitly opt-in and restricted to opcode 59; old three-signature receipt limit remains default, original wire reconstruction and 1,232-byte cap retained. Add finalized oversized-count rejection and freeze the last destination of the entire chosen batch; require every preceding token CPI success and exact state rollback. Preserve all individual signer/destination/asset/alias and per-CPI actual floor checks. Estimated max six packet 1,176 bytes from previous 729 + 3*149, not verified until actual signed evidence. One-maker serial preferred by prior evidence. Full six-signer compilation/runtime/packet/rollback pending, no promotion. Mixed-asset signed and passive batch tests still outstanding.

## Verified initialization retry; combined batch/full-fill smoke

Exact e45302e2 seven isolated gates all green, including [passive](https://github.com/en0ma/hybrid/actions/runs/46758578193/job/143045614766) (fast/compact settlement 66,375/64,233; lifecycle 157,466/155,328). [Full-fill](https://github.com/en0ma/hybrid/actions/runs/46758577837/job/143049435748) reproduced lazy settlement 11,195/46,744 and lifecycle 25,286/120,056, all other settlement lanes unchanged; integrated ELF 352,680. [Partial](https://github.com/en0ma/hybrid/actions/runs/46758577113/job/143044873050), [two-market](https://github.com/en0ma/hybrid/actions/runs/46758578308/job/143046193048), [stress](https://github.com/en0ma/hybrid/actions/runs/46758577077/job/143047116950) reproduced lazy lifecycle 37,451/58,893/75,236 and settlement 12,297/23,213/24,596. Mixed and standalone lazy settlement unchanged. Promoted e45302e2 to primary after all seven green; nine exact-head primary reruns pending.

Combined child of e45302e2 imports the exact verified batch-six program/state and test changes (including 30-test mixed native coverage) with the verified disjoint initialization hunks applied unchanged. Existing primary workflows and serial claims retained. Signed batch feature remains opt-in. Extend existing separate auditor for explicit trial-index artifacts, same ELF/toolchain across lanes and trials, distinct actor/mint and receipt evidence across trials per configuration, actual receipt-derived lifecycle fees/packets, max packet, rent/footprint and negative-cost reporting. Two independent fixture trials per serial/3/6 and one/eight maker (12 shards, max parallel four), optional 20-trial dispatch (120 shards) not started. Exact host Rust 1.100.1 and Node 22.23.5; existing SBF and Surfpool pins. Original benchmark acceptance remains separate; no extrapolated combined CU claim. Native/signed compilation, economic equality, larger rollback, statistical audit and all combined measured costs pending. Mixed signed batches and remaining five-workload/rent/packet/security blockers unchanged.

## Operator-approved research closeout (2026-12-01)

PR #86 advanced to the verified combined 09cae2a5 implementation, with full two-trial audit [46761741746](https://github.com/en0ma/hybrid/actions/runs/46761741746/job/143076830748). Operator accepted deferring remaining rent, maximum packet, fee and statistical-testing limitations to [follow-up #87](https://github.com/en0ma/hybrid/issues/87). See the operator closeout disposition in 86-manifest-performance.md for exact results, residual settlement deficits, unchanged historical gates and pending exact-head CI/independent security review. Freeze further optimization for M86. This is research closeout only, not full competitive acceptance or launch permission. The seat-direct candidate 1062a530 remains isolated and is not included in the selected implementation.
