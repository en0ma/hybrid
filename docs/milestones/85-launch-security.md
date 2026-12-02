# Milestone 85: Production security and launch preparation

Status: implementation resumed on main after M86 research closeout (merge `58da984f7fc3795b3ae3c0684c4e032bbc9173c4`, PR #86). Final security audit must cover the exact optimized release candidate and all reachable instruction paths; the operator-approved research closeout does not certify production readiness or full original competitive acceptance. Deferred competitive evidence is tracked in [#87](https://github.com/en0ma/hybrid/issues/87). This PR does not authorize any deployment or upgrade.

## Scope and acceptance

- Independent review/audit, finding triage and remediation with negative tests.
- Authority and upgrade governance, reproducible build/deployment binding, monitoring, incident response, controlled rollout and explicit launch approval.
- Final release candidate must pass M85 security/operations gates and receive explicit operator disposition on outstanding production-relevant competitive/evidence requirements tracked in #87. M86 research closeout alone does not clear those requirements. Sandbox evidence alone is insufficient.

## P0: executable and upgrade authority observation

Added read-only SDK `inspectUpgradeAuthority` and operator CLI `devnet-demo/src/inspect-upgrade-authority.mjs`. Require pinned Hybrid ID, genesis, source commit, expected ELF SHA-256 and length, ProgramData capacity and deployment slot, explicit authority address or null (immutable), minimum finalized context slot and max lag (0–64 slots). Derive canonical upgradeable-loader ProgramData PDA; read program and ProgramData together in one finalized context; validate owner, executable flags, state discriminants, binding, authority option, slot, ELF bytes/hash and zero trailing padding. Fail closed on mismatch or stale/changed RPC identity. This deliberately supports only the upgradeable loader and a zero-padded known binary, not arbitrary loader versions or previously nonzero trailing capacity.

Example invocation (operator supplies a trusted policy, no credentials in the file):

```sh
cd devnet-demo
SOLANA_RPC_URL=https://YOUR_TRUSTED_RPC node src/inspect-upgrade-authority.mjs ./trusted-deployment-policy.json
```

Required policy fields: schemaVersion (1), programId, genesisHash, sourceCommit (40 lowercase hex), elfSha256 (64 lowercase hex), elfBytes, programDataBytes (including 45 byte loader metadata), deploymentSlot, minContextSlot (at least deploymentSlot), maxLagSlots, upgradeAuthority (base58 public key or explicit null). Use values from independently authenticated build and governance records, never construct expected policy by copying the observed RPC output. The verifier never signs or submits anything, does not log endpoint credentials, and returns releaseApproved=false and governanceVerified=false. A matching hash does not prove reproducible source build or that an authority is a secure multisig; governance ownership, threshold, membership, rotation, timelock and signed authorization need separate verification. RPC is a trusted observation boundary, not a cryptographic proof of chain state; independent endpoints and operator attestation remain required. Freshness only describes the observation, not future protection against upgrades. No real public-network authority observed.

## Remaining phases

- [ ] P0 exact-head tests and funded loader integration evidence; signed build provenance.
- [ ] P1 authority governance inventory, multisig policy, signer separation, approval/rotation and revocation procedures; verify actual governance.
- [ ] P2 independent security audit of final code, threat-model coverage, finding remediation and regression tests. Include M84 outstanding dedicated review and M86 changes.
- [ ] P3 monitoring and fail-closed incident handling: custody floors, maker balances, claims, stale receipts, unexpected upgrades; independent alert delivery and drills.
- [ ] P4 controlled rollout/recovery plan, public devnet lifecycle evidence or explicit operator decision, deployment/rollback rehearsal with no real assets, exact candidate hash and approvals.
- [ ] P5 release gate: disposition of #87 production-relevant requirements, independent audit, governance and incident rehearsal evidence, explicit operator authorization. No automatic activation.

## Exit gates

- [ ] Implementation and positive/negative tests committed.
- [ ] Exact-head CI green; preserve all existing SBF, CU and ELF limits.
- [ ] Evidence and limitations documented; independent review of security-sensitive code.
- [ ] Sequential merge with expected head SHA. No production activation without explicit approval.

## M86 integration checkpoint — 2026-12-01 (operator local date)

M86 merged into main at 58da984f after all nine exact-head CI workflows passed and clean automated code review. The research-only signed batch path remains opt-in, not production routing. M85 prior head 3ca1bf5 passed eight workflows and automated code review on M84; no dedicated security-review completion receipt found. Merge current main into the M85 branch without rewriting history: the four implementation/test/package blobs from 3ca1bf5 are unchanged, with no overlapping main edits; only this document is updated for the new scope. Require fresh exact-head CI, automated code/security review and ultimately independent production audit. No launch, deployment, upgrade or governance attestation performed. Next implementation phase is funded local upgradeable-loader observation with pinned independent policy and adversarial cases, then governance and release evidence. Do not mistake synthetic/mock evidence for actual production multisig or deployment proof.
