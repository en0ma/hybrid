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
