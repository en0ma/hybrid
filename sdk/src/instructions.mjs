// Hybrid alpha ABI instruction builders.
// The returned object can be passed to @solana/web3.js TransactionInstruction.
// This module does not derive addresses, fetch accounts, or sign transactions.
const MAX_U64 = (1n << 64n) - 1n;
const MAX_U128 = (1n << 128n) - 1n;

export function unsigned(value, bits, name) {
  if (typeof value !== "bigint" && !(typeof value === "number" && Number.isSafeInteger(value))) {
    throw new TypeError(`${name} must be bigint or a safe integer`);
  }
  const n = BigInt(value);
  if (n < 0n || n > (bits === 64 ? MAX_U64 : MAX_U128)) {
    throw new RangeError(`${name} is outside u${bits}`);
  }
  return n;
}

function le(value, bytes, name) {
  let v = unsigned(value, bytes * 8, name);
  const result = Buffer.alloc(bytes);
  for (let i = 0; i < bytes; i++) {
    result[i] = Number(v & 255n);
    v >>= 8n;
  }
  return result;
}
function required(value, name) {
  if (value === undefined || value === null || value === "") {
    throw new TypeError(`Missing account: ${name}`);
  }
  return value;
}
function meta(accounts, role, flags) {
  return {
    pubkey: required(accounts[role], role),
    isWritable: flags.includes("w"),
    isSigner: flags.includes("s"),
  };
}
function instruction(programId, accounts, roles, data) {
  required(programId, "programId");
  return {
    programId,
    keys: roles.map(([role, flags]) => meta(accounts, role, flags)),
    data: Buffer.concat(data),
  };
}

// Guard tail is intentionally appended AFTER the inner ABI and alias checks.
// The same vaults/ledger accounts may already occur in the inner instruction.
export const MARKET_FLAG_AGGREGATE_GUARD = 2;
const accountId = key => typeof key?.toBytes === "function"
  ? Buffer.from(key.toBytes()).toString("hex")
  : key instanceof Uint8Array ? Buffer.from(key).toString("hex") : String(key);
export function appendAggregateGuard(ix, accounts, mandatory = false) {
  const flags = accounts.marketFlags;
  if (flags !== undefined && (!Number.isInteger(flags) || flags < 0 || flags > 65535)) {
    throw new RangeError("Invalid authenticated market flags");
  }
  const guard = accounts.aggregateGuard;
  if (!guard) {
    if (mandatory || (flags & MARKET_FLAG_AGGREGATE_GUARD)) {
      throw new Error("Aggregate solvency guard required");
    }
    return ix;
  }
  if (flags !== undefined && !(flags & MARKET_FLAG_AGGREGATE_GUARD)) {
    throw new Error("Aggregate guard supplied for unguarded market");
  }
  const roles = ["pool", "reserve", "baseVault", "quoteVault"];
  const keys = roles.map(role => required(guard[role], "aggregateGuard." + role));
  if (new Set(keys.map(accountId)).size !== keys.length) {
    throw new Error("Aliased aggregate guard account");
  }
  for (const [i, role] of roles.entries()) {
    if (accounts[role] != null && accountId(accounts[role]) !== accountId(keys[i])) {
      throw new Error("Aggregate guard " + role + " mismatch");
    }
  }
  ix.keys.push(...keys.map(pubkey => ({ pubkey, isWritable: false, isSigner: false })));
  return ix;
}

const activeOrderRoles = [
  ["market", "w"], ["page", "w"], ["ownerPage", "w"],
  ["makerBalance", "w"], ["maker", "s"],
];

export function placeOrder(programId, accounts, { side, priceX64, sqrtPriceX64, baseQty }) {
  if (side !== "ask" && side !== "bid") throw new RangeError("side must be ask or bid");
  return instruction(programId, accounts, activeOrderRoles, [
    Buffer.from([side === "ask" ? 6 : 8]),
    le(priceX64, 16, "priceX64"),
    le(sqrtPriceX64, 16, "sqrtPriceX64"),
    le(baseQty, 8, "baseQty"),
  ]);
}

export function cancelOrder(programId, accounts, { side, sequence }) {
  if (side !== "ask" && side !== "bid") throw new RangeError("side must be ask or bid");
  return instruction(programId, accounts, activeOrderRoles, [
    Buffer.from([side === "ask" ? 7 : 9]), le(sequence, 8, "sequence"),
  ]);
}

