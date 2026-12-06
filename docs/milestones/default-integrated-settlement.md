# Default integrated settlement candidate

Based on merged M86 `58da984f7fc3795b3ae3c0684c4e032bbc9173c4`. The operator requested that the optimized architecture become the default. This PR makes layout 6 available in the ordinary, no-research-flag program build; it is **not** approval to deploy or upgrade a public program.

## Design

- Retain the standard Solana entrypoint and every existing legacy opcode/ABI for legacy markets. Dispatch new signed 19-byte opcode-47 layout-6 initialization (legacy is 3 bytes), and subsequent calls for program-owned `HYBHOTP2` layout-6 accounts, before legacy aggregate coverage dispatch. Reject malformed/other integrated layouts; never fall back after integrated execution. Full existing integrated loaders continue checking canonical market, ownership, bounds, journal and passive pool. No raw-pointer adapter or account migration.
- Compile the same integrated state machine in the default build using safe AccountInfo borrow guards and the existing checked classic SPL CPI helpers; preserve the isolated Pinocchio implementation for historical research. Layout 6 supports eight seats and six signed claims per batch. Individual claims, passive and mixed instructions remain available. No unsigned payouts. The SDK root exports `initMarket` (layout 6 default), account size, signed seat/order/deposit/withdraw/trade/claim builders and payout grouping; explicit legacy builders unchanged.
- New markets require allocated/rent-exempt integrated state and empty authenticated classic SPL vaults before signed initialization. Existing legacy markets keep their existing state and instructions. No automatic in-place migration or claim redirection. Client workflows using legacy-specific builders need an explicit migration/integration plan, and broader legacy client workflow integration must be completed and tested before release. SDK range open/redeem, passive and mixed builders preserve the existing integrated ABI.

## Verification

Previous merged isolated Pinocchio research ELF: eight-maker six-signer median 36,939 CU vs pinned Manifest 41,264.5; lifecycle 110,960 vs 141,097. These are **not** measurements of this combined default ELF. The new paired workflow builds unmodified release profile with no research flags, runs the same signed 1/8-maker two-trial serial/batch3/batch6 fixtures and exact receipt/rollback auditor; existing PR CI exercises the legacy path. Operator authorized a revised 786,432-byte (768 KiB) default ELF budget on 2026-12-03 after the combined build measured 659,680 bytes. All CU/security limits remain unchanged; exceeding the revised budget remains a blocker. Historical research-only build commands must explicitly use --no-default-features to preserve isolated configuration. No local Rust build executed here.

- [ ] Default ELF, native tests, Clippy, SBF legacy lifecycle, CU/ELF budgets, SDK ABI tests, and default signed batch distribution green on exact head.
- [ ] Signed mixed ASK/BID, passive range, multi-epoch and late rollback on the default binary, coexistence/hostile cross-layout and migration/recovery evidence.
- [ ] Compare measured default CU against pinned Manifest, retain losses and complete #87 production-relevant disposition.
- [ ] Exact-head code/security review, independent production audit and M85 approval. No deployment or launch.


## Mixed-route heap remediation candidate

Review of c52272d8 found repeated full-ledger allocations can exceed the 32 KiB SBF bump allocator for eight-seat four-leg routes. Reuse the full transition buffer and eager prefix allocation across all legs; outer staged atomic commit and original checked row, price, balance, journal, pool and limit validation remain. Added native eight-seat/four-leg tests with all eight live ranges, both directions, byte equality to sequential transitions and failed-limit rollback. Added default-ELF funded regression exercising active plus three passive legs in both directions with eight funded LP seats and exact byte/wallet oracle, frozen outgoing CPI rollback, and no heap-frame request. Remaining smaller planner allocations and total heap high-water must still be verified by SBF evidence; no claim that every valid route shape fits until that evidence exists. No security finding resolved prematurely. Corrected prior CI formatting and inverse dependency-feature evidence query. Original bytecode/compute limits were unchanged by the heap remediation; the subsequent operator-authorized ELF budget revision is recorded above.

## Exact-head default runtime evidence (2026-12-03)

