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
