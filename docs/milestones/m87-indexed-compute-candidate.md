# Indexed compute candidate (not activation)

Extract only the two indexed state/native runtime source files from PR #92 at 425e83b0eabbb911e23bae6fdd505a7103e73ed0, based on merged #95 (f31bcdbc1fbb4ac32ed59bd46468d38cdf1d2c54). Retain current SDK, signed fixture and evidence accounting. No default feature or layout switch.

Prior #92 research included fixed-width native parsing, specialized serial claims, mask width fix and bulk compaction. Its historical evidence is not proof of the current integrated candidate; compare fresh funded eight-lane run and the five original signed paired resource probes.

Reference signed trial-zero #95: https://github.com/en0ma/hybrid/actions/runs/48892869728/job/150369888767. Indexed/Manifest settlement CU single 27073/11852, eight serial 188891/41358, two markets 56226/23704, partial 32518/11898, stress 63452/23732. Reference funded batch #94: 72038 settlement, 345897 lifecycle CU, 120000 fees and 2014 bytes market/vault paid footprint. #96 batch diagnostic is separately under review: https://github.com/en0ma/hybrid/actions/runs/49003757177/job/150728819221. Its matched ALT-inclusive lifecycle is 6575 wire bytes, 8 transactions, 2870 allocated bytes and 17180560 lamports rent. Preserve independently verified wins and custody/security invariants.

This draft is a compute research candidate, not a merge recommendation. Require exact-head unit/fuzz, standard PR workflows, both funded backends, all five paired workloads, independent review, and matched batch comparison after #96 lands. A relative improvement against indexed main is not a win against Manifest. Record metrics independently; do not switch default, deploy, migrate, or claim acceptance. Further compute PRs should be scoped to verified independent wins.
## First exact-head candidate results

Head de68b1e15db988e010e63b99efb2ec932becd543. Eight funded tests and five signed serial probes plus comparator passed. Core CI failed two Clippy chunks_exact_to_as_chunks warnings (treated as errors); draft-only merge gate also failed as intended. No unresolved Codex review findings.

| Workload | Indexed main #95 CU | Candidate CU | Manifest CU |
|---|---:|---:|---:|
| Single |27073|23245|11852|
| Eight serial |188891|115553|41358|
| Two markets |56226|47720|23704|
| Partial |32518|27264|11898|
| Stress |63452|53740|23732|

Resource footprint, fees and wire unchanged in all five. Candidate funded eight-derived settlement 66549 vs 72038 CU, lifecycle 347799 vs 345897 CU (+1902 regression), failed batch 10985 vs 11580 CU. Evidence: https://github.com/en0ma/hybrid/actions/runs/49004993607/job/150730362985 and https://github.com/en0ma/hybrid/actions/runs/49004993633/job/150734724388. All settlement cases still lose against Manifest. Do not merge the whole candidate on these data. Need isolate/recover lifecycle regression and preserve prior competitive wins.

Next head integrates merged #96 (b515c0a760444d98b09c8328a2497bb65faee427), replaces two constant chunks_exact loops with as_chunks, enables the exact signed batch resource diagnostic on this branch as well as eight funded and five serial lanes. Recheck core and review; no gate weakened.

## Second candidate results

Head 812ae7f6a59a97ad9ac714e633edc42505b9ba1c: all eight funded lanes, five signed serial workloads and paired batch diagnostic passed. No Codex findings. Main Verification and deterministic core CI failed on one rustfmt line-wrap; the draft gate failed as designed. Exact formatting diff applied in next head; no semantic change. Core CI did not reach Clippy or unit tests in this run.

| Workload | Indexed main settlement CU | Candidate settlement CU | Main lifecycle CU | Candidate lifecycle CU |
|---|---:|---:|---:|---:|
| Single |27073|23239|52238|48407|
| Eight serial |188891|115270|442411|368849|
| Two markets |56226|47702|111454|102936|
| Partial |32518|27253|99843|94117|
| Stress |63452|53718|206144|196448|
| Eight batch |72038|66426|345897|340344|

Funded failed batch CU 10962 vs 11580. The previous batch lifecycle regression is recovered (-5553 CU). All five serial footprint, fee, wire results and the batch matched resource results unchanged. Batch signed evidence https://github.com/en0ma/hybrid/actions/runs/49008606356/job/150744511246; serial https://github.com/en0ma/hybrid/actions/runs/49008606265/job/150746227742; funded https://github.com/en0ma/hybrid/actions/runs/49008606354/job/150742052459. Indexed settlement/lifecycle CU still lose to Manifest; improvements are relative to indexed main. Require fresh exact-head core, review, signed evidence and no default runtime regression before merging. No release acceptance.
