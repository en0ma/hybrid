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

import {indexedRegisterSeat,indexedPlaceOrder,indexedCancelOrder,indexedTransferCollateral,
  indexedInitializeMarket,indexedExecuteActive} from "./indexed-instructions.mjs";

test("indexed maker and execution builders match native ABI", () => {
  const a = {...accounts,maker:"maker",external:"external",taker:"taker",
    takerBase:"takerBase",takerQuote:"takerQuote"};
  const args = {index:2,generation:3n,growthCap:4n,baseQty:5n,
    priceX64:6n,sqrtPriceX64:7n,sequence:8n,side:"ask"};
  const register = indexedRegisterSeat("program",a,args);
  assert.equal(register.data.toString("hex"),"0c02000400000000000000");
  assert.deepEqual(register.keys.map(k=>k.isSigner),[false,true,true,false]);
  const order = indexedPlaceOrder("program",a,args);
  assert.equal(order.data.length,59);
  assert.equal(order.data[0],6);
  assert.equal(order.data.readBigUInt64LE(3),3n);
  assert.equal(order.data.readBigUInt64LE(11),5n);
  assert.equal(order.data.readBigUInt64LE(19),6n);
  assert.equal(order.data.readBigUInt64LE(35),7n);
  assert.equal(order.data.readBigUInt64LE(51),4n);
  assert.equal(indexedPlaceOrder("program",a,{...args,side:"bid"}).data[0],8);
  assert.equal(indexedCancelOrder("program",a,args).data.toString("hex"),
    "070200030000000000000008000000000000000400000000000000");
  const deposit = indexedTransferCollateral("program",a,{...args,direction:"deposit",asset:1,amount:9n});
  assert.equal(deposit.data.toString("hex"),"0d01020003000000000000000900000000000000");
  assert.equal(indexedTransferCollateral("program",a,{...args,direction:"withdraw",asset:0,amount:9n}).data[0],14);
  const init = indexedInitializeMarket("program",a,{layout:8,capacity:8,sqrtPriceX64:1n<<64n});
  assert.equal(init.data.toString("hex"),"2f080800000000000000000100000000000000");
  assert.deepEqual(init.keys.map(k=>k.isSigner),[true,false,false,false,false,false,false,true]);
  const execute = indexedExecuteActive("program",a,{side:"buy",baseQty:5n,quoteLimit:6n,growthCap:4n});
  assert.equal(execute.data.toString("hex"),"32050000000000000006000000000000000400000000000000");
  assert.equal(indexedExecuteActive("program",a,{side:"sell",baseQty:5n,quoteLimit:6n,growthCap:4n}).data[0],51);
  assert.throws(()=>indexedInitializeMarket("program",a,{layout:6,capacity:8,sqrtPriceX64:1n}));
  assert.throws(()=>indexedPlaceOrder("program",a,{...args,priceX64:1n<<128n}));
  assert.throws(()=>indexedRegisterSeat("program",{...a,maker:a.market},args));
});