const swapRoles = {
  buy: [
    ["market", "w"], ["custody", "w"], ["page", "w"], ["ownerPage", "w"],
    ["taker", "s"], ["takerQuote", "w"], ["takerBase", "w"],
    ["quoteVault", "w"], ["baseVault", "w"], ["vaultAuthority", ""],
    ["tokenProgram", ""],
  ],
  sell: [
    ["market", "w"], ["custody", "w"], ["page", "w"], ["ownerPage", "w"],
    ["taker", "s"], ["takerBase", "w"], ["takerQuote", "w"],
    ["baseVault", "w"], ["quoteVault", "w"], ["vaultAuthority", ""],
    ["tokenProgram", ""],
  ],
};

/**
 * amount and limit correspond to the on-chain ABI:
 * buy exact-in: quote input, minimum base output; buy exact-out: base output, maximum quote input;
 * sell exact-in: base input, minimum quote output; sell exact-out: quote output, maximum base input.
 */
export function swap(programId, accounts, { side, mode, amount, limit }) {
  if (!(side in swapRoles) || !["exact-in", "exact-out"].includes(mode)) {
    throw new RangeError("Invalid swap side or mode");
  }
  if (!Array.isArray(accounts.makerBalances) || accounts.makerBalances.length > 8) {
    throw new RangeError("makerBalances must be an array with at most eight entries");
  }
  const opcode = side === "buy" ? (mode === "exact-in" ? 15 : 16) : (mode === "exact-in" ? 17 : 18);
  const ix = instruction(programId, accounts, swapRoles[side], [
    Buffer.from([opcode]), le(amount, 8, "amount"), le(limit, 8, "limit"),
  ]);
  for (const pubkey of accounts.makerBalances) {
    ix.keys.push({ pubkey: required(pubkey, "makerBalance"), isWritable: true, isSigner: false });
  }
  return appendAggregateGuard(ix, accounts);
}

const balanceRoles = {
  deposit: [
    ["market", ""], ["custody", "w"], ["makerBalance", "w"],
    ["maker", "s"], ["source", "w"], ["vault", "w"],
    ["mint", ""], ["tokenProgram", ""],
  ],
  withdraw: [
    ["market", ""], ["custody", "w"], ["makerBalance", "w"],
    ["maker", "s"], ["vault", "w"], ["destination", "w"],
    ["mint", ""], ["vaultAuthority", ""], ["tokenProgram", ""],
  ],
};
export function transferMakerCollateral(programId, accounts, { direction, asset, amount }) {
  if (!(direction in balanceRoles)) throw new RangeError("direction must be deposit or withdraw");
  if (asset !== "base" && asset !== "quote") throw new RangeError("asset must be base or quote");
  const guard = accounts.aggregateGuard;
  if (guard && accountId(accounts.vault) !== accountId(guard[asset === "base" ? "baseVault" : "quoteVault"])) {
    throw new Error("Aggregate guard collateral vault mismatch");
  }
  return appendAggregateGuard(instruction(programId, accounts, balanceRoles[direction], [
    Buffer.from([direction === "deposit" ? 13 : 14, asset === "base" ? 0 : 1]),
    le(amount, 8, "amount"),
  ]), accounts);
}

/**
 * Opcode 47: initialize a signed, rent-exempt zero market, custody and four
 * canonical head PDAs. The caller must allocate the market with the System
 * Program and initialize empty non-native classic SPL vaults first. This
 * descriptor does not derive PDAs, allocate accounts, or submit a transaction.
 */
export function initActiveMarket(programId, accounts, {baseDecimals, quoteDecimals}) {
  for (const [name, value] of [["baseDecimals", baseDecimals], ["quoteDecimals", quoteDecimals]]) {
    if (!Number.isInteger(value) || value < 0 || value > 255) {
      throw new RangeError(name + " must be a u8 integer");
    }
  }
  const ix = instruction(programId, accounts, [
    ["market", "ws"], ["custody", "w"], ["payer", "ws"],
    ["baseMint", ""], ["quoteMint", ""], ["baseVault", ""], ["quoteVault", ""],
    ["systemProgram", ""], ["tokenProgram", ""],
    ["askPage", "w"], ["askOwnerPage", "w"], ["bidPage", "w"], ["bidOwnerPage", "w"],
  ], [Buffer.from([47, baseDecimals, quoteDecimals])]);
  if (new Set(ix.keys.map(k => accountId(k.pubkey))).size !== ix.keys.length) {
    throw new Error("Aliased market initialization account");
  }
  return ix;
}

export function initMakerBalance(programId, accounts) {
  return instruction(programId, accounts, [
    ["market", ""], ["custody", ""], ["makerBalance", "w"],
    ["maker", "s"], ["payer", "ws"], ["systemProgram", ""],
  ], [Buffer.from([12])]);
}

export function initPassivePool(programId, accounts) {
  return instruction(programId, accounts, [
    ["market", "w"], ["custody", ""], ["pool", "w"],
    ["payer", "ws"], ["systemProgram", ""],
  ], [Buffer.from([19])]);
}

