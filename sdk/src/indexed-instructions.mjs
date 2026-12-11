// Opt-in layout 7/8 ABI. Does not change the default settlement adapter.
// Callers must authenticate market state and destinations before signing.
const key = value => {
  if (value == null || value === "") throw new TypeError("Missing indexed account");
  return value;
};
const id = value => typeof value?.toBytes === "function"
  ? Buffer.from(value.toBytes()).toString("hex")
  : value instanceof Uint8Array ? Buffer.from(value).toString("hex") : String(value);
function integer(value, max, name) {
  if (typeof value !== "bigint" && !Number.isSafeInteger(value)) {
    throw new TypeError(name + " must be an integer");
  }
  const n = BigInt(value);
  if (n < 0n || n > max) throw new RangeError(name + " out of range");
  return n;
}
const meta = (pubkey, isWritable = false, isSigner = false) =>
  ({pubkey: key(pubkey), isWritable, isSigner});

export function indexedBatchClaim(programId, accounts, claims) {
  if (!Array.isArray(claims) || claims.length < 1 || claims.length > 6) {
    throw new RangeError("Indexed batch requires one to six claims");
  }
  const keys = [
    meta(accounts.market, true), meta(accounts.baseMint), meta(accounts.quoteMint),
    meta(accounts.baseVault, true), meta(accounts.quoteVault, true),
    meta(accounts.vaultAuthority), meta(accounts.tokenProgram),
    meta(accounts.sponsor, true), meta(accounts.systemProgram),
  ];
  const shared = new Set(keys.map(k => id(k.pubkey)));
  if (shared.size !== keys.length) throw new Error("Aliased indexed shared accounts");
  const owners = new Set(claims.map(c => id(key(c.owner))));
  const destinations = new Set();
  const data = Buffer.alloc(2 + 19 * claims.length);
  data[0] = 59;
  data[1] = claims.length;
  for (const [i, c] of claims.entries()) {
    const owner = id(c.owner), destination = id(key(c.destination));
    if (shared.has(owner) || shared.has(destination) || owners.has(destination) ||
        destinations.has(destination)) throw new Error("Aliased indexed claim accounts");
    destinations.add(destination);
    const offset = 2 + i * 19;
    data[offset] = Number(integer(c.asset, 1n, "asset"));
    data.writeUInt16LE(Number(integer(c.index, 7n, "index")), offset + 1);
    const generation = integer(c.generation, (1n << 64n) - 1n, "generation");
    const epoch = integer(c.epoch, (1n << 64n) - 1n, "epoch");
    if (!generation || !epoch) throw new RangeError("Zero generation or epoch");
    data.writeBigUInt64LE(generation, offset + 3);
    data.writeBigUInt64LE(epoch, offset + 11);
    keys.push(meta(c.owner, false, true), meta(c.destination, true));
  }
  return {programId: key(programId), keys, data};
}

/** Native opcode 52. Both external token accounts must belong to the actor. */
export function indexedSerialClaim(programId, accounts, claim) {
  const keys = [
    meta(accounts.market, true), meta(claim.owner, false, true),
    meta(accounts.baseMint), meta(accounts.quoteMint),
    meta(accounts.baseVault, true), meta(accounts.quoteVault, true),
    meta(claim.baseDestination, true), meta(claim.quoteDestination, true),
    meta(accounts.vaultAuthority), meta(accounts.tokenProgram),
    meta(accounts.sponsor, true), meta(accounts.systemProgram),
  ];
  if (new Set(keys.map(k => id(k.pubkey))).size !== keys.length) {
    throw new Error("Aliased indexed serial accounts");
  }
  const data = Buffer.alloc(19);
  data[0] = 52;
  data.writeUInt16LE(Number(integer(claim.index, 7n, "index")), 1);
  const generation = integer(claim.generation, (1n << 64n) - 1n, "generation");
  const epoch = integer(claim.epoch, (1n << 64n) - 1n, "epoch");
  if (!generation || !epoch) throw new RangeError("Zero generation or epoch");
  data.writeBigUInt64LE(generation, 3);
  data.writeBigUInt64LE(epoch, 11);
  return {programId: key(programId), keys, data};
}

