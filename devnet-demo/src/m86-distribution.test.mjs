import test from "node:test";
import assert from "node:assert/strict";
import {distribution,compareTrialMetrics,aggregateOfflineTrials} from "./m86-distribution.mjs";
test("twenty observations use median, nearest-rank p95 and order statistic interval",()=>{
 assert.deepEqual(distribution(Array.from({length:20},(_,i)=>20-i)),
  {min:1,median:10.5,p95:19,max:20,medianOrderStatisticInterval:[6,15]});
 assert.throws(()=>distribution([1,2]),/twenty/);
 assert.throws(()=>distribution(Array(20).fill(Infinity)),/finite/);
});
const side=(n)=>({settlementCU:n,successfulLifecycleCU:n+20,incurredCU:n+20,incurredPacketBytes:n+10,
 incurredFeeLamports:5000,finalLamports:1000,failedCU:0});
const pairs=()=>Array.from({length:20},()=>({hybrid:side(90),manifest:side(100)}));
test("all trial resource parity and strict median win; target reported separately",()=>{
 const p=pairs();assert.equal(compareTrialMetrics(p).measuredGatesPass,true);
 p[0].hybrid.finalLamports=1001;
 assert.equal(compareTrialMetrics(p).measuredGatesPass,false);
 const q=Array.from({length:20},()=>({hybrid:side(100),manifest:side(100)}));
 assert.equal(compareTrialMetrics(q).gates.strictMedianWin,false);
 const z=Array.from({length:20},()=>({hybrid:side(95),manifest:side(100)}));
 assert.equal(compareTrialMetrics(z).measuredGatesPass,true);
 assert.equal(compareTrialMetrics(z).gates.targetTenPercent,false);
});
test("reject missing or malformed raw evidence instead of claiming victory",()=>{
 assert.throws(()=>aggregateOfflineTrials([],{hybridCommit:"a".repeat(40),runId:"123"}),/100 raw/);
 assert.throws(()=>aggregateOfflineTrials(Array(100).fill({}),{hybridCommit:"a".repeat(40),runId:"123"}),/Unknown case/);
 assert.throws(()=>aggregateOfflineTrials([],{}),/expected exact/);
 assert.throws(()=>aggregateOfflineTrials([],{hybridCommit:"a".repeat(40)}),/CI run ID/);
 const p=pairs();p[0].hybrid.failedCU=-1;assert.throws(()=>compareTrialMetrics(p),/Invalid paired/);
});
