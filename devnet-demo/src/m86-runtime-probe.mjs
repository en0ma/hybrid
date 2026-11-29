// Research-only, same-key legacy withdrawal fixture. The alternate ELF
// intentionally does not implement the full protocol. Never use public RPC.
import * as web3 from "@solana/web3.js";
import bs58 from "bs58";
import {readFile,writeFile} from "node:fs/promises";
import {createHash} from "node:crypto";
import {execFileSync} from "node:child_process";
import {marketBytes,classicMintBytes,classicTokenBytes,surfpoolAccountPayload} from "./provision-surfpool.js";
import {programChunks} from "./deploy-surfpool.js";
import {PROGRAM_ID,TOKEN_PROGRAM_ID} from "./abi.js";
import {fixtureKeyFactory} from "./m86-fixture.mjs";
import {auditExecutedReceipt,waitForFinalized,submitAndReconcileOnce} from "./m84-metrics.mjs";
const {PublicKey,Keypair,Connection,SystemProgram,ComputeBudgetProgram,TransactionMessage,VersionedTransaction}=web3;
const H=new PublicKey(PROGRAM_ID),T=new PublicKey(TOKEN_PROGRAM_ID),SYS=SystemProgram.programId;
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const hash=b=>createHash("sha256").update(b).digest("hex");
const pk=k=>k.toBase58(), meta=(pubkey,isWritable=false,isSigner=false)=>({pubkey,isWritable,isSigner});
const mode=process.env.M86_RUNTIME_MODE;
fail(["control","pinocchio","speed","pinocchio-cached","pinocchio-hot","pinocchio-hot-speed","integrated","integrated-speed","integrated-signed","integrated-signed-speed"].includes(mode),"Unknown research mode");
const integrated=mode.startsWith("integrated");
const signed=mode.startsWith("integrated-signed");
const endpoint=new URL(process.env.SOLANA_RPC_URL||"http://127.0.0.1:8899");
fail(endpoint.protocol==="http:"&&endpoint.hostname==="127.0.0.1"&&endpoint.port&&endpoint.pathname==="/"&&
 !endpoint.username&&!endpoint.password&&!endpoint.search&&!endpoint.hash&&process.env.M84_OFFLINE_FIXTURE==="1","Explicit offline fixture required");
const rev=execFileSync("git",["-C","..","rev-parse","HEAD"],{encoding:"utf8"}).trim();
fail(rev===process.env.HYBRID_BENCHMARK_COMMIT,"Wrong source head");
const rpc=new Connection(endpoint.href,{commitment:"confirmed",disableRetryOnRateLimit:true,
 fetch:(input,init)=>fetch(input,{...init,signal:AbortSignal.timeout(10000),redirect:"error"})});
async function cheat(method,params){
 const r=await fetch(endpoint.href,{method:"POST",signal:AbortSignal.timeout(10000),redirect:"error",headers:{"content-type":"application/json"},
 body:JSON.stringify({jsonrpc:"2.0",id:1,method,params})});
 const v=await r.json();fail(r.ok&&!v.error,"Offline cheat failed "+method);return v.result;
}
async function seed(address,owner,data){
 fail(!(await rpc.getAccountInfo(address,"confirmed")),"Fixture address already exists");
 const rent=await rpc.getMinimumBalanceForRentExemption(data.length);
 await cheat("surfnet_setAccount",[pk(address),surfpoolAccountPayload({owner:pk(owner),data},rent)]);
 const a=await rpc.getAccountInfo(address,"confirmed");
 fail(a?.owner.equals(owner)&&a.data.equals(data)&&a.lamports===rent,"Seed readback mismatch");
}
const elf=await readFile(process.env.HYBRID_SBF_PATH);
fail(!(await rpc.getAccountInfo(H,"confirmed"))?.executable,"Require fresh bank");
for(const chunk of programChunks(elf))await cheat("surfnet_writeProgram",[pk(H),chunk.data,chunk.offset]);
fail((await rpc.getAccountInfo(H,"confirmed"))?.executable&&(await rpc.getAccountInfo(T,"confirmed"))?.executable,"Program unavailable");
const key=fixtureKeyFactory(Keypair,{selection:1,trial:0,offline:true});
const payer=key(),maker=key(),other=key(),marketSigner=key(),market=marketSigner.publicKey,baseMint=key().publicKey,quoteMint=key().publicKey,
 baseVaultSigner=key(),baseVault=baseVaultSigner.publicKey,quoteVaultSigner=key(),quoteVault=quoteVaultSigner.publicKey,baseDest=key().publicKey,quoteDest=key().publicKey,frozenDest=key().publicKey;
