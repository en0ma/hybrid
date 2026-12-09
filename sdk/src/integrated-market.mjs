// Default new-market layout. Existing legacy initActiveMarket and all
// legacy account builders remain available for already funded markets.
export const INTEGRATED_LAYOUT = 6;
export const INTEGRATED_MAX_SEATS = 8;

function integer(v, max, name, min = 0n) {
  if (typeof v !== "bigint" && !Number.isSafeInteger(v)) throw new TypeError(name);
  const n = BigInt(v);
  if (n < min || n > max) throw new RangeError(name);
  return n;
}
function le(v, bytes, name, min = 0n) {
  let n = integer(v, (1n << BigInt(bytes * 8)) - 1n, name, min);
  const out = Buffer.alloc(bytes);
  for (let i = 0; i < bytes; i++) { out[i] = Number(n & 255n); n >>= 8n; }
  return out;
}
const b = (...xs) => Buffer.from(xs);
const asset = x => Number(integer(x, 1n, "asset"));
const seat = x => le(integer(x, 7n, "index"), 2, "index");
const gen = x => le(x, 8, "generation", 1n);
const amt = x => le(x, 8, "amount", 1n);
const q64 = x => le(x, 16, "Q64", 1n);
function side(s) {
  if (s !== "ask" && s !== "bid") throw new RangeError("side");
  return s === "bid" ? 1 : 0;
}
function id(x) {
  if (typeof x?.toBytes === "function") return Buffer.from(x.toBytes()).toString("hex");
  if (x instanceof Uint8Array) return Buffer.from(x).toString("hex");
  if (typeof x === "string" && x.length) return x;
  throw new TypeError("Missing public key");
}
function ix(programId, accounts, roles, parts) {
  id(programId);
  const keys = roles.map(([role, flags]) => {
    const pubkey = accounts[role]; id(pubkey);
    return { pubkey, isSigner: flags.includes("s"), isWritable: flags.includes("w") };
  });
  if (new Set(keys.map(k => id(k.pubkey))).size !== keys.length) throw new Error("Aliased account");
  return { programId, keys, data: Buffer.concat(parts) };
}
const M = ["market", "w"], S = ["maker", "s"];
const A = ["vaultAuthority", ""], T = ["tokenProgram", ""];
const B = ["baseVault", "w"], Q = ["quoteVault", "w"];
const mk = [M, S];
export function integratedMarketBytes(seats = INTEGRATED_MAX_SEATS) {
  const n = Number(integer(seats, 8n, "seats", 1n));
  return 320 + n * (72 + 4 * 48) + n * 16 + 4 * (64 + n * 80) + 16 + n * 80;
}
export function initIntegratedMarket(programId, accounts, { seats = INTEGRATED_MAX_SEATS, sqrtPriceX64 = 1n << 64n } = {}) {
  integratedMarketBytes(seats);
  return ix(programId, accounts, [["market", "ws"], ["baseMint", ""], ["quoteMint", ""], ["baseVault", ""], ["quoteVault", ""], A, T],
    [b(47, 6, Number(seats)), q64(sqrtPriceX64)]);
}
export function claimIntegratedSeat(programId, accounts, { index }) {
  return ix(programId, accounts, mk, [b(12), seat(index)]);
}
export function placeIntegratedOrder(programId, accounts, { side: orderSide, index, generation, baseQty, priceX64, sqrtPriceX64 }) {
  return ix(programId, accounts, mk, [b(6 + side(orderSide) * 2), seat(index), gen(generation), amt(baseQty), q64(priceX64), q64(sqrtPriceX64)]);
}
export function cancelIntegratedOrder(programId, accounts, { side: orderSide, index, generation, sequence }) {
  return ix(programId, accounts, mk, [b(7 + side(orderSide) * 2), seat(index), gen(generation), amt(sequence)]);
}
export function transferIntegratedCollateral(programId, accounts, { direction, asset: a, index, generation, amount }) {
  if (direction !== "deposit" && direction !== "withdraw") throw new RangeError("direction");
  const n = asset(a), deposit = direction === "deposit";
  const roles = [M, S, ["baseVault", n === 0 ? "w" : ""], ["quoteVault", n === 1 ? "w" : ""], ["wallet", "w"]];
  if (deposit) roles.push(["mint", ""]);
  return ix(programId, accounts, [...roles, A, T], [b(deposit ? 13 : 14, n), amt(amount), seat(index), gen(generation)]);
}
export function executeIntegratedTrade(programId, accounts, { side: orderSide, fill, limit }) {
  return ix(programId, accounts, [M, ["taker", "s"], B, Q, ["takerBase", "w"], ["takerQuote", "w"], A, T],
    [b(50 + side(orderSide)), amt(fill), le(limit, 8, "limit")]);
}
export function claimIntegratedEpoch(programId, accounts, { asset: a, epoch, index, generation }) {
  const n = asset(a);
  return ix(programId, accounts, [M, S, ["baseVault", n === 0 ? "w" : ""], ["quoteVault", n === 1 ? "w" : ""], ["wallet", "w"], A, T],
    [b(52, n), amt(epoch), seat(index), gen(generation)]);
}
export function claimIntegratedBatch(programId, accounts, claims) {
  if (!Array.isArray(claims) || claims.length < 1 || claims.length > 6) throw new RangeError("batch size");
  const roles = [M, B, Q, A, T], all = {...accounts};
  const rows = claims.map((c, i) => {
    all["maker" + i] = c.maker; all["wallet" + i] = c.wallet;
    roles.push(["maker" + i, "s"], ["wallet" + i, "w"]);
    return [b(asset(c.asset)), amt(c.epoch), seat(c.index), gen(c.generation)];
  });
  return ix(programId, all, roles, [b(59, claims.length), ...rows.flat()]);
}
// Use a single claim for one maker and signed groups of up to six for
// larger rosters; every maker remains a required signer.
export function planIntegratedPayouts(programId, accounts, claims) {
  if (!Array.isArray(claims) || claims.length === 0) throw new RangeError("claims");
  if (new Set(claims.map(c => id(c.maker))).size !== claims.length) throw new Error("Duplicate maker");
  return Array.from({length: Math.ceil(claims.length / 6)}, (_, i) => {
    const group = claims.slice(i * 6, i * 6 + 6);
    return group.length === 1
      ? claimIntegratedEpoch(programId, {...accounts, maker: group[0].maker, wallet: group[0].wallet}, group[0])
      : claimIntegratedBatch(programId, accounts, group);
  });
}

