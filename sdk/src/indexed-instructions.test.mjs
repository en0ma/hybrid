import test from "node:test";
import assert from "node:assert/strict";
import {indexedBatchClaim, indexedSerialClaim} from "./indexed-instructions.mjs";

const accounts = Object.fromEntries([
  "market", "baseMint", "quoteMint", "baseVault", "quoteVault",
  "vaultAuthority", "tokenProgram", "sponsor", "systemProgram",
].map(k => [k, k]));
const claim = {owner:"maker", destination:"destination", asset:1,
  index:7, generation:2n, epoch:3n};

test("indexed batch matches native opcode 59 ABI", () => {
  const ix = indexedBatchClaim("program", accounts, [claim]);
  assert.equal(ix.programId, "program");
  assert.equal(ix.data.toString("hex"),
    "3b0101070002000000000000000300000000000000");
  assert.deepEqual(ix.keys.map(k => k.pubkey),
    [...Object.values(accounts), "maker", "destination"]);
  assert.deepEqual(ix.keys.map(k => k.isSigner),
    [false,false,false,false,false,false,false,false,false,true,false]);
  assert.deepEqual(ix.keys.map(k => k.isWritable),
    [true,false,false,true,true,false,false,true,false,false,true]);
});

test("indexed batch rejects invalid claims and account aliases", () => {
  for (const patch of [{index:8},{asset:2},{generation:0},{epoch:0},
    {epoch:1n<<64n},{index:1.5},{owner:"market"},{destination:"maker"}]) {
    assert.throws(() => indexedBatchClaim("program", accounts, [{...claim,...patch}]));
  }
  assert.throws(() => indexedBatchClaim("program", accounts, []));
  assert.throws(() => indexedBatchClaim("program", accounts, Array(7).fill(claim)));
  assert.throws(() => indexedBatchClaim("program", accounts, [claim,claim]));
  assert.throws(() => indexedBatchClaim("program",
    {...accounts, quoteVault:accounts.baseVault}, [claim]));
  const ix = indexedBatchClaim("program", accounts,
    [claim,{...claim,destination:"second",epoch:4n}]);
  assert.equal(ix.data.length,40);
  assert.equal(ix.keys.length,13);
});

test("indexed serial matches native opcode 52 ABI", () => {
  const serial = {...claim, baseDestination:"externalBase", quoteDestination:"externalQuote"};
  const ix = indexedSerialClaim("program", accounts, serial);
  assert.equal(ix.data.toString("hex"), "34070002000000000000000300000000000000");
  assert.deepEqual(ix.keys.map(k => k.pubkey), [
    "market","maker","baseMint","quoteMint","baseVault","quoteVault",
    "externalBase","externalQuote","vaultAuthority","tokenProgram","sponsor","systemProgram",
  ]);
  assert.deepEqual(ix.keys.map(k => k.isSigner),
    [false,true,false,false,false,false,false,false,false,false,false,false]);
  assert.deepEqual(ix.keys.map(k => k.isWritable),
    [true,false,false,false,true,true,true,true,false,false,true,false]);
  for (const patch of [{index:8},{generation:0},{epoch:0},
    {epoch:1n<<64n},{baseDestination:"market"},{quoteDestination:"externalBase"},
    {owner:"sponsor"},{baseDestination:undefined}]) {
    assert.throws(() => indexedSerialClaim("program", accounts, {...serial,...patch}));
  }
});
