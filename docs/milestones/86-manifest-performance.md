# Milestone 86: Beat pinned Manifest benchmarks

Status: research closeout approved by operator on 2026-12-01; merge pending exact-head CI and independent security review. Based on merged M84 `1f42870d40cac197052ff5b5b890584f7f6d7fef`. M85 (production security, PR #84) remains a separate milestone. M86 may be developed alongside audit preparation, but **both M85 and M86 must be accepted before launch approval**. No public deployment, mainnet activation, or relaxation of security invariants is authorized.


## Operator closeout disposition — 2026-12-01

The operator agreed to defer the remaining rent, packet-size, fee and statistical-testing limitations to follow-up [#87](https://github.com/en0ma/hybrid/issues/87) and focus on reviewing and merging PR #86, rather than continuing optimization within M86. This is a scoped research closeout decision, **not a finding that the original competitive acceptance gates all passed**. The original objective, thresholds, exit checklist and failing evidence below are retained as the historical benchmark contract and follow-up requirements. No change to security, correctness, feature-preservation or production authorization requirements is approved.

### Evidence selected for closeout

- Exact serial primary `e45302e2`: nine primary workflows and seven isolated gates passed; [full-fill audit](https://github.com/en0ma/hybrid/actions/runs/46758577837/job/143049435748). All five lazy workloads beat Manifest on successful lifecycle CU in trial zero.
- Exact combined implementation `09cae2a5`: [12 funded probes and two-trial distribution audit](https://github.com/en0ma/hybrid/actions/runs/46761741746/job/143076830748) passed. Eight-maker six-signer batch settlement median 36,939 vs 41,264.5 CU (10.48% lower), p95 36,939 vs 41,358; lifecycle median 111,009 vs 141,097 (21.32% lower); settlement bytes 2,216 vs 3,558; lifecycle bytes 11,812 vs 11,940; settlement fees equal at 45,000 lamports. Same ELF 362,520 bytes. One-maker serial median 11,170 vs 11,850 CU, below 10% advantage target. The signed batch remains an additive, opt-in research path. All original paths remain available; no batch requirement is imposed on makers.
- [Six-signer signed rollback audit](https://github.com/en0ma/hybrid/actions/runs/46653740955/job/142672954848) demonstrated complete rollback after five successful token transfers and a sixth failed CPI. [Native mixed-epoch/asset/live-range suite](https://github.com/en0ma/hybrid/actions/runs/46652427498/job/142659859701) passed all 30 tests. These do not substitute for independent review.

### Explicitly retained limitations

Eight-maker maximum packet 1,176 vs 462 bytes; lifecycle fees 195,000 vs 175,000 lamports; footprint 6,362 vs 2,026 bytes; allocated rent 34,269,680 vs 12,242,800 lamports. Eight-maker individual settlement remains slower (46,642 vs 41,264.5 CU); lazy partial/stress trial-zero settlement remains slower (12,297 vs 11,898 and 24,596 vs 23,732 CU). Two trials are not the original 20-per-scenario acceptance study. Signed mixed-asset/epoch/live-LP batch evidence and complete differentiated distributions remain incomplete. Follow-up #87 tracks these unresolved competitive/evidence items; report them without claiming all-five victory or silently changing the original gates.

### Merge-only closeout checklist

- [x] Operator disposition to defer listed performance limitations recorded; follow-up #87 opened.
- [x] PR #86 advanced to the verified combined research implementation.
- [ ] Exact final PR head passes all normal CI and security/regression gates; no unresolved review findings; obtain independent security review receipt for the changed architecture.
- [ ] Merge only the reviewed, exact tested head with no production activation; record merged commit and scoped M86 research closeout. M85 (#84) remains separate. Full original competitive acceptance and production readiness are **not** certified by this closeout.

Do not stack pending seat-registration or other unreviewed optimization candidates onto this PR. The seat-direct experiment remains isolated for follow-up. No public network deployment or launch is authorized.


## Objective

Deliver a demonstrably faster and more capital-efficient Hybrid active-book path than pinned Manifest, not a favorable subset or an estimated improvement. M84 found large disadvantages, particularly proof/claim compute and allocated account footprint. Keep every M84 result as the immutable pre-optimization baseline. Preserve deterministic execution, ownership and price/quantity semantics, solvency, replay protection, permission boundaries, recoverability, and the existing SBF, fuzz, CU and ELF limits.

## Verified starting point

M84 exact head `594cc938d54865c6fd7b23d64b14f35bc0f4d338`; Manifest `d04b7aa90b098ba64ebcdf398e9a24d89a9114d8`; Agave v4.3.0 and Surfpool 1.8.0. [Consolidated verified run 46145563649](https://github.com/en0ma/hybrid/actions/runs/46145563649), aggregate job 140983758668. [M84](84-empirical-benchmarks.md) records previous runs and scope. The table is actual execution plus all external-wallet maker payouts, summed across markets where applicable. CU can vary by PDA bump; these are reference observations, not fixed future caps.

| Workload | Hybrid settlement CU | Manifest settlement CU | Hybrid final allocated lamports | Manifest final allocated lamports |
|---|---:|---:|---:|---:|
| One maker | 309,874 | 11,848 | 42,722,800 | 6,553,200 |
| Eight makers | 1,956,231 | 41,218 | 51,257,200 | 12,242,800 |
| Two-market inventory | 588,231 | 23,704 | 85,445,600 | 13,106,400 |
| Partial fill / cancel / replace / retry | 104,131 | 11,736 | 38,658,800 | 7,366,000 |
| Adverse-price stress | 187,276 | 23,724 | 77,317,600 | 14,732,000 |

Stress negative-attempt CU: Hybrid 30,802; Manifest 7,162; same failed transaction fees (10,000 lamports per protocol). Footprint is allocated rent-bearing state, not fees.

## Non-negotiable competitive acceptance gates

1. All five original paired scenarios execute against **actual pinned SBF** with identical funding, actor distribution, mints, gross quantity/price, external-wallet payout endpoint and failure/recovery behavior. Use the committed M84 workload contract, not a new hand-selected comparison. Keep old lazy path and active path separately measured; a new fast path may win only if it preserves the scenario's complete economic and security semantics. Report fee differences and all setup/mutation/payout/failure costs; do not move work outside the measurement window.
2. On every scenario, optimized Hybrid median **total settlement CU strictly below Manifest**, with a target of at least 10% lower and p95 no higher. Measure at least 20 independent randomized paired fixtures per scenario, with identical actor keys and funding in each pair, reproducible seed list, pinned toolchain/builds and published raw observations. Report min/median/p95/max, paired ratios and uncertainty; do not select favorable PDA bumps. Gate on the concurrent measured Manifest result, not a historic constant. A short CI smoke lane may precede the full release benchmark but cannot substitute for it.
3. End-to-end successful lifecycle CU, packet bytes, total network fees and final allocated state lamports must each be no worse than Manifest for equivalent measured work. For stress, total incurred CU includes the actual failed withdrawal transactions, and failed transaction CU must not exceed Manifest. Include creation costs with equivalent signed setup (M84 seeded Hybrid setup is not comparable). If a trade-off or semantic mismatch makes a gate infeasible, retain the failing result and seek explicit operator decision; do not declare victory by changing the gate. No reduction in payout accessibility, fill quality or available inventory.
4. Preserve or improve custody floors, strict receipt identity/finality, exact error rejection, checked arithmetic, proof domain separation, single-claim/replay rejection, cancellation/replace behavior, cross-market isolation, bounded resource use and existing security tests. Require independently reviewed changes, no unresolved review findings, exact-head all CI green and a dedicated security review receipt. No production launch on the strength of a benchmark alone.

## Mandatory feature-preservation acceptance gate (operator clarification)

M86 optimizes implementation, not away Hybrid's differentiating features.
No launch, merge acceptance, or claim of competitive victory may depend on
removing compressed passive liquidity, hybrid active/passive matching,
pro-rata allocation, authenticated lazy epochs and Merkle claim/payout,
cross-market inventory, maker order lifecycle, or custody/replay/solvency
guarantees. All existing supported paths must remain usable, with
documented ABI compatibility and regression evidence. Any direct credit
path is additive, not a replacement for lazy or hybrid settlement.

Require three separately reported, exact-head funded evidence categories:

- **Comparable active order-book workloads:** all five original M84
  scenarios with complete economic, external-wallet, fee, signed setup
  and failure/recovery equivalence. Retain original lazy/active results;
  label direct-credit and batched variants separately. Only a valid
  equivalent path may qualify under the existing 100-observation gate.
- **Lazy/pro-rata differentiated workloads:** same-tick ASK/BID partial
  and full allocations, multi-price and linked-page execution, multiple
  pending epochs, out-of-order claims, replay rejection, failed payout
  rollback, and final external wallet/custody/reserve reconciliation.
  Include small and large supported rosters, actual account/packet/CU/
  fee/rent costs, and compare against Hybrid's pinned pre-optimization
  feature baseline with no dropped scenarios. Report failures.
- **Compressed passive and hybrid differentiated workloads:** signed
  pool/position open, passive swaps, mixed active/passive execution
  through existing supported paths, boundary crossing, settlement and
  withdrawal, insufficient collateral/price-limit failures, aggregate
  vault coverage and final balances. Keep exact economic semantics and
  show actual complete lifecycle costs. Use a separate feature baseline
  and report unsupported comparable Manifest semantics explicitly; do
  not claim a Manifest feature win from incomparable workloads.

Define and pin the differentiated benchmark contracts before running;
require exact-head reproducible evidence and independent security review
of any new routing or settlement method. No feature may be silently
disabled, no lazy feature cost hidden, no reduced-scope comparison and no
changed competitive threshold. If a differentiated feature regresses,
retain the result and require explicit operator disposition before
acceptance. These gates supplement, not replace, the existing five-case
competitive acceptance and M85 launch dependency.

## Implementation phases

- [ ] **P0 — Profile and reproduce.** Freeze M84 baseline; instrument instruction-level CU attribution in SBF (claim proof/hash verification, PDA derivation, deserialization/serialization, SPL CPI, rent/initialization), measure worst-case account fanout, publish reproducible profiling and optimization budget.
- [ ] **P1 — Fast active-book execution.** Profile active-only fill, cancellation, replacement, deposit and withdrawal; eliminate redundant reads/copies/derivations with authenticated domain checks, minimize hot-path account metas, use checked bounded arithmetic and efficient layout. Do not bypass custody or token owner validation.
- [ ] **P2 — Settlement architecture.** Investigate direct credit plus safe aggregated external payout, amortized proof verification or a bounded batch claim; compare eager vs lazy by fanout and actual full payout costs. Maintain existing lazy epoch/proof behavior and compatibility until migrations and adversarial tests prove otherwise; no trusting off-chain roots or unsigned payouts. Evaluate compact authenticated state and reclaimable epoch rent without losing replay protection.
- [ ] **P3 — Cross-market and stress.** Optimize local collateral/seat layout and locked-withdraw rejection, exact signed receipt reconciliation and concurrent state isolation. Measure any shared collateral design separately and only after aggregate solvency and adversarial testing; do not call unimplemented global reuse a win.
- [ ] **P4 — Competitive evidence gate.** Repeat all five workloads with complete receipt/state evidence, signed equivalent market creation, distribution summaries and failing-case retention. Add machine-enforced per-case thresholds, regression tests for missing/altered evidence, and an artifact with pre/post comparison. Preserve M84 baseline and negative results.
- [ ] **P5 — Review and close.** Differential/fuzz, SBF/ELF, security review and independent audit of any changed settlement architecture; report migration and rollback plan. Merge only exact tested head, sequentially with main; rebase M85 as needed. Require M86 acceptance plus M85 production approval before launch.

## Out of scope

No claim about passive/AMM superiority, Manifest global/reverse order competitiveness, oracle-driven liquidation, or mainnet latency from these local ASK workloads. Separate benchmark contracts required for those claims. No security or correctness concession to beat a CU number.

## Exit

- [ ] Five paired workloads meet competitive gates and all negative/finality/solvency checks.
- [ ] Exact-head existing CI and expanded empirical gate green; full release distributions archived.
- [ ] Independent security review and M85 integration/launch dependency recorded.
- [ ] Operator accepts performance evidence and authorizes merge; production activation remains separately authorized.

## P0 implementation increment 1: bitmap hot path and receipt attribution

Source inspection found `FrozenEpochView::decode` scanning 4,096 seats individually, even for a one-maker epoch. Each atomic claim decodes the epoch during verification, again before payout and again inside record_claim. Replace the per-seat loop with 64 little-endian u64 words and population counts; enforce the same roster boundary, zero tail, claimed count, exact account length and existing replay/remaining liability checks. No state layout/ABI change, no omitted check, no migration. Native differential tests compare against the former per-seat reference across every roster boundary and randomized masks, including distant out-of-roster bits and mismatched count. Existing funded claim/replay/rollback and SBF/ELF gates must pass unchanged. This is a source-identified optimization hypothesis, not a measured improvement until exact-head CI runs.

The paired benchmark rollup adds per-stage/opcode transaction CU attribution from the exact finalized signed instruction data, including separately rejected withdrawal receipts. It includes all transaction overhead/CPIs, not exclusive syscall timing; later P0 profiling will isolate claim decode, proof hashes, PDA and SPL CPI. Full 20-trial distributions, matching Manifest, rent/packet parity and all M86 exit gates remain pending.

## P0 increment 1 verified; increment 2 removes redundant authentication work

Exact head `b716326` [five-workload empirical run 46149198461](https://github.com/en0ma/hybrid/actions/runs/46149198461) and funded lifecycle passed; Codex exact-head code review clean. [PR Gate 46149204038](https://github.com/en0ma/hybrid/actions/runs/46149204038) failed Clippy's constant-size chunks_exact lint, not a settlement test. Fix using as_chunks::<8>() with exact existing length check. Do not suppress lint or alter guardrails.

| Workload | M84 closeout settlement CU | M86 first measured settlement CU | Same-run Manifest CU |
|---|---:|---:|---:|
| One maker | 309,874 | 106,048 | 11,848 |
| Eight makers | 1,956,231 | 407,535 | 41,286 |
| Two markets | 588,231 | 216,579 | 23,696 |
| Partial fill / replace | 104,131 | 84,631 | 11,736 |
| Adverse stress | 187,276 | 185,776 | 23,472 |

Single-maker opcode 40 claim 37,124 CU; eight claims total 314,856 CU (36,327–60,351 each); opcode 41 execute 68,924 / 92,679 CU. Active opcode 16 trade 70,048 CU and opcode 14 payout 14,583 CU in partial case. These are transaction totals, not isolated instruction measurements; random PDA bumps can vary across runs. Bitmap change produced a substantial observed gain for lazy claims but no competitive win; active-path fluctuations are not attributable to this change.

Next claim increment returns the already authenticated epoch and maker balance from the private verifier to the immediate atomic payout caller, removing redundant epoch decoding and maker PDA derivation. Check the original discriminator for each mode (38 read-only, 40 writable); remove copying and rewriting the claim input. Retain all existing signer, ownership, proof, seat, reserve, vault floor, CPI, and final record_claim revalidation checks. No CPI or writes between authentication and consumption, no ABI/layout change. Full native, funded SBF, replay/rollback, bytecode, compute, review and empirical checks required on the new head before acceptance.

## Increment 2 verified; active-book repack and maker-load increment

Exact head `ea24d0a` passed all seven workflows, including [PR Gate 46150493103](https://github.com/en0ma/hybrid/actions/runs/46150493103), [five paired funded workloads 46150493120](https://github.com/en0ma/hybrid/actions/runs/46150493120), and clean code review. Observed settlement CU (Hybrid / Manifest): one maker 106,903 / 11,848; eight makers 350,162 / 41,221; two markets 209,289 / 23,696; partial 105,622 / 11,910; stress 178,258 / 23,472. Eight-maker opcode 40 total fell from 314,856 to 255,992 CU; single claim 33,488 CU; variable PDA costs confound single observations. No competitive win.

Next increment removes the duplicate maker balance decode on eager buy/sell: program owner, market binding and canonical PDA are still checked, with the discovered owner taken from decoded state, and fill owner matched against the authenticated sidecar. Explicit-owner callers keep their previous checks and ordering. For compacted ASK/BID pages, survivors are already sorted and unique from the validated input chain and quantity-only fills; write them directly into default-initialized pages/sidecars in the same order rather than repeated sorted insertions. Complete output validation stays in place; existing page/link/owner, fill-index and quantity checks retained. Tests compare the complete rebuilt structs including zero tails, links and owner arrays against legacy insertion for every count from zero to two full pages. No ABI changes or relaxed checks. Fresh native/SBF, CU/ELF, funded and review gates required.

## Increment 3 verified; shared Q64 arithmetic optimization

Exact head `46fb5d3` passed all seven workflows, [PR Gate 46152342430](https://github.com/en0ma/hybrid/actions/runs/46152342430), [five funded paired workloads 46152342440](https://github.com/en0ma/hybrid/actions/runs/46152342440), clean review. Observed settlement CU (Hybrid / Manifest): one maker 96,403 / 11,852; eight makers 353,162 / 41,309; two markets 230,289 / 23,696; partial 78,950 / 11,732; stress 183,410 / 23,732. Partial path observed opcode 16 at 62,870 CU; previous 83,542 CU. Fixture PDA variance precludes attributing all observed movement to the third increment. No competitive win.

Next increment replaces unnecessarily checked 128-bit limb products with explicitly bounded u64-by-u64 products into u128 in the shared Q64 multiply, and computes the fractional remainder alongside the floor. High-product range check and checked accumulation/ceil preserve all former overflow checks. This is general arithmetic, not an integer-price-only shortcut or altered rounding. Preserve the former implementation as a native differential oracle, compare boundary combinations and 40,000 deterministic randomized comparisons across full-width and smaller operands, including exact and fractional rounding and overflow. No ABI change; all existing engine/fuzz, native and funded SBF settlement, CU/ELF, review and empirical gates remain mandatory. No measured improvement claimed before exact-head execution.

## Increment 4 verified; sparse book codecs and reproducible trial keys

Exact head `5699801` passed all seven workflows, [PR Gate 46154016790](https://github.com/en0ma/hybrid/actions/runs/46154016790), [funded paired workloads 46154016885](https://github.com/en0ma/hybrid/actions/runs/46154016885) and clean code review. Observed settlement CU (Hybrid / Manifest): one maker 102,455 / 11,852; eight makers 379,162 / 41,348; two markets 209,393 / 23,696; partial 76,242 / 11,732; stress 173,494 / 23,472. No statistically demonstrated incremental improvement: randomized fixture keys confound comparisons. Preserve all results, including regressions. No competitive win.

Next increment decodes only live ASK/BID entries and owner slots after checking every unused serialized byte is zero with safe word-level reads. Clear reused scratch tails and retain full order validation; no account layout, encode, validation, price or settlement semantic change. Tests cover every occupancy, stale scratch, and poisoning every unused byte of empty book and owner pages. Existing funded and SBF gates required. Public deterministic disposable fixture keys are derived by SHA-256 domain (scheme, scenario, trial index, key index), only after the existing explicit local offline endpoint guard. CI fixes trial 0 and requires its scheme/index in exact-head evidence. Distinct scenario/trial domains and unused actor checks are tested; keys are not secrets and must never be used with real assets or public networks. This creates repeatable PDA inputs for future comparisons; it is NOT the required 20-trial distribution, signed equivalent setup, or a statistical performance result. Release distribution/gate remains pending.

## Increment 5 deterministic baseline and eager settlement diagnostic

`c702630` passed all five deterministic trial-0 workloads ([run 46155551423](https://github.com/en0ma/hybrid/actions/runs/46155551423)); two format gates failed. Formatting-only `bbbdd2f` passed full PR Gate [46155975978](https://github.com/en0ma/hybrid/actions/runs/46155975978), funded lifecycle and clean review; four completed exact-head shards in [46155976000](https://github.com/en0ma/hybrid/actions/runs/46155976000) reproduced the exact previous transaction CU, with the eight-maker shard still running when inspected. Trial-0 settlement CU (Hybrid / Manifest) from complete c702630 run: one maker 94,318 / 11,852; eight makers 416,886 / 41,358; two markets 224,619 / 23,704; partial 74,228 / 11,898; stress 152,966 / 23,732. This is a stable fixture baseline, not a 20-trial distribution.

Architectural experiment: retain the original fee-bearing opcode 41/40 lazy pair exactly; after both primary full-fill protocols finish, run an independent existing eager opcode 16/14 full-fill path (one/eight makers), same actor identities and gross quantity/price, fresh independently funded mints/accounts, zero protocol fee and no epoch. Reconcile all maker credits before payout and final SPL wallets/custody/zero residual orders, require unique exact finalized transaction receipts and complete footprint, reject unexpected epoch. Aggregate the eager alternative separately and make its evidence mandatory for those two shards. No change to on-chain settlement semantics and no substitution for lazy benchmark or competitive gate. Different market keys imply PDA variance; zero fee and FIFO versus pro-rata are explicit semantic differences, even though complete fill payouts match. This experiment informs whether direct credits reduce total CU/rent before any architecture changes. Fresh full verification needed.

## Increment 6 verified; single-page in-place fill compaction

Exact head `dfd8c60` passed seven workflows, [PR Gate 46157075717](https://github.com/en0ma/hybrid/actions/runs/46157075717), [funded paired workloads plus eager diagnostic 46157075728](https://github.com/en0ma/hybrid/actions/runs/46157075728), clean review. Formatting-only predecessor `bbbdd2f` also completed all five workloads. Trial-0 primary CU repeated exactly. Eager diagnostic one maker: 64,036 settlement CU (execute 50,956; payout 13,080), 107,770 lifecycle CU, 6,090 final bytes, 37,439,600 lamports allocated. Eight makers: 266,316 settlement CU (execute 115,176; payouts 151,140), 577,130 lifecycle CU, 6,874 final bytes, 45,974,000 lamports allocated. Lazy primary 94,318/416,886 settlement CU; Manifest 11,852/41,358. Eager eliminates epoch allocation (912 bytes and 5,283,200 lamports in these fixtures) but remains more expensive than Manifest and differs in fee/allocation semantics. Distinct market keys confound isolated attribution; no competitive win.

Next increment optimizes one-page eager ASK/BID compaction: after the existing full input chain/sidecar validation, prevalidate every fill (positive quantities, strictly increasing in-range indices, no overfill), then compact survivors in one forward pass with parallel owners, zero tails, canonical detached links, full output validation. Avoid intermediate flattened entries allocation and page reconstruction; multi-page path unchanged. Existing live pages are encoded by reference rather than copied into a temporary; retired pages still use the canonical detached default. Native differential tests compare all occupancies and fill-index pairs with independent reverse-removal reference, verify zero tails/links and reject duplicate indices without mutating input. All prior custody, authority, replay, arithmetic, SBF/ELF and funded gates remain mandatory. This is an active-path implementation increment, not a new fee-bearing eager architecture or a competitive acceptance result. Fresh exact-head evidence required.

## Staged distribution verifier (separate branch until increment 7 is verified)

The release distribution diagnostic aggregates exactly 100 raw reports (five scenarios × trials 0–19), invokes the existing exact-head paired receipt/state validator and requires a consistent build/runtime identity. Reject duplicate trials, reused primary fixture identities, market addresses and receipt signatures. Report min/median/nearest-rank p95/max and paired settlement ratios, with a descriptive 6th–15th order-statistic median interval. Strict median win and p95 parity are mandatory, 10% target reported separately; conservatively require lifecycle, incurred packet/fee, final rent and failed CU parity in every trial. Include failed transaction cost. Raw eager diagnostic remains separate. Missing or malformed inputs fail closed; valid but losing measured gates produce exit 2 and preserve the summary. The verifier **cannot approve a release**: equivalent signed setup is still absent, and independent security review and approval remain outstanding. No 100-shard campaign dispatched. Run unit tests with `node --test src/m86-distribution.test.mjs` from devnet-demo; aggregate with `node src/m86-distribution-cli.mjs EXPECTED_HEAD RAW_REPORT_DIR CI_RUN_ID`.

## Increment 7 verified; distribution workflow integration

Exact head `9359b6a` all seven workflows passed, [PR Gate 46159326042](https://github.com/en0ma/hybrid/actions/runs/46159326042), [funded benchmarks 46159326057](https://github.com/en0ma/hybrid/actions/runs/46159326057), clean code review. Deterministic trial-0 settlement CU (Hybrid / Manifest): one maker 94,286 / 11,852; eight makers 416,882 / 41,358; two markets 224,555 / 23,704; partial 73,122 / 11,898; stress 150,754 / 23,732. Eager diagnostic 62,996 / 264,198 CU versus previous 64,036 / 266,316. Stress failed CU 26,302. No competitive win.

Integrate staged verifier into PR #86. Ordinary PR and default manual runs retain five trial-0 shards; explicit manual `full_distribution=true` fans out 100 independently isolated case/trial shards with maximum 10 concurrent jobs. Each uploads a case/trial-specific raw report and logs; full aggregator requires every shard green and all 100 artifacts, filename/content binding, same CI run, exact head, build and toolchain identities. Losing measured gates fail the full diagnostic and preserve raw and summarized results. Unit tests execute in normal smoke shards. The full distribution is opt-in due to CI cost; not dispatched on this increment. Signed equivalent setup remains a blocker and no release approval is possible from these diagnostics. Fresh exact-head review and CI required.

## Increment 9 staged: zero-copy claim proof and leaf preimage

Based on distribution integration head `0775eb5`. Opcode 38/40 proof siblings are borrowed as fixed 32-byte chunks of the existing instruction data instead of allocating and copying a Vec. Enforce the same maximum depth, exact proof length, odd-node duplication, consumed-depth and root checks. Leaf hashing uses the already validated little-endian seat and contiguous weight/amount bytes, preserving SHA-256 domain and exact field order; decoded amounts remain mandatory for all semantic checks and payout accounting. No ABI, state layout, authority, replay, custody or claim accounting change. Native differential test compares the prior field-by-field hash over 128 boundary and deterministic mixed vectors and both opcode modes. Existing funded odd-roster, replay, rollback, native/SBF, CU and ELF gates remain mandatory. This is an unmeasured source-level optimization; no competitive improvement is claimed. Do not advance the active PR until its preceding exact-head funded smoke evidence is complete. Full distribution, signed setup equivalence and independent security review remain pending.

## Increment 9 verified; increment 10 partitions bitmap validation

Exact head `aeabbc6` passed all seven workflows, [PR Gate 46167990908](https://github.com/en0ma/hybrid/actions/runs/46167990908), [funded paired workloads 46167990954](https://github.com/en0ma/hybrid/actions/runs/46167990954), clean exact-head Codex review and zero unresolved threads. The formatting-only fix followed the two rustfmt failures on eaab24e. Deterministic trial-0 settlement CU (Hybrid / Manifest): one maker 94,018 / 11,852; eight makers 412,834 / 41,358; two markets 224,019 / 23,704; partial 73,122 / 11,898; stress 150,754 / 23,732. Eager diagnostic unchanged at 62,996 / 264,198 CU. Relative to the verified increment-7 fixture, lazy path observations fell by 268, 4,048 and 536 CU respectively; no competitive win, no distribution or statistical claim.

Next increment splits the validated fixed-size epoch bitmap into full live words, an optional partial word and unused words. Count live bits, reject every set bit outside the roster, and retain count/remaining liability and record_claim revalidation. No layout, ABI, replay, authorization or error-code change. Existing reference differential tests remain; added a poison test for every unused seat across representative roster boundaries and invalid length/count. Fresh exact-head native/SBF, funded, CU/ELF, empirical and review gates required; benefit not measured yet.

Signed setup blocker: current benchmark seeds the market header, book pages, owner sidecars, custody and token vaults, while Manifest signs market creation. The existing dispatcher has signed custody (11), maker balance (12), page lifecycle (27/28) and reserve (39) instructions but no zero-state market-header initializer. A separate design/test increment must establish authenticated initial market/header/owner-sidecar creation, signed vault creation and complete equivalent receipt/cost accounting; do not substitute seeded rent for signed creation or silently change the primary workload. Full distribution remains opt-in; independent security review and launch authorization remain outstanding.

## Increment 11 staged: signed active market initialization foundation

New opcode 47 has fixed initial active-only defaults (Q64 sqrt price, zero passive liquidity, unit lots, sequence 1). It takes the opcode 11 custody account prefix plus the four canonical head page/sidecar PDAs, with signed rent-exempt exact-size zero market storage allocated by the System Program. Reject wrong owner, missing signatures, existing/nonzero header, duplicate accounts, wrong head PDAs and nonzero vault inventory. Reuse existing signed custody activation, create all four canonical empty heads and bind owner sidecars in the same atomic instruction; no intermediate uncollateralized market becomes visible. The SBF test signs market creation, checks failed-decimal rollback, successful custody/head bytes and replay rejection. This adds a new opcode, not a change to existing market layout or legacy instructions. SDK builder, signed SPL vault creation, adversarial coverage, benchmark receipt integration and full equivalent setup remain pending; seeded M84 benchmark stays untouched. No local Rust formatting, build or SBF validation available; stage separately until previous exact-head CI completes. Requires full security and bytecode review before integration.

## Increment 10 verified; signed initializer vault hardening

Exact head `e620030` passed all seven workflows, [PR Gate 46171511693](https://github.com/en0ma/hybrid/actions/runs/46171511693), [five funded paired workloads 46171511829](https://github.com/en0ma/hybrid/actions/runs/46171511829), exact-head clean Codex review and zero unresolved threads. Trial-0 settlement CU Hybrid / Manifest: 93,146 / 11,852; 405,858 / 41,358; 222,275 / 23,704; 73,122 / 11,898; 150,754 / 23,732. No competitive win. Full distribution not run.

Before promotion of increment 11, require both newly bound vaults to be exactly 165-byte classic SPL accounts, initialized (not frozen), zero balance, no delegate/delegated amount, no native reserve and no external close authority. Reuse opcode 11 mint and canonical authority checks. This is deliberately restricted to non-native classic SPL vaults, not a change to existing opcode 11 behavior or a claim about external mint governance. Add negative SBF cases for unsafe vault states; fresh exact-head review and full CI required. Signed benchmark setup is still pending SDK builder, real signed SPL vault creation and receipt integration.

## Increment 12 staged: SDK market initializer descriptor

Export `initActiveMarket` from the existing dependency-free instructions entry point with exact opcode 47 data and thirteen ordered account metas. Validate both decimal bytes without coercion, require every account, reject duplicate account identities, and preserve market/payer signing requirements. Tests cover complete ABI flags, missing/aliased accounts, invalid and boundary decimal values, and equivalent byte-key identities. No network submission, PDA derivation, system allocation or vault creation is hidden in the builder; the caller remains responsible for those operations and on-chain validation. The prior initializer head b092896 received clean Codex review and passed funded lifecycle, but Main Verification and PR Gate stopped at three rustfmt differences in the new test. Formatting-only correction b42280b applied from exact CI logs. This SDK increment is staged separately pending that head's full verification; signed SPL setup and benchmark receipt integration remain outstanding. No local test execution is claimed.

## Increment 13 staged: signed SPL vault and market setup plan

Pure devnet-demo setup planner produces three explicit v0-compatible transaction groups: signed System Program allocation plus classic SPL InitializeAccount3 for each vault, followed by signed market allocation plus opcode 47. Each allocation and its initialization remain atomic; derive all canonical head/custody/vault-authority PDAs, reject account aliases, native mints and invalid rent. No RPC, signing or submission in the planner. Unit tests decode real System Program instructions, check token owner preimage, canonical addresses and market ABI, and locally construct/sign v0 transactions to enforce two signatures and packet ceiling. Tests are written but not executed here. Separate vault transactions need explicit finalized receipt verification (the M84 auditor requires a target market instruction, which SPL vault initialization does not have). Do not count a seeded vault or exclude signed setup costs; integrate the new receipt type and complete lifecycle accounting before changing the primary paired workload. Active PR remains b42280b until its final empirical shard completes; SDK and setup planner are stacked on a separate branch. No launch authorization or competitive claim.

## Increment 14 staged: complete signed setup receipt accounting

Predecessor b42280b passed all seven workflows, exact-head review and five funded paired workloads (46175487623); settlement CU 93,150 / 405,869 / 222,283 / 73,123 / 150,756, still losing to Manifest. Promoted stacked SDK/setup planner c2b45b9 with fresh review and CI. New signed setup auditor rebuilds each complete v0 message from trusted planner inputs and the observed blockhash, requires exact signed wire, correct signer identities, three distinct stage-ordered successful metered receipts and nondecreasing slots. Reuses M84 exact-wire auditor with SPL Token/vault target for each vault and Hybrid/market target for opcode 47. Totals all three transactions' CU, bytes and fees without treating setup as settlement. Synthetic signed-receipt tests cover positive and tampered inputs. Caller must obtain finalized RPC receipts; auditor itself does not establish finality, submit transactions or attest post-state. No test execution or funded signed setup evidence claimed; next integrate finalized submission and state readback into a separate funded diagnostic, then bind signed setup costs to paired end-to-end reporting. Primary seeded comparison unchanged; full distribution not dispatched.

## Increment 15 staged: funded signed setup execution and reconciliation

Opt-in local-only M86_SIGNED_SETUP_DIAGNOSTIC=1 runs after the original workload, using fresh market/vault keys and the already funded fixture payer/mints. Three actual v0 transactions, signature-verified simulation, one-send submission, finalized RPC receipt audit, checkpoint before each attempt. Read back payer plus all eight allocated accounts in one finalized context at or after the last receipt; verify exact header/custody/head/token bytes, program ownership, rent and payer debit = allocated lamports + actual network fees. Retain signed wire and per-attempt status in report; no secret keys persisted. Require unchanged genesis and explicit loopback offline fixture. No primary settlement workload or acceptance gate changes. This is a separate diagnostic, not yet signed equivalent paired setup: mint/wallet seeding and reserve initialization are outside its scope. Workflow opt-in dispatch and actual funded execution remain pending; no local tests run. Active c2b45b9 still has empirical workflow running; stage separately on top of receipt audit 0ef0fe2.

## Increment 16: CI signed setup diagnostic gate

Prior exact head c2b45b9 passed all eight workflows, clean Codex review, zero unresolved threads and [five funded paired workloads 46177188401](https://github.com/en0ma/hybrid/actions/runs/46177188401). Primary settlement CU remained 93,150 / 405,869 / 222,283 / 73,123 / 150,756; no competitive win. Promote receipt audit and funded diagnostic stack with this CI gate. Automatically run the separate diagnostic only on case 1 trial 0 for PRs; manual workflow_dispatch signed_setup_diagnostic input can enable the same single diagnostic, independent of full_distribution. Run setup planner and receipt unit tests in the empirical job. Fail the designated shard on missing/incomplete diagnostic, inconsistent exact head/genesis, wrong receipt roster, totals, footprint or payer accounting; print separate setup metrics and preserve partial failure evidence. Primary workloads, aggregate comparison and acceptance thresholds remain unchanged. The diagnostic still excludes reserve creation and shared fixture mint/wallet funding; no signed-equivalent paired setup or launch claim. Fresh CI/review needed; actual execution not yet observed.

## Increment 17 staged: signed reserve-inclusive setup

First actual signed setup diagnostic passed on exact head 7e5c1af, [case 1 job 141083134600](https://github.com/en0ma/hybrid/actions/runs/46178692813/job/141083134600): three finalized transactions, 61,734 CU, 1,658 packet bytes (max 732), 30,000 fee lamports, eight accounts 5,834 bytes and 34,838,640 allocated lamports. Finalized payer debit 34,868,640 lamports exactly reconciled. Seven of eight workflows green, clean exact-head review, zero threads; eight-maker shard still running when checked.

Next include signed opcode 39 in a fourth transaction with readonly signed market, readonly custody, writable canonical reserve, signed payer and system program. Separate transaction is necessary because opcode 39 rejects writable market/custody and v0 privileges merge within a transaction. Bind to observed nonzero genesis, require all four receipts and nine accounts, check exact initial reserve bytes (144-byte HYBLAZY1, bump, market, genesis and zero epoch/liability/fees), include its rent, fees, CU and packet bytes. Extend unit tests and CI evidence gate; do not change the original primary workload or Manifest comparison. No funded result for this increment yet, no local tests run. Shared fixture mint/wallet funding, signed setup in actual paired market lifecycles and comparative end-to-end accounting remain outstanding. Stage separately until predecessor gates finish.

## Increment 18 staged: signed market full-fill lifecycle pair

Prior 7e5c1af passed all eight workflows, five primary workloads, first funded signed diagnostic and clean exact-head Codex review. Promoted reserve-inclusive 7adf087 for fresh CI. Stage optional M86_SIGNED_LIFECYCLE_DIAGNOSTIC=1 on case 1 trial 0 only: separate paired full-fill with fresh mints, wallet accounts and markets, same actors/quantity/price, both protocol market setups executed signed. Hybrid uses the actual verified four-transaction setup market for deposit/place/execute/external payout; include all four setup receipts exactly once in lifecycle, never settlement. Manifest uses existing signed market creation. Preserve legacy key consumption and seeded primary workloads, eager diagnostic and acceptance criteria. Validator checks economics, traded-market setup identity, exact receipt prefix, no primary receipt or market reuse, and separate setup/lifecycle/settlement CU, packet bytes, fees and final state. Synthetic cost/rejection tests added. No local execution; separate branch pending prior reserve-inclusive verification. Shared mint and wallet fixture funding is still seeded equally; signed primary five-workload integration, full distribution and architecture/rent optimization remain pending. No competitive or launch claim.

## Increment 19 staged: signed lifecycle CI evidence gate

Enable the independent signed one-maker lifecycle diagnostic only on case 1 trial 0 for PR runs, with a separate manual signed_lifecycle_diagnostic switch. Require its exact-head report and program IDs/genesis, recompute the signed pair comparison after reading the artifact, require complete ordered finalized receipt stages (including deposit/place), reject pending attempts, and reject market/receipt reuse across the primary, eager and standalone setup diagnostics. Extend synthetic tests and empirical unit-test invocation; preserve diagnostic partial evidence in failure logs. No change to primary benchmark economics, 100-trial distribution gate or production policy. At staging time predecessor 7adf087 had five workflows green and clean exact-head Codex review, with funded lifecycle, PR Gate and empirical still running. Stage separately on top of 97fafcd pending all predecessor checks. No local test execution or funded signed pair result yet.

## Increment 20 staged: versioned roster-sized frozen epoch codec

Active 7adf087 exact head still verifying; no gate bypass. The current 912-byte epoch reserves 512 bytes for 4096 replay seats even when only one or eight makers participate. Candidate V2 retains every immutable header field, remaining liability and per-maker bit, uses the same offsets through byte 399, then exactly 8 * ceil(maker_count / 64) bitmap bytes. Canonical V2 size 408 bytes for 1–64 makers, 912 bytes at 4096. V1 remains exactly 912 and version 1; new initializer is separate, existing sealers unchanged. Decode rejects unknown versions, wrong lengths, all out-of-roster bits and bitmap/count mismatches; record_claim still performs full stale-view revalidation and checked subtraction before writes. Differential tests across all 4096 roster sizes compare V1/V2 state and claim replay behavior; explicit malformed-size/version/tail tests. No local Rust build or test claim. Before activation audit all program/RPC/SDK/client length/version consumers, implement dual-format SDK parity and actual compact allocation SBF tests, then benchmark separately; no automatic migration or truncation of existing accounts. At observed local rent schedule 504 fewer bytes would save 2,560,320 lamports per small epoch (estimate, not a funded result). This alone cannot bridge the full footprint or CU gap; further compact book/owner/custody and settlement architecture work required.

## Increment 21 staged: dual-format SDK/RPC epoch decoding

Prior 7adf087 passed all eight workflows, all five primary workloads, clean review and reserve-inclusive signed setup diagnostic ([job 141091108988](https://github.com/en0ma/hybrid/actions/runs/46181261855/job/141091108988)): 71,481 CU, four finalized transactions, 2,099 packet bytes, 40,000 fee lamports, nine accounts 5,978 bytes, 36,220,400 allocated lamports, exact payer reconciliation. Promoted signed lifecycle 21ef072 for fresh CI.

SDK settlement decoder accepts exact legacy V1 912-byte storage or compact V2 400+8*ceil(roster/64) bytes; strict magic/version/length, count, liabilities and all out-of-roster bits. Return shape and commitment/claim proof domain unchanged. Existing loadSettlementEpochs uses the decoder after ownership and PDA/domain checks; no bypass of authentication. Tests cover all 4096 roster sizes, malformed length/version/tail/magic, byte-identical claim descriptor and proof recovery, and durable journal recovery with both formats. No local tests executed. Compact codec remains staged on separate branch; audit remaining program consumers and activate compact allocation only after SDK/state verification. No measured compact CU or rent savings, primary comparison changes, full distribution or launch authorization.

## Increment 22 staged: compact authenticated epoch allocation

Switch all three actual authenticated seal paths (opcode 41 ASK, 42 BID, shared 44/45 multipage) to canonical compact_epoch_bytes(header.maker_count) and initialize_compact. Roster comes exclusively from the existing authenticated on-chain execution plan; no caller-supplied allocation size or commitment/root. Keep canonical PDA, reserve accounting, checked transfers, atomic rollback and all claim validation unchanged. Existing V1 accounts remain decodable/claimable, no realloc/migration. Existing funded SBF lifecycle test asserts 408-byte V2 ASK allocation and exact roster-derived length/version for BID and multiple multipage cases; existing CPI rollback and claim/replay tests exercise the new allocation automatically. SDK dual format staged in parent. No local Rust build or verification; review all other consumers and check exact-head CI, funded evidence, bytecode/CU budgets before acceptance. Active 21ef072 still has empirical and PR Gate pending at staging. Candidate stacked separately, no deployment or claim of measured rent/compute improvement.

## Compact epoch exact-head bytecode gate correction

On a54283c, PR Gate core CI native tests/state budgets and SBF compilation passed, but the existing ELF gate rejected 426,648 bytes vs 425,984-byte cap (664 over; [job 141105207997](https://github.com/en0ma/hybrid/actions/runs/46185768031/job/141105207997)). Do not raise the cap. Candidate correction shares non-inlined header validation/initialization/decode, uses references for nonzero 32-byte header checks, uses fixed-size 400-byte prefix for shared V1/V2 field stores/loads, and removes redundant zero fill only after verifying every byte is zero. Bitmap length/tail/count, stale-view validation, liability subtraction, version/size, PDA, CPI and rollback checks retained. All existing differential and SBF tests retained. Fresh exact-head build/CU/ELF and empirical results required; no local Rust execution and no claim that the cap is already met. Prior in-progress benchmark evidence must not be substituted for corrected-head evidence. Book codec/resizing/SDK stack remains separate and will need the correction integrated before promotion.

## Operator-authorized bytecode budget revision

On November 28, 2026, the operator explicitly requested an increased
bytecode budget. Set the mandatory ELF cap to 458,752 bytes (448 KiB),
up 32 KiB from 425,984 bytes (416 KiB); the prior measured compact build
was 426,648 bytes, leaving 32,104 bytes of headroom under the revised cap.
See [policy](57-bytecode-budget-policy.md) and [prior exact-head build](https://github.com/en0ma/hybrid/actions/runs/46185768031/job/141105207997).
The intervening a45cdc6 optimization failed Rust compilation (E0277);
restore the compact codec exactly from a54283c, retaining all V1/V2
validation and new compact allocation. Fresh CI required; the budget
increase does not certify a build or waive any other gate, including
competitive benchmarks and M85 production security. Staged book changes
must be integrated atop the new active head before promotion.

## Increment 23 staged: capacity-bucket compact order/owner page codec

The first signed one-maker lifecycle comparison on 21ef072 passed ([job 141098505478](https://github.com/en0ma/hybrid/actions/runs/46183618471/job/141098505478)). Hybrid/Manifest setup CU 74,481/25,378; lifecycle 194,108/46,118; settlement 87,150/11,852; lifecycle packets 4,644/2,420 bytes, fees 65,000/35,000 lamports, final footprint 7,002/906 bytes and 42,722,800/6,553,200 allocated lamports. Both lose/win comparison is explicit: Hybrid loses every listed metric. Shared mint/wallet fixture funding seeded on both sides. Seven workflows green, eight-maker shard still running.

Candidate opt-in compact page codecs keep the existing logical 32-order limit, 16-byte links/header and exact live entry formats. Physical capacity buckets 0/1/2/4/8/16/32, paired order/owner capacity validation, zero-tail and exact-size checks; reject truncating live entries and clear reused scratch. Existing legacy codecs and all on-chain call sites unchanged. Differential tests exercise every live count and malformed lengths/capacity/tail. Empty order+owner pair could occupy 32 bytes rather than 2,592 (storage estimate only); a one-live-entry pair 112 bytes. Before activation require authenticated grow/shrink policy, payer/rent/closure rules, all mutation paths and SDK compatibility, SBF adversarial rollback and funded lifecycle tests. Do not impose a smaller logical order limit to win a benchmark. No local Rust test execution; no actual savings claim. Stacked separately on compact epoch allocation candidate pending prior verification.

## Increment 24 staged: paired book resize and rent planning

Add a pure state planner for canonical order/owner capacity transitions (grow-only default or explicit shrink policy), preserving full 32-order logical capacity. Reject malformed/mismatched physical capacities, corrupt current counts and next counts beyond the logical limit. Compute both target sizes from authenticated post-mutation live count supplied by future processor; caller must authenticate market/page/sidecar PDAs, links, ownership, signer and mutation first. Separate rent planner requires trusted current Rent minima and source rent exemption, uses prefunding for growth, preserves incidental excess on shrink, credits only the rent delta to the authenticated market (consistent with existing detached-page closure, never arbitrary keeper). Market credit is not an external refund or a measured reduction of total allocated lamports: a separate authorized recovery policy is needed for real capital recovery. Exhaustive transition tests across all canonical capacities/current/next counts plus rent boundary and malformed inputs. No active resize instruction, account mutation, SDK ABI change, reduced capacity, local test execution or measured savings. Stack remains separate pending current 21ef072 eight-maker/aggregate evidence. 

## Increment 25 staged: authenticated standalone head resize primitive

Previous 21ef072 passed all eight workflows, five primary paired cases and signed lifecycle diagnostic, clean exact-head review, no unresolved threads. Primary settlement CU unchanged (93,150 / 405,869 / 222,283 / 73,123 / 150,756). Promoted compact epoch stack a54283c for fresh CI. New internal, undispatched candidate helper authenticates signed market authority and consenting system-owned payer, program ownership, distinct accounts, canonical index-zero page/sidecar PDAs and market owner bindings, standalone links, decoded parallel lengths and actual market count. Capacity reservation cannot be below live count. Both rent changes and checked totals computed before CPI, growth top-ups via system transfer, exact size changes/zero-filled growth tail, shrink credits only market, validates final rent exemption and logical head data. Existing on-chain dispatch remains unchanged; do not enable until all readers/mutators support compact pages, ordinary placement can grow without market-authority participation, SBF adversarial and rollback tests, recovery policy and funded measurements. Native validation tests only staged; not executed locally. Explicit signed maintenance is a design choice, not an ordinary trading constraint. Released rent held by market does not count as external capital recovery. No deployment or competitive acceptance.

## Increment 26 staged: explicit compact SDK book readers

Add opt-in decodeCompactOrderPage/decodeCompactOwnerPage/decodeCompactBook for canonical 0/1/2/4/8/16/32 capacity buckets. Share existing order and owner validation, including canonical sqrt price, price-time sorting, duplicate IDs, links, nonzero owners and zero tails; enforce physical capacity equality and count bounds. Legacy exact 1552/1040-byte public readers and all live RPC call sites retain their existing contract. Compact return includes physical capacity; caller must authenticate market policy, account ownership, address and page identity before decoding. Differential tests cover ASK/BID all capacities and all valid counts, malformed lengths, overfull state, mismatched capacities, tails, zero owners and link mismatch. No activation or live RPC migration until authenticated market opt-in and every on-chain reader/mutator support compact state. At staging time active a54283c five of eight workflows green, clean exact-head review, funded/PR gate/empirical running. No local test execution or measured storage/compute improvement.

## Increment 27 staged: integrate compact book work atop revised budget

Active c88e4c1 passed exact-head PR Gate, native tests, state/SBF/CU gates, funded lifecycle, SDK, documentation, frontend and provenance; measured ELF 426,648 / 458,752 bytes ([core CI](https://github.com/en0ma/hybrid/actions/runs/46186802731/job/141108419718)), clean exact-head review. Empirical paired run 46186802676 still pending. Replay the six changed source/test files from staged increments 23–26 atop c88e4c1, preserve restored compact epoch codec and 448 KiB policy, and retain all history. This is not an activation: compact book codecs, resize primitive and SDK readers remain opt-in/undispatched, legacy live call sites unchanged. Fresh exact-head compilation/tests and review required after promotion; no local test claim, no measured book savings, no deployment.

## Increment 28 staged: maker-authorized compact standalone placement growth

Prior c88e4c1 all eight workflows and five paired cases passed; primary settlement CU 89,885 / 399,426 / 215,753 / 73,123 / 150,756 vs Manifest 11,852 / 41,358 / 23,704 / 11,898 / 23,732. Signed lifecycle one-maker CU 190,843 vs 46,118, settlement 83,885 vs 11,852, final footprint 6,498 vs 906 bytes, rent 40,162,480 vs 6,553,200 lamports. Compact epoch saves 504 bytes and 2,560,320 lamports per small epoch, verified ([empirical run](https://github.com/en0ma/hybrid/actions/runs/46186802676)). Promoted d1a5ab3 for fresh CI.

Stage internal ASK/BID placement variants with existing five accounts plus consenting payer/system (maker may also pay). Reuse the authenticated head resize primitive with an internal placement-only authorization mode: verify maker balance, distinct program accounts and payer signature, derive live+1 from decoded market/head, grow-only with checked rent top-up and zeroed growth tail; no market signature required. Invoke after existing order/price/collateral-lock validation, before raw slot writes. Legacy dispatch and account requirements unchanged. Compact variants restricted to placement; no public dispatch or market opt-in, no activation until cancellation, replacement, settlement, multipage, lifecycle and RPC consumers are compatible and funded rollback tests pass. Staged ABI choice, not yet exposed. No local compilation or measured compact-book savings.

## Increment 29 staged: compact standalone cancellation and replacement semantics

Extend internal compact ASK/BID variants to accept cancellation on exactly the five ordinary maker accounts, without a payer or market signature. Placement remains seven accounts with consenting rent payer/system. Extract reusable canonical standalone head authentication from resize helper; compact placement/cancellation require program ownership, writable distinct accounts, exact head PDA and canonical owner PDA, market sidecar binding, authenticated count, links, nonzero owners, paired capacity and strict decodes. Existing maker signer, balance ownership, order owner, checked collateral unlock and slot removal reused. Cancellation preserves physical capacity (zeroes removed tail), no rent transfer or shrinking. Replacement remains cancel then place in one atomic transaction, using existing opcodes internally once activated; no separate replace instruction or claim of public compatibility. This candidate remains undispatched; compact execution, linked pages, initializer, client/RPC integration and funded negative/rollback tests still required. Stacked on e947bb2; active formatting-only e39973c must be incorporated before promotion. No local compile or test claim.

## Increment 30 staged: compact standalone lazy settlement

Add internal, undispatched compact variants of opcode 41 ASK and 42 BID
that share all existing execution planning, authenticated maker roster,
liability accounting, epoch sealing, SPL CPI, reserve and rollback paths.
Compact mode requires authenticated canonical standalone head/owner binding,
full strict compact decodes and matched physical capacity. Existing execution
compaction only removes/reduces orders in the standalone page, so encode
both resulting pages within their original capacity without realloc, rent
transfer or a smaller logical order limit. Legacy opcode dispatch still
uses strict fixed-size readers/writers. Compact placement/cancel variants
from increments 28–29 remain undispatched. Multipage compaction can move
surviving orders between differently sized accounts and needs explicit
destination capacity planning and funded growth before writes; do not
blindly substitute compact encoding or silently reject otherwise valid
trades. Compact eager, passive, linked lifecycle, SDK/RPC, initialization,
activation and funded negative/rollback tests remain outstanding. Active
e39973c Main Verification formatting gate passed, clean review, five of
eight workflows green at staging. No local build/tests or measured
compact-book improvements; integrate formatting correction before promotion.

## Increment 31: integrate compact maker and standalone settlement candidates

e39973c passed all eight exact-head workflows, five paired workloads and
clean Codex review, zero unresolved threads. Integrate 28–30 atop this
verified head, preserve state rustfmt changes, reapply resize formatting
and fix stale post-resize count reference to authenticated pre-resize live
count. Candidate paths remain undispatched. Fresh exact-head CI required;
no local compile/test claim, no compact book activation or savings claim.

## Integrated compact candidate CI correction

4d81a91 failed Main Verification/PR Gate formatting and program compilation
due to invariant AccountInfo lifetimes in authenticate_head (empirical
[job 141123516365](https://github.com/en0ma/hybrid/actions/runs/46191636127/job/141123516365)).
Use a common named inner account lifetime and apply the three exact
rustfmt diffs. No change to authentication, trading, dispatch or budgets.
Fresh exact-head checks required. Increment 32 remains staged separately;
carry this correction into the next integrated candidate.

## M86 settlement-first reset and increment 35

Verified 48fe2c9 all eight workflows, paired smoke and clean exact-head review.
[Aggregate receipt evidence](https://github.com/en0ma/hybrid/actions/runs/46191925334/job/141128884679):
one maker 64,030 execute + 25,895 payout vs Manifest 8,599 + 3,253;
eight makers 96,594 + 302,844 vs 15,136 + 26,222; two markets 143,043 +
72,790 vs 17,198 + 6,506. Partial 57,076 + 16,081, stress 117,162 +
33,662. Zero wins across five workloads. Preserve staged compact book
work on separate branches; no further compatibility expansion until
settlement cost is addressed.

Candidate opcode 48 directly credits authenticated same-tick ASK maker
balances using exactly existing lazy pro-rata allocations and 100 bps
fee. No frozen epoch account, payer/system CPI, Merkle generation or
claim proof. Maker external wallet withdrawal remains necessary and must
be counted. Preserve historical pending liabilities, epoch ID and
reserve fees; verify both vault floors before/after, exact canonical
maker balances, distinct accounts, checked custody and collateral,
same price/quantity limits and atomic token CPI. Existing entrypoint
aggregate guard includes 48. Native accounting test staged; actual
funded direct comparison and hostile-account/SBF rollback tests still
required. This is a candidate instruction on PR, not a production
deployment or competitive acceptance. Primary benchmark unchanged until
fee-equivalent direct diagnostic is independently reconciled. Next:
SDK/runner direct mode, exact signed funded receipt evidence for one and
eight makers, then batch payouts and targeted profile of remaining
PDA/SPL overhead. No local compile or test result.

## Increment 36: feature preservation and direct credit CI formatting

Operator clarified that optimization must not remove differentiating
features. Added mandatory feature-preservation acceptance above;
direct credit remains additive and its own diagnostic. 0533396 passed
funded existing lifecycle, empirical smoke, SDK, provenance, frontend
and documentation; Codex exact-head clean, zero unresolved threads.
Main Verification and PR Gate rejected formatting; apply exact rustfmt
diffs from job 141133837886, with no logic change. Existing empirical
smoke does not exercise opcode 48. Direct funded evidence and feature
benchmark contracts/tests remain outstanding.

## Increment 37: funded direct credit diagnostic and Clippy correction

49303bd passed seven workflows, clean exact-head review; PR Gate
core Clippy rejected unused test import (job 141140845384).
Remove import, no warning suppression. Add separate funded direct
same-price full-fill diagnostic for cases 1 and 8 trial 0 in PR
CI and manual opt-in; preserve original primary lazy/Manifest and
eager diagnostic fixtures. Same maker/taker keys, fresh mints and
wallets, same 100 bps fee as primary lazy, actual opcode 48 and
all opcode 14 signed wallet withdrawals; reconcile credited/final
maker states, vault balances, absence of new epochs, rent footprint,
unique receipt roster, stage/opcode and complete economic conservation.
Separate CI evidence gate publishes lazy/direct/Manifest costs;
no replacement of original benchmarks or competitive acceptance.
No local dependency/toolchain execution; fresh CI required.
Dedicated hostile rollback tests, direct SDK ABI, differentiated
feature benchmark contracts and full distributions remain outstanding.

## Increment 38: hostile direct credit SBF coverage

df27b45 core, SBF, CU and ELF lane passed; merge gate correctly refused
because of the unresolved P1 review finding requiring hostile opcode 48
coverage. Case 1 funded direct diagnostic succeeded:
[receipt evidence](https://github.com/en0ma/hybrid/actions/runs/46199301912/job/141147674163).
Lazy/direct/Manifest settlement CU 89,923 / 79,359 / 11,852;
execution 64,029 / 60,279 / 8,599; payout 25,894 / 19,080 / 3,253;
final allocated lamports 40,162,480 / 37,439,600 / 6,553,200.
Direct is 11.7% cheaper in settlement CU but still 6.7x Manifest;
full successful lifecycle CU is worse than lazy (141,088 vs 135,152).
Eight-maker evidence pending. No competitive win.

Add actual SBF fixture with real SPL processor: seal a genuine lazy epoch,
reject swapped, duplicated and substituted maker accounts; freeze outgoing
taker base destination after sealing, assert exact SPL frozen error and
logs proving incoming quote CPI succeeded first, compare full accounts
(including old epoch and absence of new epoch) after every rejection.
Restore fixture destination, execute direct credit, prove old reserve
liabilities/epoch bytes intact, then claim old epoch in reverse order
and reconcile maker balances, fees and vaults. No new production opcode
or feature change. Fresh exact-head SBF and independent review required;
do not resolve review thread until test passes and reviewer finding is
addressed. No local Rust execution.