export function openIntegratedRange(programId, accounts, { index, generation, lowerSqrtPriceX64, upperSqrtPriceX64, liquidity }) {
  const lower = integer(lowerSqrtPriceX64, (1n << 128n) - 1n, "lower", 1n);
  const upper = integer(upperSqrtPriceX64, (1n << 128n) - 1n, "upper", 1n);
  if (lower >= upper) throw new RangeError("range");
  return ix(programId, accounts, [M, S, ["baseVault", ""], ["quoteVault", ""], A],
    [b(53), seat(index), gen(generation), q64(lower), q64(upper), q64(liquidity)]);
}
export function redeemIntegratedRange(programId, accounts, { index, generation }) {
  return ix(programId, accounts, [M, S, ["baseVault", ""], ["quoteVault", ""], A], [b(54), seat(index), gen(generation)]);
}
const swapRoles = [M, ["taker", "s"], B, Q, ["takerBase", "w"], ["takerQuote", "w"], A, T];
function direction(value) {
  if (value !== "buy" && value !== "sell") throw new RangeError("direction");
  return value === "sell" ? 1 : 0;
}
export function swapIntegratedPassive(programId, accounts, { direction: d, grossInput, minOutput }) {
  return ix(programId, accounts, swapRoles, [b(55 + direction(d)), amt(grossInput), le(minOutput, 8, "minOutput")]);
}
export function swapIntegratedMixed(programId, accounts, { direction: d, grossInput, minOutput, legs }) {
  if (!Array.isArray(legs) || legs.length < 2 || legs.length > 4) throw new RangeError("legs");
  if (!legs.some(l=>l.kind==="active") || !legs.some(l=>l.kind==="passive")) throw new RangeError("mixed legs");
  const rows=legs.map(l=>{
    if (l.kind==="active") return [b(0), amt(l.base)];
    if (l.kind==="passive") return [b(1), amt(l.gross)];
    throw new RangeError("leg kind");
  });
  return ix(programId, accounts, swapRoles, [b(57 + direction(d), legs.length), amt(grossInput), le(minOutput,8,"minOutput"), ...rows.flat()]);
}

// Default first-order workflow for a previously unregistered layout-6
// seat. Register, deposit and place in ONE atomic transaction. Generation 1
// is the initial generation; do not use this for existing/recycled seats.
// The caller must authenticate mint/vault keys, choose collateral and sign.
export function planIntegratedMakerSetup(programId, accounts, {
  side: orderSide, index, depositAmount, baseQty, priceX64, sqrtPriceX64,
}) {
  const n = side(orderSide);
  const mint = n === 0 ? accounts.baseMint : accounts.quoteMint;
  const makerAccounts = { ...accounts, mint };
  const order = { side: orderSide, index, generation: 1n, baseQty, priceX64, sqrtPriceX64 };
  // For an ask, base collateral cannot be below the order quantity.
  // Bid collateral (including protocol rounding/fees) is enforced on chain.
  if (n === 0 && integer(depositAmount, (1n << 64n) - 1n, "depositAmount", 1n)
      < integer(baseQty, (1n << 64n) - 1n, "baseQty", 1n))
    throw new RangeError("Insufficient ask collateral");
  return { requiredSigners: [accounts.maker], instructions: [
    claimIntegratedSeat(programId, accounts, { index }),
    transferIntegratedCollateral(programId, makerAccounts, {
      direction: "deposit", asset: n, index, generation: 1n, amount: depositAmount,
    }),
    placeIntegratedOrder(programId, accounts, order),
  ] };
}