export function openPassivePosition(programId, accounts, {
  nonce, lowerSqrtPriceX64, upperSqrtPriceX64, liquidity, baseDeposit, quoteDeposit,
}) {
  return appendAggregateGuard(instruction(programId, accounts, [
    ["market", ""], ["custody", ""], ["pool", "w"], ["position", "w"],
    ["owner", "ws"], ["baseSource", "w"], ["quoteSource", "w"],
    ["baseVault", "w"], ["quoteVault", "w"], ["baseMint", ""],
    ["quoteMint", ""], ["tokenProgram", ""], ["systemProgram", ""],
  ], [
    Buffer.from([20]), le(nonce, 8, "nonce"), le(lowerSqrtPriceX64, 16, "lowerSqrtPriceX64"),
    le(upperSqrtPriceX64, 16, "upperSqrtPriceX64"), le(liquidity, 16, "liquidity"),
    le(baseDeposit, 8, "baseDeposit"), le(quoteDeposit, 8, "quoteDeposit"),
  ]), accounts, true);
}

export function closePassivePosition(programId, accounts, { nonce, expectedRevision, burnLiquidity }) {
  if ((expectedRevision === undefined) !== (burnLiquidity === undefined)) {
    throw new Error("Partial redemption requires revision and liquidity burn");
  }
  const data = [Buffer.from([21]), le(nonce, 8, "nonce")];
  if (expectedRevision !== undefined) {
    if (unsigned(burnLiquidity, 128, "burnLiquidity") === 0n) throw new RangeError("Zero liquidity burn");
    data.push(le(expectedRevision, 8, "expectedRevision"), le(burnLiquidity, 16, "burnLiquidity"));
  }
  return appendAggregateGuard(instruction(programId, accounts, [
    ["market", ""], ["custody", ""], ["pool", "w"], ["position", "w"],
    ["owner", "ws"], ["baseVault", "w"], ["quoteVault", "w"],
    ["baseDestination", "w"], ["quoteDestination", "w"], ["baseMint", ""],
    ["quoteMint", ""], ["vaultAuthority", ""], ["tokenProgram", ""],
  ], data), accounts, true);
}

/**
 * Opcode 43: read-only authenticated multilevel BID preflight.
 *
 * Accepts the complete canonical page-zero-prefixed BID chain, not arbitrary
 * book fragments. The program validates the market, all PDAs and sidecars
 * before computing a per-tick plan. No maker credit, epoch or trade is
 * produced by this instruction.
 */
export function preflightMultilevelBid(programId, {market, pages}, {
  requestedBase, minQuoteOut,
}) {
  required(programId, "programId");
  required(market, "market");
  if(!Array.isArray(pages)||pages.length<1||pages.length>2) {
    throw new RangeError("BID preflight requires one or two ordered page pairs");
  }
  const base=unsigned(requestedBase,64,"requestedBase");
  const quote=unsigned(minQuoteOut,64,"minQuoteOut");
  if(base===0n||quote===0n)throw new RangeError("BID preflight amounts must be positive");
  const keys=[{pubkey:market,isWritable:false,isSigner:false}];
  const keyId=(value)=>typeof value?.toBytes==="function"
    ? Buffer.from(value.toBytes()).toString("hex")
    : String(value);
  const seen=new Set([keyId(market)]);
  for(const [index,pair] of pages.entries()) {
    if(!pair||pair.index!==index)throw new RangeError("Missing or unordered BID page index");
    for(const [role,value] of [["page",pair.page],["ownerPage",pair.ownerPage]]) {
      required(value,role);
      const id=keyId(value);
      if(seen.has(id))throw new Error("Aliased BID preflight account");
      seen.add(id);
      keys.push({pubkey:value,isWritable:false,isSigner:false});
    }
  }
  return {
    programId,
    keys,
    data:Buffer.concat([
      Buffer.from([43,pages.length]),
      le(base,8,"requestedBase"),
      le(quote,8,"minQuoteOut"),
    ]),
  };
}

// New markets default to the integrated architecture. Explicit legacy
// initActiveMarket remains unchanged for existing account layouts.
export { initIntegratedMarket as initMarket, integratedMarketBytes,
  claimIntegratedSeat, placeIntegratedOrder, cancelIntegratedOrder,
  transferIntegratedCollateral, executeIntegratedTrade, claimIntegratedEpoch,
  claimIntegratedBatch, planIntegratedPayouts, openIntegratedRange, redeemIntegratedRange,
  swapIntegratedPassive, swapIntegratedMixed, planIntegratedMakerSetup } from "./integrated-market.mjs";
export { planIntegratedMarketSetup } from "./integrated-setup.mjs";
