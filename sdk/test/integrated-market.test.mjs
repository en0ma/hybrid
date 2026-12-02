import test from "node:test";
import assert from "node:assert/strict";
import { initMarket, initActiveMarket, integratedMarketBytes, claimIntegratedSeat,
  placeIntegratedOrder, transferIntegratedCollateral, executeIntegratedTrade,
  claimIntegratedEpoch, claimIntegratedBatch, planIntegratedPayouts } from "../src/instructions.mjs";
const a = Object.fromEntries(["market","baseMint","quoteMint","baseVault","quoteVault","vaultAuthority","tokenProgram","maker","wallet","mint","taker","takerBase","takerQuote"].map(k=>[k,k]));
test("default initializer uses signed integrated layout 6 without changing legacy builder", ()=>{
  const ix=initMarket("program",a,{seats:8});
  assert.equal(ix.data.length,19);
  assert.deepEqual([...ix.data.subarray(0,3)],[47,6,8]);
  assert.equal(ix.data.readBigUInt64LE(11),1n);
  assert.deepEqual(ix.keys[0],{pubkey:"market",isSigner:true,isWritable:true});
  assert.equal(integratedMarketBytes(1),1272);
  assert.equal(integratedMarketBytes(8),6032);
  assert.equal(typeof initActiveMarket,"function");
  assert.throws(()=>initMarket("program",a,{seats:9}));
});
test("default signed operation wire shapes and batch bounds",()=>{
  assert.deepEqual([...claimIntegratedSeat("program",a,{index:7}).data],[12,7,0]);
  const order=placeIntegratedOrder("program",a,{side:"bid",index:7,generation:1,baseQty:2,priceX64:1n<<64n,sqrtPriceX64:1n<<64n});
  assert.equal(order.data.length,51);assert.equal(order.data[0],8);
  const deposit=transferIntegratedCollateral("program",a,{direction:"deposit",asset:0,index:0,generation:1,amount:2});
  assert.equal(deposit.data.length,20);assert.equal(deposit.keys.length,8);
  const trade=executeIntegratedTrade("program",a,{side:"ask",fill:2,limit:3});
  assert.equal(trade.data.length,17);assert.equal(trade.keys.length,8);
  const claim={asset:1,epoch:1,index:0,generation:1,maker:"m0",wallet:"w0"};
  assert.equal(claimIntegratedEpoch("program",a,claim).data[0],52);
  const claims=Array.from({length:8},(_,i)=>({...claim,index:i,maker:"m"+i,wallet:"w"+i}));
  const plan=planIntegratedPayouts("program",a,claims);
  assert.deepEqual(plan.map(x=>[x.data[0],x.data[1],x.keys.length]),[[59,6,17],[59,2,9]]);
  assert.equal(plan[0].data.length,116);
  assert.equal(plan[0].keys.filter(k=>k.isSigner).length,6);
  assert.throws(()=>claimIntegratedBatch("program",a,claims));
  assert.throws(()=>claimIntegratedBatch("program",a,[claim,claim]));
  assert.equal(planIntegratedPayouts("program",a,[claim])[0].data[0],52);
});
