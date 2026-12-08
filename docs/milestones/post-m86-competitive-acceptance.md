# Post-M86 competitive acceptance (#87)

Based on PR #88 exact head `2774517b48e555e46bb0c4465fa856749f642b22`. This stacked evidence-only increment does not alter on-chain code, the custody/ABI contract, or any competitive thresholds. Do not merge before #88 is independently reviewed and merged; rebase and rerun exact-head evidence thereafter.

## Verified predecessor evidence

[Full default-native distribution run 47601468087](https://github.com/en0ma/hybrid/actions/runs/47601468087) completed 120 funded probe jobs and one comparison audit, 20 trials per full-fill variant. Eight-maker batch6 median 36,905 vs 41,223 CU (10.47% lower); lifecycle 112,714 vs 138,819.5 CU. Eight-maker serial 46,716 vs 41,223; one-maker serial 11,246 vs 11,852. Rent, footprint, lifecycle fees and multiple packet metrics still fail. The historical audit's withinElfBudget field uses the obsolete 458,752-byte research budget; the actual default build separately checks the operator-approved budget. Do not treat audit success as competitive acceptance.

## New workflow

Post-M86 default five-workload distribution builds the unmodified default ELF and pinned Manifest, with the existing offline signed layout-6 runners, exact-head artifacts, deterministic fixture trials, and independent raw-report audit. Push runs a two-trial smoke (10 jobs); workflow dispatch sample=full requests 20 trials for each original workload (100 jobs). Individual payouts only, so batch variants remain separately measured. No mixing predecessor results with this new head. The audit reports all five scenarios including failure/resource metrics even when performance loses. Smoke is not acceptance. CI must verify these newly combined runners; no results claimed yet.

Remaining: competitive footprint/rent, max packet and fee optimization; serial, partial and stress CU; separate differentiated feature contracts and signed mixed-asset/epoch/live-LP batches; independent security review, migration/recovery and M85 production authorization. Keep issue #87 open.

## Footprint experiment 1: epoch owner dictionary (test only)

Layout 6 stores four epoch slots, each with 80 bytes per seat. The first 32 bytes duplicate the permanently registered seat owner. The remaining 48 bytes contain generation, sequence, weight, spent, payout and fee; all are preserved. A test-only codec removes the duplicate owner and reconstructs it from the fixed non-recyclable seat, then runs the existing full layout-6 journal/pool validator. It retains the complete epoch headers, claimed masks, pending balances, passive positions, and history. The research marker is not accepted by the live loader. Native tests include empty and active epochs, malformed source owner and compact generation, and byte-for-byte round trips in the existing mixed-asset, multi-epoch, live-LP and reused-slot test.

At eight seats the arithmetic reduction is 4 × 8 × 32 = 1,024 bytes: 6,032 → 5,008 market bytes, or 6,362 → 5,338 including the two SPL vaults. This is a projected 16.1% footprint saving, not measured rent or a win against Manifest's 2,026 bytes. The codec is not an on-chain migration or a production layout. Omitting the redundant owner weakens detection of arbitrary owner corruption in the compact bytes; a future design must independently justify immutable seat identity or bind the owner with a commitment. No seat recycling, ABI change, or rent reclamation is authorized. Native/SBF verification and a reviewed layout/migration strategy remain required.

The default batch audit now reads the existing committed ELF budget via the default workflow; historical research retains its original 458,752-byte audit budget. This corrects reporting, not the actual gate. Prior artifacts remain unchanged.

## Verified five-workload smoke (2026-12-06)

Exact head `0e4d31c4c1837de0dedce474c30c944a394e6a5d`: [run 47653511992](https://github.com/en0ma/hybrid/actions/runs/47653511992), all ten funded probes and comparison job 146102387202 passed; 33 filtered native state tests passed, including the owner-dictionary codec. Default ELF 776,424 bytes within 786,432-byte budget (10,008 bytes headroom). Actual layout-6 footprint unchanged. Two paired trials per workload:

| Case | Hybrid settlement CU median | Manifest | Hybrid lifecycle CU median | Manifest |
| --- | ---: | ---: | ---: | ---: |
| Single maker | 11,246 | 11,850 | 24,695 | 43,866 |
| Eight maker serial | 46,716 | 41,264.5 | 121,775 | 138,097 |
| Two market | 23,315 | 23,700 | 53,961 | 90,732 |
| Partial/cancel/replace | 12,369 | 11,817 | 38,610 | 60,400 |
| Stress | 24,740 | 23,764 | 76,804 | 123,140 |

Stress matched failed CU 4,584 vs 7,145. All five lifecycle CU medians lower; three settlement medians worse, all five miss ten-percent target. Rent, footprint, max lifecycle packet and fees fail every workload. No acceptance or deployment. The full 100-observation serial study is requested on the next commit via an explicit [m87-full] push marker; normal pushes retain smoke. Full results remain pending until the exact-head audit succeeds.

## Footprint experiment 2: sparse epoch slots and rows (test only)

An alternative to dropping owner identities: omit only completely zero epoch slots and completely zero roster rows. Encode a four-slot occupancy bitmap and one seat bitmap per occupied epoch, preserving every byte of populated headers and rows, including the original owner, generation, weight, payout, fee and historical claimed bits. Reconstruct the exact layout-6 bytes and run the full existing validator; require canonical re-encoding. Active prefix, pending balances and passive suffix are untouched. Fully paid history is intentionally retained and four fully populated epochs remain representable. Includes malformed bitmap, forged owner, truncation, trailing bytes, byte-for-byte mixed epoch/live-LP/reused-slot tests and full-capacity replay rejection.

Eight-seat projections (including two classic SPL vaults): zero epochs 3,547 bytes; one eight-maker epoch 4,252 bytes (33.16% less than 6,362); four full epochs 6,367 bytes (five-byte overhead). These are serialized size calculations, not measured allocated account rent; native verification pending. This independent experiment retains duplicated owner authentication, unlike experiment 1. For a future live design, use a versioned format, bounded growth with payer consent and rent top-up, validated atomic conversion, no loss of liabilities/history, account shrink/refund policy, rollback/recovery, and exact-head SBF heap/CU profiling. A full-capacity fixed representation fallback may be preferable; no automatic eviction, state migration, refund, or live decoder is included.

## Fee experiment 1: paired maker transaction coalescing

The full 100-pair serial run [48008825883](https://github.com/en0ma/hybrid/actions/runs/48008825883) is retained at its original head; 20 successful jobs, four running and 76 queued when inspected. Do not mix it with this increment. New separate workflow tests both serial and bundled registration/deposit/place for both protocols (two trials each, one and eight makers), using the existing signed instructions and unchanged layout-6 ELF. Each bundle has exactly one maker signer, three ordered market-bound program instructions, one finalized receipt, one fee and actual packet/CU totals. Exact signed-wire validation remains mandatory; normal paths still reject multiple target instructions. Hybrid also deliberately fails the third instruction (wrong generation) after registration and deposit, audits exact finalized failure and verifies full market/SPL rollback. Unmatched security rejection costs are reported separately, not hidden as a successful lifecycle cost. The experiment compares both protocols under equivalent bundling, not bundled Hybrid against deliberately unbundled Manifest. The prior benchmark's separate setup costs remain included. No claim of fee parity: two eliminated maker signatures per maker per side may reduce absolute fees but the 20,000-lamport market initialization gap remains. New runtime evidence pending. No on-chain change.

## Fee experiment 2: seeded SPL vault initialization

Predecessor [run 48013926619](https://github.com/en0ma/hybrid/actions/runs/48013926619) passed all eight funded jobs, including deliberate late setup rollback; unit receipt test passed, but comparison job 147307665559 rejected reused signatures. The eight-maker trial-zero serial and bundled logs contain the same three signed initialization wires on separate disposable runtimes (jobs 147298264022 and 147298264029). Fix the auditor to allow an identical receipt shape/signature across variants only within the same case/trial/protocol domain, never within a variant or across independent trials. This is not a waiver of exact-wire finality checks. Prior failed audit retained. [Five-workload regression run 48013926487](https://github.com/en0ma/hybrid/actions/runs/48013926487) passed all eleven jobs. The full 100-pair run had 28 successes, four running, 68 queued and no failures at inspection.

Add a third isolated variant: keep maker bundling on both protocols, use SystemProgram.createAccountWithSeed for Hybrid's two SPL vault accounts with the funding payer as base signer, then initialize each token account under the unchanged program-derived vault authority. The market remains a separate required signer. Domain-separated seeds include the market key hash, and the existing runner checks exact mint, owner, amount, market bytes, and finalized balances. Audit derived addresses, footprint binding and actual signer counts (one instead of two per vault). No new instruction or on-chain program change, no authority transfer to the payer. The candidate should save two signature fees (10,000 lamports) relative to bundled setup, leaving 10,000 lamports of initialization disadvantage at current fee schedule; all figures projected until audited. Predictable vault addresses introduce a possible pre-funding/initialization denial-of-service concern; no live adoption until reviewed, with recovery and address collision handling. The existing market initialization signer is not removed. Runtime and independent review pending.

## Verified full distribution and fee diagnostic (2026-12-08)

[Full 100-pair run 48008825883](https://github.com/en0ma/hybrid/actions/runs/48008825883), exact head 5690d8834f5ca587e7c581a358096cd3669f428b, all 100 funded probes and comparison job 147404359163 passed. Twenty trials per workload; same pinned default binary size 776,424 bytes; no competitive acceptance. Median/p95 settlement and median successful lifecycle:

| Case | Hybrid / Manifest settlement median | Hybrid / Manifest settlement p95 | Hybrid / Manifest lifecycle median |
| --- | --- | --- | --- |
| Single | 11,246 / 11,852 | 11,246 / 11,852 | 25,445 / 44,614 |
| Eight serial | 46,716 / 41,223 | 46,716 / 41,358 | 122,525 / 138,687 |
| Two market | 23,315 / 23,696 | 23,315 / 23,704 | 50,961 / 92,986 |
| Partial | 12,369 / 11,799 | 12,369 / 11,910 | 40,110 / 54,481 |
| Stress | 24,740 / 23,728 | 24,740 / 23,820 | 77,554 / 114,148 |

Stress incurred median 82,138 / 121,308, matched failure CU 4,584 / 7,158. All five successful lifecycle medians lower, two settlement medians lower, none meets ten-percent settlement target; resource parity fails. Do not substitute smoke results or batch6 results for the serial workload. [Seeded vault diagnostic 48018149646](https://github.com/en0ma/hybrid/actions/runs/48018149646) at 63ebbfb2ef95e63ed4d2bf95c74d5b88cecf5e06 all 13 jobs passed; one maker Hybrid fees 55,000 → 45,000 → 35,000 vs Manifest 35,000 → 25,000 → 25,000. Eight makers 195,000 → 115,000 → 105,000 vs 175,000 → 95,000 → 95,000. Eight-maker Hybrid packet total 13,496 → 9,656 → 9,667, successful lifecycle CU 121,775 → 119,375 → 119,375; settlement CU unchanged 46,716. Remaining fee gap 10,000. [Regression 48018149653](https://github.com/en0ma/hybrid/actions/runs/48018149653) all 11 jobs passed.

## Footprint experiment 3: whole-market sparse encoding

Combine lossless epoch sparsity with bounded physical-slot bitmaps for seats, active orders, pending debits and LP ranges. Retain every byte of every nonzero row, the complete market header, exact epoch history and current sqrt price. Explicit bounded epoch stream length and canonical re-encoding; reject invalid masks, zero-present rows, extra/truncated input and unsupported layout tag. No owner dictionary, row eviction, narrowed price precision or capacity reduction. Reconstruct canonical layout-6 bytes and use its existing loader (which does not by itself prove every active-order invariant); byte-level round trips are tested before/after cancel, replace, both trade directions, payout and replay, and in the existing mixed-asset/epoch/live-LP fixture.

At eight seats, serialized projections including 330 bytes of classic SPL vaults: empty 676; eight resting orders 1,636; one full executed epoch with all claims pending 2,085; same epoch fully paid 1,957. Against Manifest's measured 2,026 bytes, these are approximately 19.25% smaller before trade, 2.91% larger during pending payouts, 3.41% smaller after payout. Full occupancy worst-case is 6,376 bytes (14-byte overhead). These are codec size assertions pending native verification, not actual allocated footprint/rent or a competitive pass. Solana growth/shrink costs, payer/top-up consent, deterministic rent return, bounded heap/CU, migration and recovery still need a separately reviewed live design. Retain original layout 6 and all benchmark contracts.
