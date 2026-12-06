# Post-M86 competitive acceptance (#87)

Based on PR #88 exact head `2774517b48e555e46bb0c4465fa856749f642b22`. This stacked evidence-only increment does not alter on-chain code, the custody/ABI contract, or any competitive thresholds. Do not merge before #88 is independently reviewed and merged; rebase and rerun exact-head evidence thereafter.

## Verified predecessor evidence

[Full default-native distribution run 47601468087](https://github.com/en0ma/hybrid/actions/runs/47601468087) completed 120 funded probe jobs and one comparison audit, 20 trials per full-fill variant. Eight-maker batch6 median 36,905 vs 41,223 CU (10.47% lower); lifecycle 112,714 vs 138,819.5 CU. Eight-maker serial 46,716 vs 41,223; one-maker serial 11,246 vs 11,852. Rent, footprint, lifecycle fees and multiple packet metrics still fail. The historical audit's withinElfBudget field uses the obsolete 458,752-byte research budget; the actual default build separately checks the operator-approved budget. Do not treat audit success as competitive acceptance.

## New workflow

Post-M86 default five-workload distribution builds the unmodified default ELF and pinned Manifest, with the existing offline signed layout-6 runners, exact-head artifacts, deterministic fixture trials, and independent raw-report audit. Push runs a two-trial smoke (10 jobs); workflow dispatch sample=full requests 20 trials for each original workload (100 jobs). Individual payouts only, so batch variants remain separately measured. No mixing predecessor results with this new head. The audit reports all five scenarios including failure/resource metrics even when performance loses. Smoke is not acceptance. CI must verify these newly combined runners; no results claimed yet.

Remaining: competitive footprint/rent, max packet and fee optimization; serial, partial and stress CU; separate differentiated feature contracts and signed mixed-asset/epoch/live-LP batches; independent security review, migration/recovery and M85 production authorization. Keep issue #87 open.
