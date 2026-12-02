// Observation only: never create, sign, submit, upgrade or authorize a release.
import {createHash} from "node:crypto";
import {keyBytes} from "./settlement.mjs";
export const HYBRID_PROGRAM_ID="US517G5965aydkZ46HS38QLi7UQiSojurfbQfKCELFx";
export const UPGRADEABLE_LOADER="BPFLoaderUpgradeab1e11111111111111111111111";
const HEADER=45,MAX_ACCOUNT=10*1024*1024;
const sha=b=>createHash("sha256").update(b).digest("hex");
const eq=(a,b)=>keyBytes(a).equals(keyBytes(b));
const integer=n=>Number.isSafeInteger(n)&&n>=0;
function require(ok,message){if(!ok)throw Error(message);}
function parseKey(adapter,value){
 require(typeof value==="string"&&value.length>=32&&value.length<=44,"Invalid pinned public key");
 const key=adapter.fromBase58(value);
 require(key.toBase58()===value,"Noncanonical pinned public key");keyBytes(key);return key;
}
function account(a,loader,executable){
 require(a&&eq(a.owner,loader)&&a.executable===executable&&integer(a.lamports)&&a.lamports>0&&
  a.data instanceof Uint8Array,"Invalid loader account ownership or executable state");
 return Buffer.from(a.data);
}
export async function inspectUpgradeAuthority(connection,{adapter,policy}){
 require(typeof adapter?.fromBase58==="function"&&typeof adapter?.findProgramAddressSync==="function"&&
  typeof adapter?.fromBytes==="function","Trusted public key adapter required");
 require(policy?.schemaVersion===1&&policy.programId===HYBRID_PROGRAM_ID&&
  /^[0-9a-f]{40}$/.test(policy.sourceCommit??"")&&/^[0-9a-f]{64}$/.test(policy.elfSha256??"")&&
  integer(policy.elfBytes)&&policy.elfBytes>=4&&integer(policy.programDataBytes)&&
  policy.programDataBytes>=HEADER+policy.elfBytes&&policy.programDataBytes<=MAX_ACCOUNT&&
  integer(policy.deploymentSlot)&&policy.deploymentSlot>0&&integer(policy.minContextSlot)&&
  policy.minContextSlot>=policy.deploymentSlot&&integer(policy.maxLagSlots)&&policy.maxLagSlots<=64&&
  Object.hasOwn(policy,"upgradeAuthority"),"Invalid deployment policy");
 const program=parseKey(adapter,policy.programId),loader=parseKey(adapter,UPGRADEABLE_LOADER);
 parseKey(adapter,policy.genesisHash);
 const authority=policy.upgradeAuthority===null?null:parseKey(adapter,policy.upgradeAuthority);
 const [programData]=adapter.findProgramAddressSync([keyBytes(program)],loader);
 require(!eq(program,programData)&&!eq(programData,loader)&&(!authority||(!eq(authority,program)&&!eq(authority,programData)&&!eq(authority,loader))),
  "Aliased deployment identities");
 require(await connection.getGenesisHash()===policy.genesisHash,"RPC genesis mismatch");
 // Both accounts read in a single finalized context. Do not accept RPC discovery
 // of an arbitrary ProgramData account; require its canonical PDA.
 const response=await connection.getMultipleAccountsInfoAndContext([program,programData],
  {commitment:"finalized",minContextSlot:policy.minContextSlot});
 const slot=response?.context?.slot;
 require(integer(slot)&&slot>=policy.minContextSlot&&Array.isArray(response.value)&&response.value.length===2,
  "Stale or malformed deployment snapshot");
 const p=account(response.value[0],loader,true),d=account(response.value[1],loader,false);
 require(p.length===36&&p.readUInt32LE(0)===2&&p.subarray(4).equals(keyBytes(programData)),
  "ProgramData binding mismatch");
 require(d.length===policy.programDataBytes&&d.length>=HEADER&&d.readUInt32LE(0)===3,"ProgramData layout or capacity mismatch");
 const deployed=d.readBigUInt64LE(4);
 require(deployed===BigInt(policy.deploymentSlot)&&deployed<=BigInt(slot),"Unexpected deployment slot");
 const tag=d[12];
 require(tag===0||tag===1,"Malformed upgrade authority option");
 const actual=tag===0?null:adapter.fromBytes(d.subarray(13,45));
 require(authority===null?actual===null:actual!==null&&eq(actual,authority),"Unexpected upgrade authority");
 // Loader metadata always reserves 45 bytes. Ignore unused authority bytes
 // for None, but never ignore bytes after the pinned ELF length.
 const binary=d.subarray(HEADER,HEADER+policy.elfBytes);
 require(binary.subarray(0,4).equals(Buffer.from([127,69,76,70]))&&sha(binary)===policy.elfSha256,
  "Deployed ELF hash mismatch");
 require(d.subarray(HEADER+policy.elfBytes).every(x=>x===0),"Unexpected nonzero executable padding");
 const observed=await connection.getSlot("finalized");
 require(integer(observed)&&observed>=slot&&observed-slot<=policy.maxLagSlots,"Deployment snapshot is stale");
 require(await connection.getGenesisHash()===policy.genesisHash,"RPC genesis changed");
 return Object.freeze({schemaVersion:1,kind:"finalized-upgrade-authority-observation",genesisHash:policy.genesisHash,
  programId:policy.programId,programData:programData.toBase58(),loader:UPGRADEABLE_LOADER,
  contextSlot:slot,observedFinalizedSlot:observed,deploymentSlot:policy.deploymentSlot,
  upgradeAuthority:actual?.toBase58()??null,elfSha256:sha(binary),elfBytes:binary.length,
  programDataBytes:d.length,programDataSha256:sha(d),expectedSourceCommit:policy.sourceCommit,
  // Hash matching proves bytes against a supplied policy, not who built them.
  releaseApproved:false,governanceVerified:false});
}
