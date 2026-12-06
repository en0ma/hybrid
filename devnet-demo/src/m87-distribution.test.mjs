import test from "node:test";
import assert from "node:assert/strict";
import {compareObservations,aggregate} from "./m87-distribution.mjs";
const side=(cu=100)=>({settlementCU:cu,lifecycleCU:200,incurredCU:200,lifecyclePacketBytes:500,maxPacketBytes:300,lifecycleFees:10000,rentLamports:1000,footprintBytes:100,failedCU:0});
const pair=(trial,h=side(90),m=side())=>({trial,hybrid:h,manifest:m});
test("20 paired observations: inclusive target, p95 and complete parity",()=>{
 const r=compareObservations(Array.from({length:20},(_,i)=>pair(i)),20);
 assert.equal(r.measuredGatesPass,true);assert.equal(r.pairedSettlementRatios.median,.9);
});
test("retains a resource regression even when settlement wins",()=>{
 const r=compareObservations([pair(0),pair(1,{...side(90),rentLamports:1001})],2);
 assert.equal(r.gates.targetTenPercent,true);assert.equal(r.measuredGatesPass,false);
});
test("below 10 percent target does not qualify",()=>{
 assert.equal(compareObservations([pair(0,side(99)),pair(1,side(99))],2).measuredGatesPass,false);
});
test("rejects duplicate trials, bad metrics and incomplete evidence",()=>{
 assert.throws(()=>compareObservations([pair(0),pair(0)],2),/Incomplete/);
 assert.throws(()=>compareObservations([pair(0),pair(1,side(-1))],2),/Invalid/);
 assert.throws(()=>aggregate([],{head:"a".repeat(40),run:"1",n:20,budget:786432}),/Invalid/);
});
