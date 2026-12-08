import test from "node:test";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import * as web3 from "@solana/web3.js";
import {createSolanaSettlementAdapter} from "../src/settlement-solana.mjs";
import {inspectUpgradeAuthority,HYBRID_PROGRAM_ID,UPGRADEABLE_LOADER} from "../src/upgrade-authority.mjs";
const adapter=createSolanaSettlementAdapter(web3);
const key=()=>web3.Keypair.generate().publicKey;
function fixture(immutable=false){
 const program=new web3.PublicKey(HYBRID_PROGRAM_ID),loader=new web3.PublicKey(UPGRADEABLE_LOADER);
 const [programData]=web3.PublicKey.findProgramAddressSync([program.toBuffer()],loader);
 const authority=key(),genesis=key().toBase58(),elf=Buffer.from([127,69,76,70,1,2,3,4]);
 const p=Buffer.alloc(36);p.writeUInt32LE(2);programData.toBuffer().copy(p,4);
 const d=Buffer.alloc(45+elf.length+8);d.writeUInt32LE(3);d.writeBigUInt64LE(90n,4);d[12]=immutable?0:1;
 authority.toBuffer().copy(d,13);elf.copy(d,45);
 const accounts=[{owner:loader,executable:true,lamports:100,data:p},{owner:loader,executable:false,lamports:100,data:d}];
 const policy={schemaVersion:1,programId:HYBRID_PROGRAM_ID,genesisHash:genesis,sourceCommit:"a".repeat(40),
  elfSha256:createHash("sha256").update(elf).digest("hex"),elfBytes:elf.length,programDataBytes:d.length,
  deploymentSlot:90,minContextSlot:95,maxLagSlots:4,upgradeAuthority:immutable?null:authority.toBase58()};
 const rpc={getGenesisHash:async()=>genesis,getSlot:async commitment=>{assert.equal(commitment,"finalized");return 101;},
  getMultipleAccountsInfoAndContext:async(keys,opts)=>{
   assert.deepEqual(keys.map(k=>k.toBase58()),[program,programData].map(k=>k.toBase58()));
   assert.deepEqual(opts,{commitment:"finalized",minContextSlot:95});
   return {context:{slot:100},value:accounts};
  }};
 return {rpc,policy,accounts,p,d,programData,authority};
}
const run=f=>inspectUpgradeAuthority(f.rpc,{adapter,policy:f.policy});
test("finalized canonical ProgramData verifies exact ELF and expected authority, not launch approval",async()=>{
 const f=fixture();const r=await run(f);
 assert.equal(r.programData,f.programData.toBase58());assert.equal(r.upgradeAuthority,f.authority.toBase58());
 assert.equal(r.elfSha256,f.policy.elfSha256);assert.equal(r.deploymentSlot,90);assert.equal(r.releaseApproved,false);
 assert.equal(r.governanceVerified,false);
 const immutable=await run(fixture(true));assert.equal(immutable.upgradeAuthority,null);
});
test("rejects foreign owner, non-executable program, wrong binding and substituted data",async()=>{
 for(const change of [
  f=>{f.accounts[0].owner=key();},f=>{f.accounts[1].owner=key();},f=>{f.accounts[0].executable=false;},
  f=>{f.accounts[1].executable=true;},f=>{key().toBuffer().copy(f.p,4);},
  f=>{f.d.writeUInt32LE(2);},f=>{f.accounts[1].data=Buffer.alloc(20);},
  f=>{f.accounts[1]=null;}
 ]){const f=fixture();change(f);await assert.rejects(run(f));}
});
test("rejects authority change, unauthorized immutable transition, upgrade slot, ELF and padding mutation",async()=>{
 for(const change of [f=>key().toBuffer().copy(f.d,13),f=>{f.d[12]=0;},f=>{f.d[12]=2;},
  f=>{f.d.writeBigUInt64LE(91n,4);},f=>{f.d[49]^=1;},f=>{f.d[f.d.length-1]=1;},
  f=>{f.policy.upgradeAuthority=null;},f=>{delete f.policy.upgradeAuthority;},
  f=>{f.policy.programDataBytes++;},f=>{f.policy.elfBytes--;}]){
  const f=fixture();change(f);await assert.rejects(run(f));
 }
});
test("rejects stale/future context, wrong genesis and wrong policy domain",async()=>{
 let f=fixture();f.rpc.getSlot=async()=>105;await assert.rejects(run(f),/stale/);
 f=fixture();f.rpc.getSlot=async()=>99;await assert.rejects(run(f),/stale/);
 f=fixture();f.rpc.getGenesisHash=async()=>key().toBase58();await assert.rejects(run(f),/genesis/);
 f=fixture();let n=0;f.rpc.getGenesisHash=async()=>++n===1?f.policy.genesisHash:key().toBase58();
 await assert.rejects(run(f),/genesis changed/);
 f=fixture();f.rpc.getMultipleAccountsInfoAndContext=async()=>({context:{slot:94},value:f.accounts});
 await assert.rejects(run(f),/Stale/);
 f=fixture();f.policy.programId=key().toBase58();await assert.rejects(run(f),/policy/);
 f=fixture();f.policy.maxLagSlots=65;await assert.rejects(run(f),/policy/);
});
