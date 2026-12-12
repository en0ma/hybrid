# Indexed signed resource checkpoint

PR #95 exact head 7dcddfcefa9516de083ac6883c6ab3c91835c5fc passed all five paired trials, resource aggregation and standard gates. Merged main f31bcdbc1fbb4ac32ed59bd46468d38cdf1d2c54. Evidence: https://github.com/en0ma/hybrid/actions/runs/48892869728/job/150369888767

| Case | Resting bytes H/M | Final bytes H/M | Lifecycle fee H/M | Settlement CU H/M |
|---|---|---|---|---|
| Single | 854/826 | 950/906 | 60000/35000 | 27073/11852 |
| Eight | 1694/1946 | 2014/2026 | 270000/175000 | 188891/41358 |
| Two markets | 1708/1652 | 1900/1812 | 120000/70000 | 56226/23704 |
| Partial | 974/986 | 1118/1066 | 105000/60000 | 32518/11898 |
| Stress | 1948/1972 | 2236/2132 | 210000/120000 | 63452/23732 |

Trial zero, signed protocol creation, seeded mints and user accounts, individual payouts. Storage and corresponding rent wins independent of compute losses. Default layout-6 baseline unchanged.

## Next batch diagnostic

Explicit M87_BATCHED_RESOURCE_PAIR=1, indexed isolated ELF, original eight-maker economic fixture. Hybrid combines two signed vault creates, real signed finalized ALT creation/extension, two four-maker setup groups and two batch payouts (6+2), with exact signed wire, resolved ALT addresses and claimant signer checks; Manifest uses bundled three-instruction per-maker setup and individual payouts. Keep market/vault storage and all allocated storage including ALT separately. All signed protocol setup transactions counted. Both sides seed mints/user wallets identically. This is not a comparison against every possible Manifest packing strategy. No on-chain change, default switch, migration or production authorization. Matched 20-trial evidence and additional differentiated security/functional gates remain outstanding.
