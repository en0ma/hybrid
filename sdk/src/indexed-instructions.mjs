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
