# Milestone 85: Production security and launch preparation

Status: implementation started on merged M84 `1f42870d40cac197052ff5b5b890584f7f6d7fef`. M86 optimization (PR #86) is a separate pre-launch requirement; final audit must cover the optimized release candidate. This PR does not authorize any deployment or upgrade.

## Scope and acceptance

- Independent review/audit, finding triage and remediation with negative tests.
- Authority and upgrade governance, reproducible build/deployment binding, monitoring, incident response, controlled rollout and explicit launch approval.
- Final release candidate must pass M86 competitive gates and M85 security/operations gates. Sandbox evidence alone is insufficient.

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
- [ ] P5 release gate: M86 competitive acceptance, independent audit, governance and incident rehearsal evidence, explicit operator authorization. No automatic activation.

## Exit gates

- [ ] Implementation and positive/negative tests committed.
- [ ] Exact-head CI green; preserve all existing SBF, CU and ELF limits.
- [ ] Evidence and limitations documented; independent review of security-sensitive code.
- [ ] Sequential merge with expected head SHA. No production activation without explicit approval.
