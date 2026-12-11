# PR 92 incremental landing audit

Audited 2026-12-11 at source head 425e83b0eabbb911e23bae6fdd505a7103e73ed0 (64 commits / 19 files ahead of main 3f333aa5f5d44fa2a644f099a685998364d33e70).

## Evidence and scope

M86 benchmark commits 09cae2a571c2d1d5c15e6f51f7e45ba7d3b3e995 and e45302e207964dd9efadb260977921c3ee41112c are ancestors of main. Keep layout 6 available and default. Historical combined opt-in batch evidence: 36,939 vs 41,264.5 settlement CU, 111,009 vs 141,097 lifecycle CU (two-trial medians); single-maker 11,170 vs 11,850 settlement CU. Five lazy workloads had lower lifecycle CU in trial zero. These are not a fresh certification of main.
- https://github.com/en0ma/hybrid/actions/runs/46761741746/job/143076830748
- https://github.com/en0ma/hybrid/actions/runs/46758577837/job/143049435748

### Indexed eight-maker funded diagnostic

| Metric | Main indexed baseline | Landing checkpoint 91577a7 | Later verified 8300ab8 |
|---|---:|---:|---:|
| Settlement CU | 151413 | 72038 | 70285 |
| Lifecycle CU including ALT | 564883 | 345897 | 344027 |
| Settlement fee lamports | 65000 | 50000 | 50000 |
| Lifecycle fee lamports | 230000 | 120000 | 120000 |
| Resting footprint bytes | 1694 | 1694 | 1694 |
| Pending footprint bytes | 2142 | 2014 | 2014 |
| Paid footprint bytes | 2014 | 2014 | 2014 |
| Resting market+vault rent | 10556240 | 10556240 | 10556240 |
| Paid market+vault rent | 12181840 | 12181840 | 12181840 |

Landing checkpoint: 3 settlement / 8 lifecycle transactions, 1946 / 6574 wire bytes, 877 / 1112 max packet bytes. ALT creation+extension included in successful lifecycle fees and CU; ALT rent separate. Failed batch fees/CU separate, not silently dropped. Scope is isolated native indexed evidence, not equivalent to Manifest paired receipts or integrated default.

- Main baseline: existing milestone document, merged PR 91.
- Landing checkpoint all eight indexed lanes: https://github.com/en0ma/hybrid/actions/runs/48670792542/job/149595968481
- Later batch: https://github.com/en0ma/hybrid/actions/runs/48771335587/job/149935946234
- Later serial: https://github.com/en0ma/hybrid/actions/runs/48771335587/job/149935946276 (119289 settlement CU, 394531 lifecycle CU; down from 128916/402775).

Directional historical M86 Manifest comparison: paid bytes 2014 vs 2026; market/vault rent 12181840 vs 12242800; lifecycle fees 120000 vs 175000; wire bytes 6574 vs 11940; max packet 1112 vs 462 (worse). Different setup paths and account/ALT scope; do not certify these as matched competitive wins.

### Functional paired evidence and remaining compute losses

All five paired cases passed at 90f5d3f, trial zero: https://github.com/en0ma/hybrid/actions/runs/48761505486.
Indexed/Manifest settlement CU: single 24043/11852; eight serial 128916/41358; two-market 49326/23704; partial 27973/11898; stress 55158/23732. Indexed compute loses all five. The indexed paired runner seeds empty vaults, so signed setup comparison is incomplete. No 20-trial median/p95 acceptance. Do not replace M86 paths.

## Integration inventory and landing order

1. **Land tested opt-in runtime and resource improvements first.** Branch from 91577a7918b663eb2d39b112a8712a677f9dfbe0 (28 source commits, 9 files relative to main), where all seven PR workflows and all eight funded lanes passed. Includes:
   - Combined batch/rent transition, checked rent-plan reuse for active execution, error atomicity and exact byte parity.
   - Isolated native Pinocchio backend, canonical stored bump rederivation, immutable-source active staging, checked token CPIs, preserved layout-7 control.
   - Explicit layout 8 derived pending representation (128 bytes less at eight makers), mixed asset/epoch, live range and four-leg signed lifecycle, fixed-length in-place batch settlement and rollback checks.
   - Sponsor fee payer, seeded signed vault initialization, claimant fee payer, bundled signed vault setup, atomic lookup create+extend, grouped four-maker setup via finalized ALT, all owner/sponsor signatures retained and separate actual fee/rent ledger.
   - Bulk epoch roster insertion, sparse scans, cached geometry/epoch side, changed-only claim bit writes and capacity atomicity.
   - No default feature or dispatch switch. Re-run checks and independent review on exact proposed landing head. This is a safe opt-in improvement to existing main indexed functionality, not a claim of overall Manifest superiority.
2. **SDK + signed transaction planner integration:** isolate instruction builders, structural decoder, liability decoder and read-only finalized RPC claim preflight from PR 92, review and test separately. Promote fee payer / signed setup bundling / finalized lookup planning from fixture to reusable SDK only with packet, signer, custody and rent tests. SDK currently does not expose the entire optimized lifecycle planner.
3. **Measure actual paired resource wins:** publish matched pre/post market+vault bytes/rent, ALT allocation and rent separately and included, lifecycle and settlement fees/wire/max packets, failed fees/CU, actual signed setup. Separate storage/fee results from compute gate. Verify all historical M86 wins on current default, with per-workload non-regression. Only certify a metric as a Manifest win when scope matches.
4. **Serial/active compute follow-up:** retain later verified 8300ab8 changes (contiguous journal scan, side-specialized claim, in-place serial native path, parity and replay tests) for a separate PR. Later contiguous order scan at 9a21934 failed all five paired lanes with ProgramFailedToComplete; cdb8402 fixes zero-width mask and tests all widths. Bulk compaction and latest correction require exact-head funded confirmation. Preserve research branch, no unverified changes in first landing.
5. **One remaining benchmark per PR**: serial eight, partial, stress, two-market/single target as appropriate; keep main M86 wins, measure incremental change and do not block isolated improvements on unrelated losses. Default activation/migration/deployment remains separate; issue 87 full acceptance requires 20 randomized paired trials for all five workloads, median/p95, resource and security non-regression.

## Landing criteria

- Preserve default Cargo features and dispatch; opt-in only.
- Exact candidate CI and funded indexed controls green, fresh review, no unresolved security issues. Prior checkpoint review is not a review of new head.
- No claim of fresh matched Manifest win for isolated resource diagnostic. Merge independently safe, measured improvements to the existing indexed code; future benchmark-targeted PRs certify matched wins.
- No activation, migration, or deployment.

Source PR 92 remains intact for comparison and extraction. Do not squash-merge the whole research branch or discard its evidence.
