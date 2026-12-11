# Verified main baseline and indexed SDK integration

2026-12-11; main source commit 96a7da01471b177247a7beb0e316a6e75b3b0001. Full distribution run 48791762826 (100 paired jobs + compare passed, source-tree equivalence checked; default ELF SHA256 08c441e0ab10b6c8a5279e5074aa1a201b74085ebff9c1e7058b62385c58c7ef, 776520 bytes). Manifest pinned d04b7aa90b098ba64ebcdf398e9a24d89a9114d8. Audit: https://github.com/en0ma/hybrid/actions/runs/48791762826/job/150151541178

| Workload | Settlement median CU Hybrid / Manifest | Settlement p95 | Lifecycle median CU | Final bytes | Rent lamports | Lifecycle fee lamports | Lifecycle wire bytes |
|---|---|---|---|---|---|---|---|
| Single | 11251 / 11852 | 11251 / 11852 | 25466 / 44614 | 1602 / 906 | 10088880 / 6553200 | 55000 / 35000 | 3437 / 2420 |
| Eight serial | 46708 / 41223 | 46708 / 41358 | 121877 / 138687 | 6362 / 2026 | 34269680 / 12242800 | 195000 / 175000 | 13496 / 11940 |
| Two market | 23325 / 23696 | 23325 / 23704 | 51003 / 92986 | 3204 / 1812 | 20177760 / 13106400 | 110000 / 70000 | 6874 / 4840 |
| Partial | 12353 / 11799 | 12353 / 11910 | 39988 / 54481 | 2282 / 1066 | 13543280 / 7366000 | 80000 / 60000 | 5004 / 3997 |
| Stress | 24708 / 23728 | 24708 / 23820 | 77282 / 114148 | 4564 / 2132 | 27086560 / 14732000 | 170000 / 130000 | 10868 / 8768 |

Maximum lifecycle packet 614 / 598 bytes all cases. Stress incurred median 81856 / 121308 CU, matched failure median 4574 / 7158 CU. Two-trial eight-maker batch settlement 36897 / 41264.5 CU and full lifecycle 111316 / 141097 CU: https://github.com/en0ma/hybrid/actions/runs/48790789003. All five serial lifecycle medians lower, two settlement medians lower, no serial 10% target passes. Full evidence audit passes; measured gates and releaseAccepted both false.

Current main indexed funded evidence (eight lanes passed): https://github.com/en0ma/hybrid/actions/runs/48790184671. Derived layout batch settlement 72038 CU, lifecycle 345897 CU, 50000/120000 settlement/lifecycle fees, 6574 total wire bytes, 2014 paid market+vault bytes and 12181840 lamports rent; ALT rent separate. Not matched Manifest resource acceptance.

## SDK integration boundary

This PR extracts the opt-in indexed instruction descriptors, structure and liability decoders, and finalized read-only RPC settlement preflight from PR 92. Exports are additive; existing SDK and default layout-6 routing are unchanged. No program/state code change. A caller must explicitly target the isolated indexed runtime, validate program identity, obtain fresh finalized accounts, and authorize signing. SDK preflight does not replace on-chain validation. No deployment, migration or public RPC submission.

New reusable planner builds ordered new-maker registration/deposit/place bundles, groups up to four independent makers with common sponsor and market, and compiles v0 transactions with exact expected signer identities and <=1232 serialized packet bytes. It takes caller-supplied verified finalized lookup tables, recent blockhash and explicit payer; no signing or sending. Existing funded eight-maker fixture now uses SDK initialization, ordinary setup, execution, batch and packet planner; retains signed vault creation/ALT setup, actual finalized lookup readback, signatures, token/rent conservation, wrong-epoch rollback and fee assertions. Vault/ALT provisioning remains fixture-specific; reusable provisioning and matched resource comparison follow separately. SDK/RPC preflight tests are mocked, not a claim of production authorization.

Required: exact-head SDK tests, normal PR gates, all eight funded indexed lanes, independent review and no unresolved findings. Keep #92's later serial/active runtime experiments out of this PR. Next: SDK provisioning + matched resource benchmark, then independent partial/stress/serial CU improvements with current-main non-regression.
