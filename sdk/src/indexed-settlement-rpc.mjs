// Candidate read-only preflight. No signing, sending, or default dispatch.
// The native program remains authoritative for complete financial validation.
import {keyBytes} from "./settlement.mjs";
import {decodeIndexedLiabilities} from "./indexed-state.mjs";
import {indexedBatchClaim,indexedSerialClaim} from "./indexed-instructions.mjs";
const hex=k=>keyBytes(k).toString("hex");
const eq=(a,b)=>hex(a)===hex(b);
const zero=b=>b.every(x=>x===0);
const MAX64=(1n<<64n)-1n;
const SPL=Buffer.from("06ddf6e1d765a193d9cbe146ceeb79ac1cb485ed5f5b37913a8cf5857eff00a9","hex");
const SYSTEM=Buffer.alloc(32);
function check(ok,message){if(!ok)throw new Error("Indexed preflight: "+message);}
function owned(info,program){
  check(info&&!info.executable&&eq(info.owner,program)&&info.data instanceof Uint8Array,"foreign or missing account");
  return Buffer.from(info.data);
}
async function read(connection,keys,minContextSlot){
  const r=await connection.getMultipleAccountsInfoAndContext(keys,{commitment:"finalized",minContextSlot});
  check(Number.isSafeInteger(r?.context?.slot)&&r.context.slot>=minContextSlot&&
    Array.isArray(r.value)&&r.value.length===keys.length,"stale or malformed RPC response");
  return r;
}
function mint(info,key,decimals){
  const b=owned(info,key);
  check(b.length===82&&b[45]===1&&b[44]===decimals&&
    [0,1].includes(b.readUInt32LE(0))&&[0,1].includes(b.readUInt32LE(46)),"mint");
}
function token(info,program,mint,owner,vault=false){
  const b=owned(info,program);
  check(b.length===165&&b[108]===1&&eq(b.subarray(0,32),mint)&&
    eq(b.subarray(32,64),owner),"token identity");
  if(vault)check(zero(b.subarray(72,76))&&zero(b.subarray(109,113))&&
    zero(b.subarray(121,133)),"vault delegate/native/close authority");
  return b.readBigUInt64LE(64);
}
export async function prepareIndexedClaims(connection,{adapter,programId,market,
  expectedGenesisHash,claims,mode="batch",minContextSlot=0}){
  check(typeof expectedGenesisHash==="string"&&expectedGenesisHash.length>0&&
    await connection.getGenesisHash()===expectedGenesisHash,"genesis mismatch");
  check(Number.isSafeInteger(minContextSlot)&&minContextSlot>=0,"minimum slot");
  check(Array.isArray(claims)&&claims.length>=1&&
    (mode==="batch"?claims.length<=6:mode==="serial"&&claims.length===1),"claim count/mode");
  const key=v=>adapter.fromBytes(keyBytes(v));
  const marketKey=key(market),pid=key(programId);
  const first=await read(connection,[marketKey],minContextSlot);
  const original=owned(first.value[0],pid);
  const state=decodeIndexedLiabilities(original,keyBytes(marketKey));
  check(state.layout===8,"explicit layout 8 required");
  const [authority,bump]=adapter.findProgramAddressSync([Buffer.from("vault-authority"),keyBytes(marketKey)],pid);
  check(eq(authority,state.vaultAuthority)&&bump===original[9],"vault authority");
  const accounts={market:marketKey,baseMint:key(state.baseMint),quoteMint:key(state.quoteMint),
    baseVault:key(state.baseVault),quoteVault:key(state.quoteVault),vaultAuthority:key(authority),
    tokenProgram:key(SPL),sponsor:key(state.sponsor),systemProgram:key(SYSTEM)};
  const destinations=[],prepared=[],seen=new Set();
  for(const request of claims){
    check(Number.isInteger(request.index)&&request.index>=0&&request.index<state.capacity,"seat index");
    check(typeof request.epoch==="bigint"||Number.isSafeInteger(request.epoch),"epoch type");
    check(typeof request.generation==="bigint"||Number.isSafeInteger(request.generation),"generation type");
    const epoch=state.epochs.find(e=>e.id===BigInt(request.epoch));
    const member=epoch?.members.find(m=>m.index===request.index);
    check(member&&!member.paid&&member.generation===BigInt(request.generation)&&
      eq(member.owner,request.owner),"claim identity or replay");
    const id=epoch.id+":"+member.index;
    check(!seen.has(id),"duplicate claim");seen.add(id);
    const asset=1-epoch.side,owner=key(member.owner);
    const p={owner,index:member.index,generation:member.generation,epoch:epoch.id,asset};
    if(mode==="batch"){
      p.destination=key(request.destination);
      destinations.push({key:p.destination,asset,owner,amount:member.payout});
    }else{
      p.baseDestination=key(request.baseDestination);p.quoteDestination=key(request.quoteDestination);
      destinations.push({key:p.baseDestination,asset:0,owner,amount:asset===0?member.payout:0n},
        {key:p.quoteDestination,asset:1,owner,amount:asset===1?member.payout:0n});
    }
    prepared.push(p);
  }
  const keys=[marketKey,accounts.baseMint,accounts.quoteMint,accounts.baseVault,accounts.quoteVault,
    accounts.sponsor,accounts.tokenProgram,accounts.systemProgram,...destinations.map(d=>d.key)];
  check(new Set(keys.map(hex)).size===keys.length,"aliased RPC accounts");
  const fresh=await read(connection,keys,first.context.slot);
  const v=fresh.value,b=owned(v[0],pid);
  check(b.equals(original),"market changed during discovery");
  mint(v[1],accounts.tokenProgram,b[10]);mint(v[2],accounts.tokenProgram,b[11]);
  const mints=[accounts.baseMint,accounts.quoteMint];
  const vaultAmounts=[token(v[3],accounts.tokenProgram,mints[0],authority,true),
    token(v[4],accounts.tokenProgram,mints[1],authority,true)];
  check(v[5]&&!v[5].executable&&eq(v[5].owner,SYSTEM)&&v[5].data instanceof Uint8Array&&v[5].data.length===0,"sponsor");
  check(v[6]?.executable&&v[7]?.executable,"program executable");
  const floors=[0,1].map(asset=>[176,192,208,256].reduce((sum,o)=>sum+b.readBigUInt64LE(o+asset*8),0n));
  for(let i=0;i<2;i++)check(floors[i]<=MAX64&&vaultAmounts[i]>=floors[i],"vault deficit");
  for(let i=0;i<destinations.length;i++){
    const d=destinations[i],amount=token(v[8+i],accounts.tokenProgram,mints[d.asset],d.owner);
    check(amount+d.amount<=MAX64,"destination overflow");
  }
  const instruction=mode==="batch"?indexedBatchClaim(pid,accounts,prepared):
    indexedSerialClaim(pid,accounts,prepared[0]);
  return {slot:fresh.context.slot,instruction,floors,vaultAmounts,layout:state.layout};
}
