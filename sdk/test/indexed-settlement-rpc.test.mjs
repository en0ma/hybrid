import test from "node:test";
import assert from "node:assert/strict";
import {prepareIndexedClaims} from "../src/indexed-settlement-rpc.mjs";

const key=n=>Buffer.alloc(32,n);
const [market,bm,qm,bv,qv,authority,sponsor,owner,baseDest,quoteDest,pid]=
  Array.from({length:11},(_,i)=>key(i+1));
const system=key(0);
const spl=Buffer.from("06ddf6e1d765a193d9cbe146ceeb79ac1cb485ed5f5b37913a8cf5857eff00a9","hex");
const adapter={fromBytes:b=>Buffer.from(b),findProgramAddressSync:()=>[authority,255]};
const info=(owner,data,executable=false)=>({owner,data,executable,lamports:10000000});
const mint=()=>{const b=Buffer.alloc(82);b[45]=1;b[44]=6;return info(spl,b);};
function token(mint,owner,amount){
  const b=Buffer.alloc(165);mint.copy(b);owner.copy(b,32);
  b.writeBigUInt64LE(amount,64);b[108]=1;return info(spl,b);
}
function fixture(){
  const b=Buffer.alloc(404+72+64+80);
  b.write("HYBHOTP2");b[8]=2;b[9]=255;b[10]=6;b[11]=6;b.writeUInt16LE(1,12);
  for(const [k,o] of [[market,16],[bm,48],[qm,80],[bv,112],[qv,144],[authority,224],[sponsor,320]])k.copy(b,o);
  b[296]=8;b.writeBigUInt64LE(2n,288);b.writeBigUInt64LE(2n,304);b.writeBigUInt64LE(1n,360);
  b.writeUInt32LE(1,368);b.writeUInt32LE(1,380);b.writeUInt32LE(1,384);
  b.writeBigUInt64LE(11n,200);b.writeBigUInt64LE(10n,272);
  owner.copy(b,404);b.writeBigUInt64LE(1n,436);
  const e=476,r=540;
  b.writeBigUInt64LE(1n,e);b.writeBigUInt64LE(1n,e+24);b.writeBigUInt64LE(1n,e+40);
  owner.copy(b,r);
  for(const [o,v] of [[32,1n],[40,1n],[48,10n],[56,10n],[64,11n]])b.writeBigUInt64LE(v,r+o);
  const entries=[[market,info(pid,b)],[bm,mint()],[qm,mint()],
    [bv,token(bm,authority,0n)],[qv,token(qm,authority,11n)],
    [sponsor,info(system,Buffer.alloc(0))],[spl,info(system,Buffer.alloc(0),true)],
    [system,info(system,Buffer.alloc(0),true)],
    [baseDest,token(bm,owner,0n)],[quoteDest,token(qm,owner,0n)]];
  const accounts=new Map(entries.map(([k,v])=>[k.toString("hex"),v]));
  let reads=0;
  const connection={getGenesisHash:async()=>"test-genesis",
    getMultipleAccountsInfoAndContext:async(keys,opts)=>{
      assert.equal(opts.commitment,"finalized");reads++;
      return {context:{slot:20+reads},value:keys.map(k=>accounts.get(k.toString("hex")))};
    }};
  const claim={index:0,epoch:1n,generation:1n,owner,destination:quoteDest,baseDestination:baseDest,quoteDestination:quoteDest};
  return {connection,accounts,b,claim,args:{adapter,programId:pid,market,expectedGenesisHash:"test-genesis",claims:[claim],minContextSlot:20}};
}
test("finalized indexed preflight prepares batch and serial instructions",async()=>{
  for(const mode of ["batch","serial"]){
    const f=fixture();
    const p=await prepareIndexedClaims(f.connection,{...f.args,mode});
    assert.equal(p.slot,22);assert.equal(p.layout,8);
    assert.deepEqual(p.floors,[0n,11n]);assert.deepEqual(p.vaultAmounts,[0n,11n]);
    assert.equal(p.instruction.data[0],mode==="batch"?59:52);
    assert.equal(p.instruction.keys.filter(k=>k.isSigner).length,1);
  }
});
test("indexed preflight rejects mismatched claims, vault deficits and unsafe destinations",async()=>{
  for(const mutate of [
    f=>{f.args.expectedGenesisHash="wrong";},
    f=>{f.claim.generation=2n;},
    f=>{f.claim.owner=key(20);},
    f=>{f.claim.destination=baseDest;},
    f=>{f.args.claims=[f.claim,f.claim];},
    f=>{f.accounts.get(qv.toString("hex")).data.writeBigUInt64LE(10n,64);},
    f=>{f.accounts.get(qv.toString("hex")).data[72]=1;},
    f=>{f.accounts.get(quoteDest.toString("hex")).data[108]=2;},
    f=>{f.accounts.get(quoteDest.toString("hex")).data.writeBigUInt64LE((1n<<64n)-1n,64);},
    f=>{f.accounts.get(sponsor.toString("hex")).owner=pid;},
    f=>{f.accounts.get(market.toString("hex")).owner=system;},
    f=>{f.connection.getMultipleAccountsInfoAndContext=async()=>({context:{slot:19},value:[]});},
  ]){
    const f=fixture();mutate(f);
    await assert.rejects(()=>prepareIndexedClaims(f.connection,f.args));
  }
});
test("indexed preflight rejects changed market between finalized reads",async()=>{
  const f=fixture(),read=f.connection.getMultipleAccountsInfoAndContext;
  f.connection.getMultipleAccountsInfoAndContext=async(keys,opts)=>{
    const result=await read(keys,opts);
    if(keys.length>1){const copy=Buffer.from(f.b);copy.writeBigUInt64LE(3n,288);
      result.value[0]={...result.value[0],data:copy};}
    return result;
  };
  await assert.rejects(()=>prepareIndexedClaims(f.connection,f.args),/market changed/);
});