const U64 = (1n << 64n) - 1n;
function put(data, offset, bytes, value, name) {
  let n = integer(value, (1n << BigInt(bytes * 8)) - 1n, name);
  for (let i = 0; i < bytes; i++, n >>= 8n) data[offset+i] = Number(n & 255n);
}
function ordinary(programId, accounts, data) {
  const keys = [meta(accounts.market,true),meta(accounts.maker,false,true),
    meta(accounts.sponsor,true,true),meta(accounts.systemProgram)];
  const [market,maker,sponsor,system] = keys.map(k => id(k.pubkey));
  if (market === maker || market === sponsor || market === system ||
      maker === system || sponsor === system) throw new Error("Aliased indexed ordinary accounts");
  return {programId:key(programId),keys,data};
}
function seat(data, offset, args, generation = true) {
  put(data,offset,2,integer(args.index,7n,"index"),"index");
  if (generation) {
    const g = integer(args.generation,U64,"generation");
    if (!g) throw new RangeError("Zero generation");
    put(data,offset+2,8,g,"generation");
  }
}
export function indexedRegisterSeat(programId, accounts, args) {
  const data = Buffer.alloc(11);
  data[0] = 12;
  seat(data,1,args,false);
  put(data,3,8,args.growthCap,"growthCap");
  return ordinary(programId,accounts,data);
}
export function indexedPlaceOrder(programId, accounts, args) {
  if (!["ask","bid"].includes(args.side)) throw new RangeError("Invalid side");
  const data = Buffer.alloc(59);
  data[0] = args.side === "ask" ? 6 : 8;
  seat(data,1,args);
  put(data,11,8,args.baseQty,"baseQty");
  put(data,19,16,args.priceX64,"priceX64");
  put(data,35,16,args.sqrtPriceX64,"sqrtPriceX64");
  put(data,51,8,args.growthCap,"growthCap");
  return ordinary(programId,accounts,data);
}
export function indexedCancelOrder(programId, accounts, args) {
  if (!["ask","bid"].includes(args.side)) throw new RangeError("Invalid side");
  const data = Buffer.alloc(27);
  data[0] = args.side === "ask" ? 7 : 9;
  seat(data,1,args);
  put(data,11,8,args.sequence,"sequence");
  put(data,19,8,args.growthCap,"growthCap");
  return ordinary(programId,accounts,data);
}
export function indexedTransferCollateral(programId, accounts, args) {
  if (!["deposit","withdraw"].includes(args.direction)) throw new RangeError("Invalid direction");
  const keys = [meta(accounts.market,true),meta(accounts.maker,false,true),
    meta(accounts.baseMint),meta(accounts.quoteMint),meta(accounts.baseVault,true),
    meta(accounts.quoteVault,true),meta(accounts.external,true),
    meta(accounts.vaultAuthority),meta(accounts.tokenProgram)];
  if (new Set(keys.map(k=>id(k.pubkey))).size !== keys.length) {
    throw new Error("Aliased indexed collateral accounts");
  }
  const data = Buffer.alloc(20);
  data[0] = args.direction === "deposit" ? 13 : 14;
  data[1] = Number(integer(args.asset,1n,"asset"));
  seat(data,2,args);
  put(data,12,8,args.amount,"amount");
  return {programId:key(programId),keys,data};
}

export function indexedInitializeMarket(programId, accounts, args) {
  if (![7,8].includes(args.layout)) throw new RangeError("Explicit indexed layout required");
  const count = integer(args.capacity,8n,"capacity");
  if (!count) throw new RangeError("Zero capacity");
  const keys = [meta(accounts.market,true,true),meta(accounts.baseMint),
    meta(accounts.quoteMint),meta(accounts.baseVault),meta(accounts.quoteVault),
    meta(accounts.vaultAuthority),meta(accounts.tokenProgram),meta(accounts.sponsor,true,true)];
  if (new Set(keys.map(k=>id(k.pubkey))).size !== keys.length) {
    throw new Error("Aliased indexed initialization accounts");
  }
  const data = Buffer.alloc(19);
  data[0]=47; data[1]=args.layout; data[2]=Number(count);
  put(data,3,16,args.sqrtPriceX64,"sqrtPriceX64");
  return {programId:key(programId),keys,data};
}
export function indexedExecuteActive(programId, accounts, args) {
  if (!["buy","sell"].includes(args.side)) throw new RangeError("Invalid side");
  const keys = [meta(accounts.market,true),meta(accounts.taker,false,true),
    meta(accounts.baseMint),meta(accounts.quoteMint),meta(accounts.baseVault,true),
    meta(accounts.quoteVault,true),meta(accounts.takerBase,true),meta(accounts.takerQuote,true),
    meta(accounts.vaultAuthority),meta(accounts.tokenProgram),meta(accounts.sponsor,true,true),
    meta(accounts.systemProgram)];
  if (new Set(keys.map(k=>id(k.pubkey))).size !== keys.length) {
    throw new Error("Aliased indexed execution accounts");
  }
  const data = Buffer.alloc(25);
  data[0]=args.side==="buy"?50:51;
  put(data,1,8,args.baseQty,"baseQty");
  put(data,9,8,args.quoteLimit,"quoteLimit");
  put(data,17,8,args.growthCap,"growthCap");
  return {programId:key(programId),keys,data};
}