const derive=(name,...rest)=>PublicKey.findProgramAddressSync([Buffer.from(name),market.toBuffer(),...rest],H);
const [custody,cb]=derive("custody"),[balance,bb]=derive("maker-balance",maker.publicKey.toBuffer()),[authority,ab]=derive("vault-authority");
const header=marketBytes(key().publicKey,key().publicKey);header.writeUInt16LE(1,10);
const c=Buffer.alloc(192);c.write("HYBCUST1");c[8]=1;c[9]=cb;c[10]=6;c[11]=6;
[market,baseMint,quoteMint,baseVault,quoteVault].forEach((k,i)=>k.toBuffer().copy(c,16+i*32));
c.writeBigUInt64LE(20n,176);c.writeBigUInt64LE(100n,184);
const b=Buffer.alloc(112);b.write("HYBBAL01");b[8]=1;b[9]=bb;market.toBuffer().copy(b,16);maker.publicKey.toBuffer().copy(b,48);
b.writeBigUInt64LE(20n,80);b.writeBigUInt64LE(100n,96);
for(const a of [payer,maker,other]){
 const sig=await rpc.requestAirdrop(a.publicKey,2000000000);
 await waitForFinalized(rpc,sig,{receiptRequired:false});
}
const frozen=classicTokenBytes(quoteMint,maker.publicKey,0n);frozen[108]=2;
const hot=Buffer.alloc(320+2*72);hot.write("HYBHOTP2");hot[8]=2;hot[9]=ab;hot[10]=6;hot[11]=6;hot.writeUInt16LE(2,12);
[market,baseMint,quoteMint,baseVault,quoteVault].forEach((k,i)=>k.toBuffer().copy(hot,16+i*32));
authority.toBuffer().copy(hot,224);maker.publicKey.toBuffer().copy(hot,320);other.publicKey.toBuffer().copy(hot,392);
for(const [offset,value] of [[176,20n],[184,100n],[192,7n],[200,11n],[208,2n],[216,3n],[256,5n],[264,9n],[272,13n],[280,17n],[352,1n],[360,20n],[376,100n],[424,2n]])hot.writeBigUInt64LE(value,offset);
const ledgers=integrated?[[market,H,hot]]:[[market,H,header],[custody,H,c],[balance,H,b]];
for(const [k,o,d] of [
 ...(!signed?[...ledgers,[baseVault,T,classicTokenBytes(baseMint,authority,integrated?34n:20n)],[quoteVault,T,classicTokenBytes(quoteMint,authority,integrated?123n:100n)]]:[]),
 [baseMint,T,classicMintBytes(payer.publicKey)],[quoteMint,T,classicMintBytes(payer.publicKey)],
 [baseDest,T,classicTokenBytes(baseMint,maker.publicKey,signed?20n:0n)],[quoteDest,T,classicTokenBytes(quoteMint,maker.publicKey,signed?100n:0n)],[frozenDest,T,frozen]])await seed(k,o,d);
