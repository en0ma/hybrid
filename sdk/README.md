# Hybrid alpha instruction SDK

This is a dependency-free, ESM library for constructing Hybrid instruction
descriptors. Each result contains `programId`, `keys`, and a `Buffer` called
`data`. To use Solana web3.js, pass it to `new TransactionInstruction(result)`.

The caller must supply correct, verified PublicKey values and derive all PDAs.
The SDK does **not** sign transactions, perform price discovery, calculate
slippage, inspect balances, select makers, or verify the on-chain state.
The ABI is alpha and subject to incompatible changes. Do not blindly submit
transactions with keys supplied by untrusted parties.

```js
import { TransactionInstruction } from "@solana/web3.js";
import { swap } from "./src/instructions.mjs";

const descriptor = swap(programId, {
  market, custody, page: askPage, ownerPage: askOwners,
  taker, takerQuote, takerBase, quoteVault, baseVault,
  vaultAuthority, tokenProgram, makerBalances: [makerBalance],
}, { side: "buy", mode: "exact-in", amount: 1000n, limit: 900n });
const instruction = new TransactionInstruction(descriptor);
```

Use `BigInt` for token amounts and fixed-point values to prevent precision loss.

Supported builders: place/cancel ask and bid (page 0, collateralized ABI),
four active swap modes, maker collateral deposit/withdraw, maker balance
initialization, passive pool initialization, LP deposit and principal redemption.

`npm --prefix sdk test` runs ABI layout and negative-input tests using Node's
built-in test runner. This SDK alone is **not** sufficient for production trading:
quote correctness, account discovery, market data, execution simulation,
transactions and signing must be provided by integrating clients.

## Passive-enabled markets (M82)

Read authenticated market flags before building token-moving instructions.
For flag bit `2`, supply `marketFlags` and `aggregateGuard: {pool, reserve,
baseVault, quoteVault}` in the account descriptor. Derive the canonical
`passive-pool` and `lazy-reserve` PDAs; use both canonical SPL vaults from
custody. The guard tail is appended after the original inner account list,
including intentional repeated keys. A legacy market without the flag uses
the original ABI. Omitting a required guard fails closed when flags are
supplied. LP open/close always require a guard, since initialization sets
the flag. The pool initialization builder marks the market writable.
Settlement discovery authenticates the pool and adds LP inventory and fees
to the vault floor when the flag is present. Claim callers must pass the
same verified guard and flags (including the non-payout vault) when enabled.
For partial LP redemption use `expectedRevision` and `burnLiquidity`
together with `nonce`; amounts are integer atoms and liquidity is u128.

## Optimized setup for new integrated markets

The root SDK now exposes two transaction planners for layout 6:
`planIntegratedMarketSetup(web3, programId, accounts, options)` and
`planIntegratedMakerSetup(programId, accounts, options)`. These are the
recommended default setup workflows for **new** markets and unregistered
maker seats. The first returns three ordered transaction groups (two
payer-seeded classic SPL vaults, then signed market initialization);
the second returns a single register/deposit/place bundle. Every group
includes required signer public keys. Existing low-level and legacy
builders remain unchanged.

```js
import * as web3 from "@solana/web3.js";
import { planIntegratedMarketSetup, planIntegratedMakerSetup,
  integratedMarketBytes } from "@hybrid-dex/instructions";

const marketPlan = await planIntegratedMarketSetup(web3, programId,
  { payer, market, baseMint, quoteMint }, {
    seats: 8,
    vaultRentLamports: await connection.getMinimumBalanceForRentExemption(165),
    marketRentLamports: await connection.getMinimumBalanceForRentExemption(integratedMarketBytes(8)),
  });
// Sign, simulate, submit once, reconcile and authenticate each group in order.
const makerPlan = planIntegratedMakerSetup(programId,
  { ...marketPlan.accounts, maker, wallet: makerBaseTokenAccount }, {
    side: "ask", index: 0, depositAmount: 100n, baseQty: 100n,
    priceX64: 1n << 64n, sqrtPriceX64: 1n << 64n,
  });
// One atomic transaction containing makerPlan.instructions.
```

Use a fresh signing market key and an on-curve payer. The two seeded
accounts are owned by the classic SPL Token program; their token authority
remains the market PDA. A seed does not authorize withdrawals. Check
addresses are unused and rent is current before setup, and authenticate the
mint/vault graph after finalized creation. Do not blindly resubmit a
partially completed market plan; reconcile existing vaults and signatures
first. The maker bundle is for a previously unregistered seat (initial
generation 1), not a recycled or existing seat. Supply the correct source
token account and sufficient collateral, including bid rounding/fees.
On-chain validation is authoritative. Existing live-maker sessions,
legacy markets and payout paths are unaffected. These helpers do not
sign, send or migrate accounts.
