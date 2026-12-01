import test from "node:test";
import assert from "node:assert/strict";
import {stats,summarizeMutationTrials} from "./m86-mutation-trials.mjs";
const keys=["settlementCU","lifecycleCU","incurredCU","settlementPacketBytes","settlementPacketMax","settlementFees","lifecyclePacketBytes","lifecycleFees","rentLamports","footprintBytes","rejectedCU"];
const row=(i,h=100,m=110)=>({trial:i,mode:"integrated-lazy",hybridElf:{elfSha256:"h"},manifestElf:{elfSha256:"m"},withinElfBudget:true,distribution:{fixtureIdentity:["owner"+i,"mint"+i],receiptSignatures:["sig"+i],hybrid:Object.fromEntries(keys.map(k=>[k,h])),manifest:Object.fromEntries(keys.map(k=>[k,m]))}});
const sum=x=>summarizeMutationTrials(x,2,"stress","integrated-lazy");
test("nearest-rank p95 and even median",()=>{assert.deepEqual(stats([9,1]),{min:1,median:5,p95:9,max:9});assert.equal(stats(Array.from({length:20},(_,i)=>i+1)).p95,19);assert.throws(()=>stats([NaN]));});
test("retains failed performance criteria",()=>{const r=sum([row(0,90,100),row(1,120,100)]);assert.equal(r.p95NoWorse,false);assert.equal(r.medianBeats,false);assert.equal(r.pairedWins,1);assert.equal(r.nonRegression.rejectedCU,false);});
test("missing, repeated, malformed or mixed-build evidence rejects",()=>{assert.throws(()=>sum([row(0)]));assert.throws(()=>sum([row(0),row(0)]));let b=row(1);b.distribution.receiptSignatures=["sig0"];assert.throws(()=>sum([row(0),b]));b=row(1);b.distribution.fixtureIdentity=["owner0"];assert.throws(()=>sum([row(0),b]));b=row(1);b.hybridElf.elfSha256="other";assert.throws(()=>sum([row(0),b]));b=row(1);delete b.distribution.hybrid.rentLamports;assert.throws(()=>sum([row(0),b]));});