const setup=[];
async function submitSetup(name,instructions,signers,program=H,target=market,error=null){
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const msg=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,
 instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...instructions]}).compileToV0Message();
 const tx=new VersionedTransaction(msg);tx.sign([payer,...signers]);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
 fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Unexpected setup "+name+": "+JSON.stringify(sim.value.err));
 const {receipt}=await submitAndReconcileOnce({signature,
 sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:error!==null}),
 reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
 setup.push({name,error,...auditExecutedReceipt(receipt,{signature,wire,programId:program,market:target,bs58,expectedError:error})});
}
const initKeys=[meta(market,true,true),meta(baseMint),meta(quoteMint),meta(baseVault),meta(quoteVault),meta(authority),meta(T)];
const init={programId:H,keys:initKeys,data:Buffer.from([47])};
const claim=(who,index)=>({programId:H,keys:[meta(market,true),meta(who.publicKey,false,true)],data:Buffer.from([12,index,0])});
if(signed){
 for(const [v,m] of [[baseVaultSigner,baseMint],[quoteVaultSigner,quoteMint]]){
  const rent=await rpc.getMinimumBalanceForRentExemption(165);
  await submitSetup("vault-"+pk(v.publicKey),[
   SystemProgram.createAccount({fromPubkey:payer.publicKey,newAccountPubkey:v.publicKey,lamports:rent,space:165,programId:T}),
   {programId:T,keys:[meta(v.publicKey,true),meta(m)],data:Buffer.concat([Buffer.from([18]),authority.toBuffer()])}
  ],[v],T,v.publicKey);
 }
 const rent=await rpc.getMinimumBalanceForRentExemption(hot.length);
 await submitSetup("market-init",[SystemProgram.createAccount({fromPubkey:payer.publicKey,newAccountPubkey:market,lamports:rent,space:hot.length,programId:H}),init],[marketSigner]);
 const empty=Buffer.from(hot);empty.fill(0,176,224);empty.fill(0,256);
 const read=async()=>{const a=await rpc.getAccountInfo(market,"finalized");fail(a?.owner.equals(H)&&a.lamports===rent,"Market owner/rent mismatch");return a.data;};
 fail((await read()).equals(empty),"Signed initialization bytes mismatch");
 await submitSetup("replayed-init",[init],[marketSigner],H,market,{InstructionError:[1,"InvalidAccountData"]});
 fail((await read()).equals(empty),"Replay mutated market");
 await submitSetup("claim-maker",[claim(maker,0)],[maker]);
 const claimed=Buffer.from(empty);maker.publicKey.toBuffer().copy(claimed,320);claimed.writeBigUInt64LE(1n,352);
 fail((await read()).equals(claimed),"First seat mismatch");
 await submitSetup("duplicate-owner",[claim(maker,1)],[maker],H,market,{InstructionError:[1,"InvalidSeeds"]});
 await submitSetup("occupied-seat",[claim(other,0)],[other],H,market,{InstructionError:[1,"InvalidSeeds"]});
 fail((await read()).equals(claimed),"Rejected seat changed market");
 await submitSetup("claim-other",[claim(other,1)],[other]);
 other.publicKey.toBuffer().copy(claimed,392);claimed.writeBigUInt64LE(1n,424);
 fail((await read()).equals(claimed),"Second seat mismatch");
 for(const [asset,atoms,source] of [[0,20n,baseDest],[1,100n,quoteDest]]){
  const data=Buffer.alloc(20);data[0]=13;data[1]=asset;data.writeBigUInt64LE(atoms,2);data.writeBigUInt64LE(1n,12);
  const keys=[meta(market,true),meta(maker.publicKey,false,true),meta(baseVault,asset===0),meta(quoteVault,asset===1),meta(source,true),meta(asset===0?baseMint:quoteMint),meta(authority),meta(T)];
  await submitSetup("deposit-"+asset,[{programId:H,keys,data}],[maker]);
  claimed.writeBigUInt64LE(atoms,176+asset*8);claimed.writeBigUInt64LE(atoms,360+asset*16);
  fail((await read()).equals(claimed),"Deposit ledger mismatch");
 }
 for(const [v,src,n] of [[baseVault,baseDest,20n],[quoteVault,quoteDest,100n]]){
  const [a,b]=await Promise.all([rpc.getAccountInfo(v,"finalized"),rpc.getAccountInfo(src,"finalized")]);
  fail(a?.data.readBigUInt64LE(64)===n&&b?.data.readBigUInt64LE(64)===0n,"Signed funding mismatch");
 }
}
const observed=[...ledgers.map(x=>x[0]),baseMint,quoteMint,baseVault,quoteVault,baseDest,quoteDest,frozenDest];
const snapshot=async()=>{
 const r=await rpc.getMultipleAccountsInfoAndContext(observed,{commitment:"finalized"});
 fail(r.value.every(Boolean),"Missing fixture state");
 return r.value.map((a,i)=>({address:pk(observed[i]),owner:pk(a.owner),lamports:a.lamports,bytes:a.data.toString("hex")}));
};
const initial=await snapshot(),receipts=[];
async function withdraw({name,asset=1,amount=100n,who=maker,dest=asset===0?baseDest:quoteDest,sign=true,index=0,generation=1n,error=null}){
 const data=Buffer.alloc(integrated?20:10);data[0]=14;data[1]=asset;data.writeBigUInt64LE(amount,2);
 if(integrated){data.writeUInt16LE(index,10);data.writeBigUInt64LE(generation,12);}
 const keys=integrated?[meta(market,true),meta(who.publicKey,false,sign),meta(baseVault,asset===0),meta(quoteVault,asset===1),
 meta(dest,true),meta(asset===0?baseMint:quoteMint),meta(authority),meta(T)]:
 [meta(market),meta(custody,true),meta(balance,true),meta(who.publicKey,false,sign),
 meta(asset===0?baseVault:quoteVault,true),meta(dest,true),meta(asset===0?baseMint:quoteMint),meta(authority),meta(T)];
 const ix={programId:H,keys,data};
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const msg=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,
 instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),ix]}).compileToV0Message();
 const tx=new VersionedTransaction(msg);tx.sign(sign?[payer,who]:[payer]);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
 fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Unexpected simulation "+name+": "+JSON.stringify(sim.value.err));
 const pre=await snapshot();
 const {receipt}=await submitAndReconcileOnce({signature,
 sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:error!==null}),
 reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
 const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market,bs58,expectedError:error});
 const post=await snapshot();
 if(error)fail(JSON.stringify(pre)===JSON.stringify(post),"Rejected instruction changed accounts "+name);
 receipts.push({name,error,...proof,simulationCU:sim.value.unitsConsumed,after:post});
}
await withdraw({name:"overdraw",amount:101n,error:{InstructionError:[1,"InsufficientFunds"]}});
await withdraw({name:"substituted-maker",who:other,error:{InstructionError:[1,"InvalidSeeds"]}});
await withdraw({name:"unsigned-maker",sign:false,error:{InstructionError:[1,"MissingRequiredSignature"]}});
await withdraw({name:"frozen-destination",dest:frozenDest,error:{InstructionError:[1,{Custom:17}]}});
if(integrated){
 await withdraw({name:"stale-generation",generation:2n,error:{InstructionError:[1,"InvalidSeeds"]}});
 await withdraw({name:"wrong-seat",index:1,generation:signed?1n:2n,error:{InstructionError:[1,"InvalidSeeds"]}});
 await withdraw({name:"invalid-index",index:2,error:{InstructionError:[1,"InvalidAccountData"]}});
}
await withdraw({name:"quote-payout"});
await withdraw({name:"base-payout",asset:0,amount:20n});
const final=await snapshot();
const expected=initial.map(x=>({...x}));
function patch(i,offset,value){const d=Buffer.from(expected[i].bytes,"hex");d.writeBigUInt64LE(value,offset);expected[i].bytes=d.toString("hex");}
if(integrated){
 patch(0,176,0n);patch(0,184,0n);patch(0,360,0n);patch(0,376,0n);
 patch(3,64,signed?0n:14n);patch(4,64,signed?0n:23n);patch(5,64,20n);patch(6,64,100n);
}else{
 patch(1,176,0n);patch(1,184,0n);patch(2,80,0n);patch(2,96,0n);
 patch(5,64,0n);patch(6,64,0n);patch(7,64,20n);patch(8,64,100n);
}
fail(JSON.stringify(final)===JSON.stringify(expected),"Final state not exact reference");
const report={scope:signed?"signed integrated init/seat/deposit/payout research; no trade":integrated?"integrated market withdrawal research; seeded liabilities and indexed seats; not competitive lifecycle":"withdrawal-only research microbenchmark, seeded isolated bank; not competitive lifecycle",
 mode,head:rev,run:process.env.GITHUB_RUN_ID,genesis:await rpc.getGenesisHash(),elfSha256:hash(elf),elfBytes:elf.length,
 configSha256:hash(await readFile("../Cargo.toml")),lockSha256:hash(await readFile("../Cargo.lock")),
 toolchain:{solana:execFileSync("solana",["--version"],{encoding:"utf8"}).trim(),
 rust:execFileSync("rustc",["--version"],{encoding:"utf8"}).trim(),surfpool:execFileSync("surfpool",["--version"],{encoding:"utf8"}).trim(),
 surfpoolSha256:process.env.M84_SURFPOOL_SHA256,node:process.version,arch:process.arch},
 initial,final,setup,receipts,complete:true};
await writeFile("m86-runtime-probe.json",JSON.stringify(report,null,2)+"\n");
console.log(JSON.stringify({mode,elfBytes:report.elfBytes,setup,receipts:receipts.map(({after,...r})=>r)},null,2));
