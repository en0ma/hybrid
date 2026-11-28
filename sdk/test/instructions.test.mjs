import test from "node:test";
import assert from "node:assert/strict";
import {
  cancelOrder, closePassivePosition, initActiveMarket, initMakerBalance, initPassivePool,
  openPassivePosition, placeOrder, preflightMultilevelBid, swap, transferMakerCollateral, unsigned,
} from "../src/instructions.mjs";

const id = "hybrid-program";
function accounts(roles) {
  return Object.fromEntries(roles.map((role) => [role, `test-${role}`]));
}
const order = accounts(["market","page","ownerPage","maker","makerBalance"]);
const trade = {
  ...accounts(["market","custody","page","ownerPage","taker","takerBase","takerQuote",
    "baseVault","quoteVault","vaultAuthority","tokenProgram"]),
  makerBalances: ["maker-a","maker-b"],
};

test("maker place/cancel encode exact page-zero alpha ABI", () => {
  for (const [side, placeOp, cancelOp] of [["ask",6,7],["bid",8,9]]) {
    const place = placeOrder(id, order, {
      side, priceX64: 1n << 64n, sqrtPriceX64: 1n << 64n, baseQty: 42n,
    });
    assert.equal(place.programId, id);
    assert.equal(place.data.length, 41);
    assert.equal(place.data[0], placeOp);
    assert.equal(place.data.readBigUInt64LE(33), 42n);
    assert.equal(place.data.readBigUInt64LE(25), 1n);
    assert.deepEqual(place.keys.map(k => k.pubkey), [
      "test-market","test-page","test-ownerPage","test-makerBalance","test-maker",
    ]);
    assert.equal(place.keys[3].isWritable, true);
    assert.equal(place.keys[4].isSigner, true);
    const cancel = cancelOrder(id, order, { side, sequence: 65537n });
    assert.equal(cancel.data.length, 9);
    assert.equal(cancel.data[0], cancelOp);
    assert.equal(cancel.data.readBigUInt64LE(1), 65537n);
  }
});

test("all four swap modes use their distinct account ordering and limits", () => {
  for (const [side,mode,op] of [
    ["buy","exact-in",15],["buy","exact-out",16],
    ["sell","exact-in",17],["sell","exact-out",18],
  ]) {
    const ix = swap(id, trade, { side, mode, amount: 5n, limit: 7n });
    assert.equal(ix.data.length, 17);
    assert.equal(ix.data[0], op);
    assert.equal(ix.data.readBigUInt64LE(1), 5n);
    assert.equal(ix.data.readBigUInt64LE(9), 7n);
    assert.equal(ix.keys.length, 13);
    assert.equal(ix.keys[5].pubkey, side === "buy" ? "test-takerQuote" : "test-takerBase");
    assert.equal(ix.keys[7].pubkey, side === "buy" ? "test-quoteVault" : "test-baseVault");
    assert.equal(ix.keys[11].pubkey, "maker-a");
    assert.equal(ix.keys[12].pubkey, "maker-b");
    assert.equal(ix.keys[4].isSigner, true);
    assert.equal(ix.keys[10].isWritable, false);
  }
});

test("maker collateral transfers use exact ten-byte layout", () => {
  for (const [direction, op] of [["deposit",13],["withdraw",14]]) {
    const a = accounts(["market","custody","makerBalance","maker","source","vault",
      "destination","mint","vaultAuthority","tokenProgram"]);
    const ix = transferMakerCollateral(id, a, { direction, asset:"quote", amount: 9n });
    assert.equal(ix.data.length, 10);
    assert.equal(ix.data[0], op);
    assert.equal(ix.data[1], 1);
    assert.equal(ix.data.readBigUInt64LE(2), 9n);
    assert.equal(ix.keys.length, direction === "deposit" ? 8 : 9);
  }
});

