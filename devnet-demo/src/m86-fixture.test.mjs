import test from "node:test";
import assert from "node:assert/strict";
import {Keypair} from "@solana/web3.js";
import {fixtureKeyFactory} from "./m86-fixture.mjs";
const keys=(selection,trial)=>{const next=fixtureKeyFactory(Keypair,{selection,trial,offline:true});
 return Array.from({length:12},()=>next().publicKey.toBase58());};
test("public offline fixture keys reproduce and separate workload and trial domains",()=>{
 assert.deepEqual(keys(1,0),keys(1,0));
 assert.equal(new Set([1,8,2,4,5].flatMap(c=>Array.from({length:20},(_,i)=>keys(c,i)).flat())).size,1200);
});
test("reject invalid trial, case or missing offline flag",()=>{
 for(const opts of [{selection:1,trial:0},{selection:1,trial:20,offline:true},{selection:1,trial:-1,offline:true},
  {selection:3,trial:0,offline:true},{selection:1,trial:0.1,offline:true}])
  assert.throws(()=>fixtureKeyFactory(Keypair,opts),/offline fixture/);
});