Head `0725dd9d4f43b0a8f860568c9a052c0cf32f7135`: nine workflows green; PR Gate technical jobs green, draft gate failed. Default ELF 659,728 bytes within 786,432-byte budget. [Four-leg funded regression](https://github.com/en0ma/hybrid/actions/runs/47201899752) passed both directions with eight seats, three passive legs, two aggregate CPIs and two late rejection receipts. This demonstrates the reported route, not every possible heap high-water bound. Review remains open pending independent confirmation.

[Paired distribution](https://github.com/en0ma/hybrid/actions/runs/47201899936) passed evidence validation, not competitive acceptance. Two trials per row:

| Makers | Variant | Hybrid settlement median CU | Manifest median CU | Hybrid lifecycle median CU | Manifest lifecycle median CU |
|---|---|---:|---:|---:|---:|
| 1 | serial | 29975 | 11850 | 62841 | 43866 |
| 1 | batch3 | 30847 | 11850 | 63713 | 43866 |
| 1 | batch6 | 30847 | 11850 | 63713 | 43866 |
| 8 | serial | 134060 | 41264.5 | 352932 | 138097 |
| 8 | batch3 | 103954 | 41264.5 | 322826 | 141097 |
| 8 | batch6 | 97524 | 41264.5 | 316396 | 141097 |

All six settlement medians miss competitive targets. Eight-maker batch6 is 136.3% above Manifest, versus the prior isolated research 36,939 CU. Keep draft; do not promote on evidence-only green. Next isolate standard entrypoint/account adaptation, checked SPL CPI construction and state transition costs with matched signed receipts and per-opcode profiling; these are hypotheses, not measured attribution. Preserve legacy ABI, validation, atomicity and custody. No production authorization.

## Operator-directed architecture pivot (2026-12-03)

The operator approved making the winning Pinocchio execution architecture the default foundation, superseding the earlier standard AccountInfo entrypoint design. Preserve the isolated M86 implementation as a control; do not simply enable research flags in the default build because their entrypoint omits legacy instructions. The standard adapter remains a comparison/control until replacement is validated, not the intended release architecture.

Implementation sequence:
1. Establish a distinct production integrated Pinocchio backend configuration, preserving the exact winning account and CPI path, layout-6 ABI and heap remediation. Keep research-only variants isolated.
2. Design a single dispatch boundary that selects layout-6 only after program ownership and header validation (or exact new initializer ABI), rejects malformed integrated requests and never retries a failed integrated instruction through legacy. Preserve runtime duplicate-account alias semantics, signer/writable privileges and borrow safety. Do not introduce unchecked account conversions to bridge the legacy processor. Port legacy handlers or use a separately reviewed safe compatibility boundary; demonstrate all existing opcodes and aggregate guards.
3. Compare matched signed receipts against the isolated control and pinned Manifest, including per-opcode CU, full lifecycle, both directions, passive/mixed routes and late CPI rollback. Default eight-maker batch6 target <= 37,138.05 median CU (10% below 41,264.5), p95 no worse than Manifest. Preserve all original competitive criteria and issue #87 scope; two trials are screening only.
4. Run exact-head native, SBF, SDK, legacy and hostile cross-layout tests; independently review entrypoint, account aliasing, CPI and heap bounds. Keep PR draft until competitive and correctness evidence is reviewed. No deployment or M85 waiver.

This is an architecture decision, not an implemented entrypoint replacement. The prior standard adapter evidence remains historical.

## Native candidate speed-profile recovery (2026-12-04)

Exact head 6227c9a5667303c0bca8716de83a53a676bb4261: paired audit 47341834164 and funded four-leg 47341834186 passed. Two-trial eight-maker batch6 median 36,809 CU vs Manifest 41,264.5 (10.80% lower); lifecycle 111,867 vs 141,097 (20.71% lower). Other settlement medians: one-maker serial 11,263, batch3/6 11,752 vs 11,850; eight-maker serial 46,910 and batch3 39,033 vs 41,264.5. Candidate still lacks legacy dispatch. The release speed profile is now committed rather than rewritten by candidate CI; this affects the standard default too and requires fresh exact-head size, correctness and CU evidence. No default entrypoint switch, merge or deployment authorization.

## Default native activation and signed evidence (2026-12-05)

The native Pinocchio SBF entrypoint is now selected by the ordinary default build, with independent `native-integrated` dependencies and all 49 legacy opcode routes. The host AccountInfo processor remains a test/control interface. No migration or deployment is authorized. PR #88 was marked ready for review at operator request; this supersedes draft status only, not acceptance or launch requirements.

Exact head `ef8b53949932f93f1106ffc668443011324668f0`: all eleven technical workflows passed. [Default funded regression](https://github.com/en0ma/hybrid/actions/runs/47577731958) requires 104–105 successful legacy receipts, finalized rejection/rollback evidence, two-tick ASK/BID commitments, hybrid BUY/SELL, LP redemption and zero residual liabilities, plus the integrated eight-seat four-leg regression. [Default paired distribution](https://github.com/en0ma/hybrid/actions/runs/47577731950) uses two trials per row; eight-maker batch6 median settlement 36,766 vs 41,264.5 CU (10.90% lower), p95 36,766 vs 41,358; lifecycle median 111,921 vs 141,097 CU (20.68% lower). Other settlement medians: one-maker serial 11,272, batch3/6 11,755 vs 11,850; eight-maker serial 46,975 and batch3 39,000 vs 41,264.5. Only eight-maker batch6 meets the 10% settlement target. This is screening evidence, not full competitive acceptance.

PR Gate remains blocked by two review threads: heap bounds and research build isolation. The latter is addressed by explicit no-default-features in 16 historical M86 workflows at `2428f6e225d7055ae96da7294f7ff86ae4447090`; historical workflow execution is not yet verified. Issue #87 broader workload, packet, rent, fee and distribution targets remain open; M85 independent production authorization remains mandatory.