test("passive position encodes all 73 bytes and authenticated close", () => {
  const a = accounts(["market","custody","pool","position","owner","baseSource",
    "quoteSource","baseVault","quoteVault","baseMint","quoteMint","tokenProgram",
    "systemProgram","payer","baseDestination","quoteDestination","vaultAuthority"]);
  a.aggregateGuard = {pool:a.pool,reserve:"lazy-reserve",baseVault:a.baseVault,quoteVault:a.quoteVault};
  const open = openPassivePosition(id,a, {
    nonce: 9n, lowerSqrtPriceX64: 1n << 63n, upperSqrtPriceX64: 1n << 65n,
    liquidity: 100n, baseDeposit: 12n, quoteDeposit: 13n,
  });
  assert.equal(open.data.length,73);
  assert.equal(open.data[0],20);
  assert.equal(open.data.readBigUInt64LE(1),9n);
  assert.equal(open.data.readBigUInt64LE(41),100n);
  assert.equal(open.data.readBigUInt64LE(57),12n);
  assert.equal(open.data.readBigUInt64LE(65),13n);
  assert.equal(open.keys[4].isSigner,true);
  const close = closePassivePosition(id,a,{nonce:9n});
  assert.equal(close.data.length,9);
  assert.equal(close.data[0],21);
  assert.equal(close.keys[4].isSigner,true);
  assert.equal(close.keys[4].isWritable,true);
  assert.equal(close.keys[12].pubkey,"test-tokenProgram");
  assert.equal(initPassivePool(id,a).data[0],19);
  assert.equal(initPassivePool(id,a).keys[0].isWritable,true);
  const tail=Object.values(a.aggregateGuard);
  assert.deepEqual(open.keys.slice(-4).map(k=>k.pubkey),tail);
  assert.deepEqual(close.keys.slice(-4).map(k=>k.pubkey),tail);
  assert.ok(close.keys.slice(-4).every(k=>!k.isWritable&&!k.isSigner));
  const partial=closePassivePosition(id,a,{nonce:9n,expectedRevision:2n,burnLiquidity:3n});
  assert.equal(partial.data.length,33);
  assert.equal(partial.data.readBigUInt64LE(9),2n);
  assert.equal(partial.data.readBigUInt64LE(17),3n);
  assert.throws(()=>closePassivePosition(id,{...a,aggregateGuard:undefined},{nonce:9n}),/guard required/);
  assert.throws(()=>closePassivePosition(id,a,{nonce:9n,expectedRevision:2n}),/requires revision/);
  assert.equal(initMakerBalance(id,{...a, maker:"maker", makerBalance:"balance",payer:"payer"}).data[0],12);
});

test("reject imprecise numbers, overflow, missing accounts and invalid fan-out", () => {
  assert.throws(()=> unsigned(2 ** 64,64,"value"),TypeError);
  assert.throws(()=> unsigned(-1n,64,"value"),RangeError);
  assert.throws(()=> unsigned(1n << 64n,64,"value"),RangeError);
  assert.throws(()=> unsigned(1n << 128n,128,"value"),RangeError);
  assert.throws(()=> placeOrder(id,order,{side:"ask",priceX64:1n,sqrtPriceX64:1n,baseQty:-1n}),RangeError);
  assert.throws(()=> cancelOrder(id,order,{side:"other",sequence:1n}),RangeError);
  assert.throws(()=> swap(id,{...trade,makerBalances:Array(9).fill("maker")},{
    side:"buy",mode:"exact-in",amount:1n,limit:1n,
  }),RangeError);
  assert.throws(()=> swap(id,{...trade,taker:undefined},{
    side:"buy",mode:"exact-in",amount:1n,limit:1n,
  }),TypeError);
});

test("opcode 43 encodes exact read-only two-page BID preflight ABI",()=>{
  const book={market:"market",pages:[
    {index:0,page:"bid-page-0",ownerPage:"owners-0"},
    {index:1,page:"bid-page-1",ownerPage:"owners-1"},
  ]};
  const ix=preflightMultilevelBid(id,book,{requestedBase:350n,minQuoteOut:325n});
  assert.equal(ix.programId,id);
  assert.equal(ix.data.length,18);
  assert.deepEqual([...ix.data.subarray(0,2)],[43,2]);
  assert.equal(ix.data.readBigUInt64LE(2),350n);
  assert.equal(ix.data.readBigUInt64LE(10),325n);
  assert.deepEqual(ix.keys.map(k=>k.pubkey),[
    "market","bid-page-0","owners-0","bid-page-1","owners-1",
  ]);
  assert.ok(ix.keys.every(k=>!k.isWritable&&!k.isSigner));
});

