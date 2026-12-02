import test from "node:test";
import assert from "node:assert/strict";
import {parseCuProfile} from "./m86-cu-profile.mjs";
const names=["entry","calibration","input","custody","maker","destination","authority","asset","arithmetic","spl","maker_store","custody_store"];
const logs=names.flatMap((n,i)=>["Program log: M86CU withdraw "+n,"Program consumption: "+(400000-i*1000)+" units remaining"]);
logs.splice(18,0,"Program TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA consumed 500 of 390000 compute units");
test("inclusive checkpoint ledger reconciles without double counting CPI",()=>{
 const p=parseCuProfile(logs,{opcode:14,totalCU:12000});
 assert.equal(p.instrumentedSpanCU,11000);
 assert.equal(p.outsideSpanCU,1000);
 assert.equal(p.markerCalibrationCU,1000);
 assert.deepEqual(p.nestedTokenCU,[500]);
 assert.equal(p.intervals.reduce((n,x)=>n+x.inclusiveCU,0),11000);
});
test("reject missing, duplicate, rising and unmetered checkpoints",()=>{
 for(const altered of [logs.slice(0,-2),[...logs,...logs.slice(0,2)],logs.map((x,i)=>i===3?"Program consumption: 400001 units remaining":x),logs.filter(x=>!x.includes("Tokenkeg"))]){
  assert.throws(()=>parseCuProfile(altered,{opcode:14,totalCU:12000}));
 }
 assert.throws(()=>parseCuProfile(logs,{opcode:14,totalCU:10000}));
});
