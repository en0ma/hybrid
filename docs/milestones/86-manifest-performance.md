# Milestone 86: Beat pinned Manifest benchmarks

Status: implementation started; based on merged M84 `1f42870d40cac197052ff5b5b890584f7f6d7fef`. M85 (production security, PR #84) remains a separate milestone. M86 may be developed alongside audit preparation, but **both M85 and M86 must be accepted before launch approval**. No public deployment, mainnet activation, or relaxation of security invariants is authorized.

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

The release distribution diagnostic aggregates exactly 100 raw reports (five scenarios × trials 0–19), invokes the existing exact-head paired receipt/state validator and requires a consistent build/runtime identity. Reject duplicate trials, reused primary fixture identities, market addresses and receipt signatures. Report min/median/nearest-rank p95/max and paired settlement ratios, with a descriptive 6th–15th order-statistic median interval. Strict median win and p95 parity are mandatory, 10% target reported separately; conservatively require lifecycle, incurred packet/fee, final rent and failed CU parity in every trial. Include failed transaction cost. Raw eager diagnostic remains separate. Missing or malformed inputs fail closed; valid but losing measured gates produce exit 2 and preserve the summary. The verifier **cannot approve a release**: equivalent signed setup is still absent, and independent security review and approval remain outstanding. No 100-shard campaign dispatched. Run unit tests with `node --test src/m86-distribution.test.mjs` from devnet-demo; aggregate with `node src/m86-distribution-cli.mjs EXPECTED_HEAD RAW_REPORT_DIR`.