test("opcode 43 refuses incomplete, aliased or out-of-order BID page accounts",()=>{
  const valid=[
    {index:0,page:"page-0",ownerPage:"owners-0"},
    {index:1,page:"page-1",ownerPage:"owners-1"},
  ];
  const make=pages=>preflightMultilevelBid(id,{market:"market",pages},{
    requestedBase:100n,minQuoteOut:50n,
  });
  assert.throws(()=>make([]),/one or two/);
  assert.throws(()=>make([...valid,valid[1]]),/one or two/);
  assert.throws(()=>make([valid[1]]),/unordered/);
  assert.throws(()=>make([{index:0,page:"market",ownerPage:"owners-0"}]),/Aliased/);
  assert.throws(()=>make([{index:0,page:"page-0",ownerPage:"page-0"}]),/Aliased/);
  assert.throws(()=>make([{index:0,page:"page-0"}]),/Missing/);
  assert.throws(()=>preflightMultilevelBid(id,{market:"market",pages:valid},{
    requestedBase:0n,minQuoteOut:1n,
  }),/positive/);
  assert.throws(()=>preflightMultilevelBid(id,{market:"market",pages:valid},{
    requestedBase:1n,minQuoteOut:(1n<<64n),
  }),/outside u64/);
});

test("aggregate guard preserves inner account order and fails closed on missing or mismatched guard",()=>{
  const guard={pool:"pool",reserve:"reserve",baseVault:trade.baseVault,quoteVault:trade.quoteVault};
  const request={side:"buy",mode:"exact-in",amount:5n,limit:7n};
  const legacy=swap(id,trade,request);
  const ix=swap(id,{...trade,marketFlags:3,aggregateGuard:guard},request);
  assert.deepEqual(ix.keys.slice(0,-4),legacy.keys);
  assert.deepEqual(ix.keys.slice(-4).map(k=>k.pubkey),Object.values(guard));
  assert.throws(()=>swap(id,{...trade,marketFlags:3},request),/guard required/);
  assert.throws(()=>swap(id,{...trade,marketFlags:1,aggregateGuard:guard},request),/unguarded/);
  assert.throws(()=>swap(id,{...trade,aggregateGuard:{...guard,baseVault:"forged"}},request),/mismatch/);
  const a={...accounts(["market","custody","makerBalance","maker","source","destination","mint","vaultAuthority","tokenProgram"]),
    vault:guard.quoteVault,marketFlags:3,aggregateGuard:guard};
  for(const direction of ["deposit","withdraw"]){
    const transfer=transferMakerCollateral(id,a,{direction,asset:"quote",amount:9n});
    assert.deepEqual(transfer.keys.slice(-4).map(k=>k.pubkey),Object.values(guard));
  }
  assert.throws(()=>transferMakerCollateral(id,{...a,vault:"wrong"},{direction:"deposit",asset:"quote",amount:9n}),/vault mismatch/);
});

test("opcode 47 uses the exact signed market and custody/head account ABI", () => {
  const roles = [
    "market", "custody", "payer", "baseMint", "quoteMint", "baseVault", "quoteVault",
    "systemProgram", "tokenProgram", "askPage", "askOwnerPage", "bidPage", "bidOwnerPage",
  ];
  const a = accounts(roles);
  const ix = initActiveMarket(id, a, {baseDecimals:6, quoteDecimals:9});
  assert.equal(ix.programId, id);
  assert.deepEqual([...ix.data], [47,6,9]);
  assert.deepEqual(ix.keys.map(k => k.pubkey), roles.map(role => a[role]));
  assert.deepEqual(ix.keys.map(k => k.isSigner),
    roles.map(role => ["market","payer"].includes(role)));
  assert.deepEqual(ix.keys.map(k => k.isWritable),
    roles.map(role => ["market","custody","payer","askPage","askOwnerPage","bidPage","bidOwnerPage"].includes(role)));
  for (const role of roles) {
    assert.throws(() => initActiveMarket(id, {...a,[role]:undefined},
      {baseDecimals:6,quoteDecimals:9}), /Missing account/);
  }
  for (const role of roles.slice(1)) {
    assert.throws(() => initActiveMarket(id, {...a,[role]:a.market},
      {baseDecimals:6,quoteDecimals:9}), /Aliased/);
  }
  for (const invalid of [-1,256,1.5,NaN,Infinity,"6",6n,undefined]) {
    assert.throws(() => initActiveMarket(id,a,{baseDecimals:invalid,quoteDecimals:6}), RangeError);
    assert.throws(() => initActiveMarket(id,a,{baseDecimals:6,quoteDecimals:invalid}), RangeError);
  }
  assert.deepEqual([...initActiveMarket(id,a,{baseDecimals:0,quoteDecimals:255}).data], [47,0,255]);
  const key = new Uint8Array(32).fill(7);
  assert.throws(() => initActiveMarket(id,{...a,market:key,payer:{toBytes:()=>key}},
    {baseDecimals:6,quoteDecimals:6}), /Aliased/);
});
