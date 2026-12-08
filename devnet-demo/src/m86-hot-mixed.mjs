// Local-only funded lazy SBF regression. No public endpoint or wallet keys.
import * as web3 from "@solana/web3.js";
import bs58 from "bs58";
import {readFile,mkdir,writeFile,rename} from "node:fs/promises";
import {resolve,join} from "node:path";
import {createHash} from "node:crypto";
import {execFileSync} from "node:child_process";
import {marketBytes,detachedBookPage,classicMintBytes,classicTokenBytes,surfpoolAccountPayload} from "./provision-surfpool.js";
import {PROGRAM_ID,TOKEN_PROGRAM_ID} from "./abi.js";
import {programChunks} from "./deploy-surfpool.js";
import {createSolanaSettlementAdapter} from "../../sdk/src/settlement-solana.mjs";
import {initMakerBalance,transferMakerCollateral,placeOrder,cancelOrder,swap} from "../../sdk/src/instructions.mjs";
import {authenticateSettlementCollateral,loadSettlementEpochs,decodeSettlementCustody} from "../../sdk/src/settlement-rpc.mjs";
import {prepareSettlement} from "../../sdk/src/settlement-plan.mjs";
import {buildSettlementClaim,recoverEpochProofs,reserveVaultFloor} from "../../sdk/src/settlement.mjs";
import {loadLiveMakerSnapshot} from "../../sdk/src/maker-live-snapshot.mjs";
import {canonicalSqrtPriceX64} from "../../sdk/src/quote-orders.mjs";
import {auditExecutedReceipt,summarizeReceipts,validateFullFillPair,validateTwoMarketPair,validatePartialPair,validateStressPair,validateEagerDiagnostic,validateDirectDiagnostic,submitAndReconcileOnce,waitForFinalized,MANIFEST_PIN} from "./m84-metrics.mjs";
const {PublicKey,Keypair,Connection,SystemProgram,ComputeBudgetProgram,TransactionMessage,VersionedTransaction}=web3;
const H=new PublicKey(PROGRAM_ID),M=new PublicKey("MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms");
const T=new PublicKey(TOKEN_PROGRAM_ID),T22=new PublicKey("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const mode=process.env.M86_HOT_TRADE_MODE;
failMode();
function failMode(){if(!["speed-fast","speed-compact"].includes(mode))throw Error("Invalid hot trade mode");}
const compact=mode==="speed-compact";
const SYS=SystemProgram.programId,Q=1n<<64n,ORDER=100n,FUND=1000000000n,NIL=0xffffffff;
const fourLeg=process.env.M86_DEFAULT_FOUR_LEG==="1",seats=fourLeg?8:2;
const indices=Array.from({length:seats},(_,i)=>i),passiveLegs=fourLeg?3:1;
const buyMax=101n+101n*BigInt(passiveLegs),sellMax=100n+101n*BigInt(passiveLegs),mintSupply=BigInt(seats+1)*FUND;
import {fixtureKeyFactory,FIXTURE_SCHEME} from "./m86-fixture.mjs";
import {runFundedSignedSetup} from "./m86-funded-signed-setup.mjs";
import {summarizeSignedFullFill} from "./m86-signed-lifecycle.mjs";
import {parseCuProfile} from "./m86-cu-profile.mjs";
let key=()=>{throw Error("Fixture not initialized");};
const bytes=k=>k.toBuffer(),hex=k=>bytes(k).toString("hex"),pk=k=>k.toBase58();
const meta=(pubkey,isWritable=false,isSigner=false)=>({pubkey,isWritable,isSigner});
const u32=n=>{const b=Buffer.alloc(4);b.writeUInt32LE(n);return b;};
const u64=n=>{const b=Buffer.alloc(8);b.writeBigUInt64LE(n);return b;};
const u128=n=>Buffer.concat([u64(n&(Q-1n)),u64(n>>64n)]);
const hash=b=>createHash("sha256").update(b).digest("hex");
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const json=x=>JSON.stringify(x,(_,v)=>typeof v==="bigint"?String(v):v,2)+"\n";
 const ix=(programId,keys,data)=>({programId,keys,data});
const adapter=createSolanaSettlementAdapter(web3);
let rpc,url,genesis,checkpoint=async()=>{};
async function cheat(method,params){
 const response=await fetch(url,{method:"POST",signal:AbortSignal.timeout(10000),redirect:"error",headers:{"content-type":"application/json"},
  body:JSON.stringify({jsonrpc:"2.0",id:1,method,params})});
 const value=await response.json();fail(response.ok&&!value.error,"Local fixture "+method+" failed");
 return value.result;
}
async function seed(address,owner,data){
 fail(!(await rpc.getAccountInfo(address,"confirmed")),"Fixture address already exists");
 const rent=await rpc.getMinimumBalanceForRentExemption(data.length);
 await cheat("surfnet_setAccount",[pk(address),surfpoolAccountPayload({owner:pk(owner),data},rent)]);
 const a=await rpc.getAccountInfo(address,"confirmed");
 fail(a?.owner.equals(owner)&&a.data.equals(data)&&a.lamports===rent,"Seed readback mismatch");
}
async function deploy(program,path){
 fail(!(await rpc.getAccountInfo(program,"confirmed"))?.executable,"Expected fresh local deployment");
 const elf=await readFile(path);
 for(const chunk of programChunks(elf))await cheat("surfnet_writeProgram",[pk(program),chunk.data,chunk.offset]);
 fail((await rpc.getAccountInfo(program,"confirmed"))?.executable,"Deployment not executable");
 return {programId:pk(program),elfSha256:hash(elf),elfBytes:elf.length};
}
async function send(result,stage,market,program,instructions,payer,others=[],simulateTimeout=false){
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const message=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,
  instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...instructions]}).compileToV0Message();
 const tx=new VersionedTransaction(message);tx.sign([payer,...others]);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 result.pendingAttempt={stage,signature,slot:await rpc.getSlot("confirmed"),status:"prepared"};
 await checkpoint();
 const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
 fail(sim.value.err===null,"Simulation failed "+stage+" "+JSON.stringify({err:sim.value.err,logs:sim.value.logs,units:sim.value.unitsConsumed}));
 result.pendingAttempt.status="submission-attempted";
 await checkpoint();
 const {receipt,attempts,acknowledgementLost}=await submitAndReconcileOnce({
  signature,simulateTimeout,
  sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:false}),
  reconcile:async sig=>{
   if(simulateTimeout){
    result.timeout={kind:"injected-lost-submission-acknowledgement",signature:sig,sendAttempts:1,canRetry:false,reconciled:false};
    await checkpoint();
   }
   return waitForFinalized(rpc,sig);
  }
 });
 const proof=auditExecutedReceipt(receipt,{signature,wire,programId:program,market,bs58});
 const aggregateCpis=[57,58].includes(proof.opcode)?(receipt.meta.logMessages??[]).filter(l=>l==="Program "+pk(T)+" success").length:undefined;
 if(aggregateCpis!==undefined)fail(aggregateCpis===2,"Mixed route must execute exactly two successful SPL transfers");
 result.receipts.push({stage,...proof,simulationComputeUnits:sim.value.unitsConsumed,...(aggregateCpis===undefined?{}:{aggregateCpis})});
 if(process.env.M86_PROFILE_ONLY==="1"&&program.equals(H)&&[14,48].includes(proof.opcode)){
  const profile=parseCuProfile(receipt.meta.logMessages,{opcode:proof.opcode,totalCU:proof.computeUnits});
  (result.cuProfiles??=[]).push({signature,market:pk(market),opcode:proof.opcode,...profile});
  console.log(JSON.stringify({scope:"instrumented diagnostic only",signature,opcode:proof.opcode,...profile}));
 }
 if(simulateTimeout)Object.assign(result.timeout,{reconciled:true,finalizedSlot:proof.slot,sendAttempts:attempts,acknowledgementLost});
 delete result.pendingAttempt;
 await checkpoint();
 console.log(JSON.stringify({stage,program:pk(program),market:pk(market),signature,slot:proof.slot,computeUnits:proof.computeUnits}));
 return proof;
}
async function externalAccounts(f){
 const accounts=[];
 for(const owner of [...f.makers,f.taker]){
  const base=key().publicKey,quote=key().publicKey;
  await seed(base,T,classicTokenBytes(f.baseMint,owner.publicKey,FUND));
  await seed(quote,T,classicTokenBytes(f.quoteMint,owner.publicKey,FUND));
  accounts.push({owner,base,quote});
 }
 return accounts;
}
async function amount(address,mint,owner,commitment="finalized"){
 const a=await rpc.getAccountInfo(address,commitment);
 fail(a?.owner.equals(T)&&a.data.length===165&&a.data.subarray(0,32).equals(bytes(mint))&&
  a.data.subarray(32,64).equals(bytes(owner))&&a.data[108]===1,"SPL account identity mismatch");
 return a.data.readBigUInt64LE(64);
}
async function walletState(accounts,f){
 return Promise.all(accounts.map(async a=>({base:await amount(a.base,f.baseMint,a.owner.publicKey),
  quote:await amount(a.quote,f.quoteMint,a.owner.publicKey)})));
}
async function footprint(keys){
 fail(new Set(keys.map(pk)).size===keys.length,"Aliased footprint");
 const r=await rpc.getMultipleAccountsInfoAndContext(keys,{commitment:"finalized"});
 fail(r.value.every(Boolean),"Missing allocated account");
 return {slot:r.context.slot,bytes:r.value.reduce((n,a)=>n+a.data.length,0),
  lamports:r.value.reduce((n,a)=>n+a.lamports,0),accounts:keys.map((k,i)=>({address:pk(k),owner:pk(r.value[i].owner),
   bytes:r.value[i].data.length,lamports:r.value[i].lamports,dataSha256:hash(r.value[i].data)}))};
}
// Independent funded layout-4 ASK/BID regression.
async function main(){
 const endpoint=new URL(process.env.SOLANA_RPC_URL||"http://127.0.0.1:8899");
 fail(endpoint.protocol==="http:"&&endpoint.hostname==="127.0.0.1"&&endpoint.port&&endpoint.pathname==="/"&&!endpoint.username&&!endpoint.password&&!endpoint.search&&!endpoint.hash&&process.env.M84_OFFLINE_FIXTURE==="1","Explicit isolated offline fixture required");
 url=endpoint.href;
 rpc=new Connection(url,{commitment:"confirmed",disableRetryOnRateLimit:true,fetch:(input,init)=>fetch(input,{...init,signal:AbortSignal.timeout(10000),redirect:"error"})});
 const head=execFileSync("git",["-C","..","rev-parse","HEAD"],{encoding:"utf8"}).trim();
 fail(head===process.env.HYBRID_BENCHMARK_COMMIT,"Wrong source head");
 const dir=resolve(".m84-evidence");await mkdir(dir,{recursive:true,mode:0o700});
 const report={kind:"m86-integrated-mixed-feature-regression",head,mode,...(fourLeg?{defaultFourLeg:true,seats,passiveLegs}:{}),run:process.env.GITHUB_RUN_ID,genesis:await rpc.getGenesisHash(),
 toolchain:{node:process.version,solana:execFileSync("solana",["--version"],{encoding:"utf8"}).trim(),rust:execFileSync("rustc",["--version"],{encoding:"utf8"}).trim(),surfpool:execFileSync("surfpool",["--version"],{encoding:"utf8"}).trim(),surfpoolSha256:process.env.M84_SURFPOOL_SHA256},receipts:[],rejections:[],complete:false};
 checkpoint=async()=>{const path=join(dir,"m86-hot-mixed.json");await writeFile(path+".next",json(report),{mode:0o600});await rename(path+".next",path);};
 try{
 report.build=await deploy(H,process.env.HYBRID_SBF_PATH);
 key=fixtureKeyFactory(Keypair,{selection:fourLeg?8:5,trial:0,offline:true});
 const f={makers:indices.map(()=>key()),taker:key(),payer:key(),baseMint:key().publicKey,quoteMint:key().publicKey};
 for(const actor of [f.payer,f.taker,...f.makers]){
  const sig=await rpc.requestAirdrop(actor.publicKey,2000000000);await waitForFinalized(rpc,sig,{receiptRequired:false});
 }
 for(const mint of [f.baseMint,f.quoteMint]){const data=classicMintBytes(f.payer.publicKey);data.writeBigUInt64LE(mintSupply,36);await seed(mint,T,data);}
 if(process.env.M86_NATIVE_LEGACY_SMOKE==="1"){
  report.legacySmoke=[];
  for(const opcode of [0,1,2,3,4,5,10,22]){
   const {blockhash}=await rpc.getLatestBlockhash("confirmed");
   const data=Buffer.from(opcode===5?[5,1,1]:opcode===22?[22,0,1]:[opcode]);
   const tx=new VersionedTransaction(new TransactionMessage({payerKey:f.payer.publicKey,recentBlockhash:blockhash,
    instructions:[ix(H,[],data)]}).compileToV0Message());
   tx.sign([f.payer]);
   const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
   if(opcode<=3){
    fail(sim.value.err===null,"Legacy diagnostic rejected "+opcode+" "+JSON.stringify(sim.value.err));
    const signature=await rpc.sendRawTransaction(tx.serialize(),{maxRetries:0,skipPreflight:false});
    const receipt=await waitForFinalized(rpc,signature);
    fail(receipt?.meta?.err===null,"Legacy diagnostic failed "+opcode);
    report.legacySmoke.push({opcode,signature,computeUnits:receipt.meta.computeUnitsConsumed});
   }else{
    fail(JSON.stringify(sim.value.err)===JSON.stringify({InstructionError:[0,"NotEnoughAccountKeys"]}),"Legacy missing-account error mismatch "+opcode+" "+JSON.stringify(sim.value.err));
    report.legacySmoke.push({opcode,rejection:sim.value.err});
   }
  }
  await checkpoint();
 }

 // Separate legacy fixture: initialize a signed zero-filled market and canonical book.
 // Every custody/order mutation below is a signed, finalized program instruction.
 if(process.env.M86_NATIVE_LEGACY_SMOKE==="1"){
  const legacy=key(),mk=legacy.publicKey,maker=f.makers[0],owner=maker.publicKey;
  const baseMint=key().publicKey,quoteMint=key().publicKey;
  const pda=(label,...parts)=>PublicKey.findProgramAddressSync([Buffer.from(label),bytes(mk),...parts],H)[0];
  const askOwner=pda("ask-owner-page",u32(0)),bidOwner=pda("bid-owner-page",u32(0));
  const custody=pda("custody"),balance=pda("maker-balance",bytes(owner)),authority=pda("vault-authority");
  const ask=pda("ask-page",u32(0)),bid=pda("bid-page",u32(0));
  const bv=key().publicKey,qv=key().publicKey,bs=key().publicKey,qs=key().publicKey;
  for(const mint of [baseMint,quoteMint]){const data=classicMintBytes(f.payer.publicKey);data.writeBigUInt64LE(2100n,36);await seed(mint,T,data);}
  await seed(mk,H,Buffer.alloc(marketBytes(askOwner,bidOwner).length));
  for(const [address,mint,who,value] of [[bv,baseMint,authority,0n],[qv,quoteMint,authority,0n],[bs,baseMint,owner,1000n],[qs,quoteMint,owner,1000n]])await seed(address,T,classicTokenBytes(mint,who,value));
  const evidence={receipts:[]};
  report.legacyLifecycle=evidence;
  const run=(stage,keys,data,signers=[])=>send(evidence,stage,mk,H,[ix(H,keys,data)],f.payer,signers);
  await run("legacy-market-init",[meta(mk,true,true),meta(custody,true),meta(f.payer.publicKey,true,true),meta(baseMint),meta(quoteMint),meta(bv),meta(qv),meta(SYS),meta(T),meta(ask,true),meta(askOwner,true),meta(bid,true),meta(bidOwner,true)],Buffer.from([47,6,6]),[legacy]);
  for(const address of [ask,askOwner,bid,bidOwner]){const account=await rpc.getAccountInfo(address,"finalized");fail(account?.owner.equals(H)&&account.data.readUInt16LE(0)===0,"Legacy canonical head initialization failed");}
  await run("legacy-maker",[meta(mk),meta(custody),meta(balance,true),meta(owner,false,true),meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.from([12]),[maker]);
  const transfer=async(op,asset,value)=>{
   const vault=asset?qv:bv, wallet=asset?qs:bs,mint=asset?quoteMint:baseMint;
   const keys=[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true)];
   keys.push(...(op===13?[meta(wallet,true),meta(vault,true),meta(mint),meta(T)]:[meta(vault,true),meta(wallet,true),meta(mint),meta(authority),meta(T)]));
   await run("legacy-collateral",keys,Buffer.concat([Buffer.from([op,asset]),u64(value)]),[maker]);
  };
  const snapshot=async()=>Promise.all([mk,custody,balance,ask,askOwner,bid,bidOwner,bv,qv,bs,qs].map(async k=>hash((await rpc.getAccountInfo(k,"finalized")).data)));
  await transfer(13,0,100n);await transfer(13,1,100n);
  const before=await snapshot();
  const orderKeys=(side)=>[meta(mk,true),meta(side?bid:ask,true),meta(side?bidOwner:askOwner,true),meta(balance,true),meta(owner,false,true)];
  for(const side of [0,1]){
   await run("legacy-place",orderKeys(side),Buffer.concat([Buffer.from([side?8:6]),u128(Q),u128(Q),u64(10n)]),[maker]);
   const page=await rpc.getAccountInfo(side?bid:ask,"finalized");
   fail(page.data.readUInt16LE(0)===1,"Legacy order missing");
   await run("legacy-cancel",orderKeys(side),Buffer.concat([Buffer.from([side?9:7]),u64(BigInt(side+1))]),[maker]);
  }
  const after=await snapshot();
  fail(before.slice(1).every((v,i)=>v===after[i+1]),"Legacy cancellation did not restore collateral and pages");
  await transfer(14,0,100n);await transfer(14,1,100n);
  for(const [address,mint,who,value] of [[bv,baseMint,authority,0n],[qv,quoteMint,authority,0n],[bs,baseMint,owner,1000n],[qs,quoteMint,owner,1000n]])fail(await amount(address,mint,who)===value,"Legacy wallet conservation failed");
  // Fund both sides again, then execute real legacy BUY and SELL fills.
  await transfer(13,0,100n);await transfer(13,1,100n);
  const tb=key().publicKey,tq=key().publicKey,taker=f.taker.publicKey;
  await seed(tb,T,classicTokenBytes(baseMint,taker,1000n));
  await seed(tq,T,classicTokenBytes(quoteMint,taker,1000n));
  for(const side of [0,1]){
   await run("legacy-settlement-place",orderKeys(side),Buffer.concat([Buffer.from([side?8:6]),u128(Q),u128(Q),u64(10n)]),[maker]);
   const keys=[meta(mk,true),meta(custody,true),meta(side?bid:ask,true),meta(side?bidOwner:askOwner,true),meta(taker,false,true),meta(side?tb:tq,true),meta(side?tq:tb,true),meta(side?bv:qv,true),meta(side?qv:bv,true),meta(authority),meta(T),meta(balance,true)];
   await run("legacy-settlement-fill",keys,Buffer.concat([Buffer.from([side?17:15]),u64(10n),u64(10n)]),[f.taker]);
   fail((await rpc.getAccountInfo(side?bid:ask,"finalized")).data.readUInt16LE(0)===0,"Legacy fill did not remove order");
   fail(await amount(tb,baseMint,taker)===(side?1000n:1010n)&&await amount(tq,quoteMint,taker)===(side?1000n:990n),"Legacy fill wallet mismatch");
  }
  await transfer(14,0,100n);await transfer(14,1,100n);
  for(const [address,mint,who,value] of [[bv,baseMint,authority,0n],[qv,quoteMint,authority,0n],[bs,baseMint,owner,1000n],[qs,quoteMint,owner,1000n]])fail(await amount(address,mint,who)===value,"Legacy settlement conservation failed");
  const pool=pda("passive-pool"),reserve=pda("lazy-reserve"),nonce=u64(1n),position=pda("passive-position",bytes(owner),nonce);
  await run("legacy-pool-init",[meta(mk,true),meta(custody),meta(pool,true),meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.from([19]));
  const guard=[meta(pool),meta(reserve),meta(bv),meta(qv)];
  const lpPrefix=[meta(mk),meta(custody),meta(pool,true),meta(position,true),meta(owner,true,true)];
  await run("legacy-lp-open",[...lpPrefix,meta(bs,true),meta(qs,true),meta(bv,true),meta(qv,true),meta(baseMint),meta(quoteMint),meta(T),meta(SYS),...guard],Buffer.concat([Buffer.from([20]),nonce,u128(Q/2n),u128(2n*Q),u128(1000n),u64(500n),u64(500n)]),[maker]);
  fail(await amount(bv,baseMint,authority)===500n&&await amount(qv,quoteMint,authority)===500n,"Legacy LP funding mismatch");
  const closeKeys=[...lpPrefix,meta(bv,true),meta(qv,true),meta(bs,true),meta(qs,true),meta(baseMint),meta(quoteMint),meta(authority),meta(T),...guard];
  await run("legacy-lp-partial",closeKeys,Buffer.concat([Buffer.from([21]),nonce,u64(1n),u128(500n)]),[maker]);
  fail(await amount(bv,baseMint,authority)===250n&&await amount(qv,quoteMint,authority)===250n,"Legacy partial redemption mismatch");
  await run("legacy-lp-close",closeKeys,Buffer.concat([Buffer.from([21]),nonce,u64(2n),u128(500n)]),[maker]);
  fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n&&await amount(bs,baseMint,owner)===1000n&&await amount(qs,quoteMint,owner)===1000n,"Legacy LP redemption conservation failed");
  evidence.lpRejections=[];
  const lpSnapshot=async(extra=[])=>Promise.all([mk,custody,pool,position,bv,qv,bs,qs,balance,ask,askOwner,bid,bidOwner,tb,tq,...extra].map(async address=>{const a=await rpc.getAccountInfo(address,"finalized");return a?{owner:pk(a.owner),lamports:a.lamports,data:hash(a.data)}:null;}));
  const rejectLP=async(name,keys,data,signer,extra=[],results=evidence.lpRejections)=>{
   const before=await lpSnapshot(extra),{blockhash}=await rpc.getLatestBlockhash("confirmed");
   const tx=new VersionedTransaction(new TransactionMessage({payerKey:f.payer.publicKey,recentBlockhash:blockhash,instructions:[ix(H,keys,data)]}).compileToV0Message());
   tx.sign([f.payer,signer]);
   const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
   fail(sim.value.err!==null,"Legacy LP rejection unexpectedly succeeded "+name);
   const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
   const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true}),reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:sim.value.err})});
   const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market:mk,bs58,expectedError:sim.value.err});
   fail(JSON.stringify(before)===JSON.stringify(await lpSnapshot(extra)),"Legacy rejection changed state "+name);
   const successfulTokenCpis=(receipt.meta.logMessages??[]).filter(l=>l==="Program "+pk(T)+" success").length;
   if(name==="hybrid-late-input-limit")fail(successfulTokenCpis===4,"Hybrid rejection did not execute both settlement legs");
   results.push({name,error:sim.value.err,...proof,successfulTokenCpis,rollbackSha256:hash(Buffer.from(JSON.stringify(before)))});
  };
  await rejectLP("closed-position-replay",closeKeys,Buffer.concat([Buffer.from([21]),nonce,u64(2n),u128(500n)]),maker);
  const wrongOwnerKeys=closeKeys.slice();wrongOwnerKeys[4]=meta(taker,true,true);
  await rejectLP("wrong-position-owner",wrongOwnerKeys,Buffer.concat([Buffer.from([21]),nonce]),f.taker);
  const genesis=Buffer.alloc(32,7);
  await run("legacy-reserve-init",[meta(mk,false,true),meta(custody),meta(reserve,true),meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.concat([Buffer.from([39]),genesis]),[legacy]);
  const reserveState=await rpc.getAccountInfo(reserve,"finalized");
  fail(reserveState?.owner.equals(H)&&reserveState.data.readBigUInt64LE(80)===0n,"Legacy initial epoch counter mismatch");
  const epoch=pda("frozen-epoch",u64(reserveState.data.readBigUInt64LE(80)));
  await run("legacy-epoch-deposit",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(bs,true),meta(bv,true),meta(baseMint),meta(T),...guard],Buffer.concat([Buffer.from([13,0]),u64(10n)]),[maker]);
  await run("legacy-epoch-place",orderKeys(0),Buffer.concat([Buffer.from([6]),u128(Q),u128(Q),u64(10n)]),[maker]);
  await run("legacy-epoch-seal",[meta(mk,true),meta(custody,true),meta(reserve,true),meta(epoch,true),meta(ask,true),meta(askOwner,true),meta(taker,false,true),meta(tq,true),meta(tb,true),meta(qv,true),meta(bv,true),meta(quoteMint),meta(baseMint),meta(authority),meta(T),meta(f.payer.publicKey,true,true),meta(SYS),...guard],Buffer.concat([Buffer.from([41]),u64(10n),u64(10n)]),[f.taker]);
  const claim=Buffer.concat([genesis,u32(0),u64(10n),...[10n,0n,0n,10n,0n,0n].map(u64),Buffer.from([0])]);
  await run("legacy-claim-preflight",[meta(mk),meta(epoch),meta(balance),meta(owner,false,true)],Buffer.concat([Buffer.from([38]),claim]),[maker]);
  await run("legacy-claim-payout",[meta(mk),meta(epoch,true),meta(balance,true),meta(owner,false,true),meta(custody),meta(reserve,true),meta(qv,true),meta(qs,true),meta(quoteMint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([40]),claim]),[maker]);
  fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n&&await amount(bs,baseMint,owner)===990n&&await amount(qs,quoteMint,owner)===1010n&&await amount(tb,baseMint,taker)===1010n&&await amount(tq,quoteMint,taker)===990n,"Legacy epoch payout conservation failed");
  const bidReserve=await rpc.getAccountInfo(reserve,"finalized");
  fail(bidReserve.data.readBigUInt64LE(80)===1n,"Legacy epoch counter did not advance");
  const bidEpoch=pda("frozen-epoch",u64(1n));
  await run("legacy-bid-epoch-deposit",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(qs,true),meta(qv,true),meta(quoteMint),meta(T),...guard],Buffer.concat([Buffer.from([13,1]),u64(10n)]),[maker]);
  await run("legacy-bid-epoch-place",orderKeys(1),Buffer.concat([Buffer.from([8]),u128(Q),u128(Q),u64(10n)]),[maker]);
  await run("legacy-bid-epoch-seal",[meta(mk,true),meta(custody,true),meta(reserve,true),meta(bidEpoch,true),meta(bid,true),meta(bidOwner,true),meta(taker,false,true),meta(tq,true),meta(tb,true),meta(qv,true),meta(bv,true),meta(quoteMint),meta(baseMint),meta(authority),meta(T),meta(f.payer.publicKey,true,true),meta(SYS),meta(balance,true),...guard],Buffer.concat([Buffer.from([42]),u64(10n),u64(10n)]),[f.taker]);
  const bidClaim=Buffer.concat([genesis,u32(0),u64(10n),...[0n,10n,10n,0n,0n,0n].map(u64),Buffer.from([0])]);
  await run("legacy-bid-claim-preflight",[meta(mk),meta(bidEpoch),meta(balance),meta(owner,false,true)],Buffer.concat([Buffer.from([38]),bidClaim]),[maker]);
  await run("legacy-bid-claim-payout",[meta(mk),meta(bidEpoch,true),meta(balance,true),meta(owner,false,true),meta(custody),meta(reserve,true),meta(bv,true),meta(bs,true),meta(baseMint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([40]),bidClaim]),[maker]);
  fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n&&await amount(bs,baseMint,owner)===1000n&&await amount(qs,quoteMint,owner)===1000n&&await amount(tb,baseMint,taker)===1000n&&await amount(tq,quoteMint,taker)===1000n,"Legacy BID epoch payout conservation failed");
  evidence.claimRejections=[];
  for(const [ep,payload,vault,wallet,mint] of [[epoch,claim,qv,qs,quoteMint],[bidEpoch,bidClaim,bv,bs,baseMint]]){
   await rejectLP("duplicate-claim-"+pk(ep),[meta(mk),meta(ep,true),meta(balance,true),meta(owner,false,true),meta(custody),meta(reserve,true),meta(vault,true),meta(wallet,true),meta(mint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([40]),payload]),maker,[reserve,epoch,bidEpoch],evidence.claimRejections);
  }
  // Two equal-weight makers: independently reconstruct both leaves and sibling proofs.
  const second=f.makers[1],owner2=second.publicKey,balance2=pda("maker-balance",bytes(owner2)),bs2=key().publicKey,qs2=key().publicKey;
  // The initial mint supply includes the second maker’s 100 atoms per asset.
  await seed(bs2,T,classicTokenBytes(baseMint,owner2,100n));
  await seed(qs2,T,classicTokenBytes(quoteMint,owner2,100n));
  await run("legacy-second-maker",[meta(mk),meta(custody),meta(balance2,true),meta(owner2,false,true),meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.from([12]),[second]);
  for(const [who,bal,wallet,signer] of [[owner,balance,bs,maker],[owner2,balance2,bs2,second]]){
   await run("legacy-two-maker-deposit",[meta(mk),meta(custody,true),meta(bal,true),meta(who,false,true),meta(wallet,true),meta(bv,true),meta(baseMint),meta(T),...guard],Buffer.concat([Buffer.from([13,0]),u64(10n)]),[signer]);
   await run("legacy-two-maker-place",[meta(mk,true),meta(ask,true),meta(askOwner,true),meta(bal,true),meta(who,false,true)],Buffer.concat([Buffer.from([6]),u128(Q),u128(Q),u64(10n)]),[signer]);
  }
  const twoEpoch=pda("frozen-epoch",u64(2n));
  await run("legacy-two-maker-seal",[meta(mk,true),meta(custody,true),meta(reserve,true),meta(twoEpoch,true),meta(ask,true),meta(askOwner,true),meta(taker,false,true),meta(tq,true),meta(tb,true),meta(qv,true),meta(bv,true),meta(quoteMint),meta(baseMint),meta(authority),meta(T),meta(f.payer.publicKey,true,true),meta(SYS),...guard],Buffer.concat([Buffer.from([41]),u64(20n),u64(20n)]),[f.taker]);
  const digest=parts=>createHash("sha256").update(Buffer.concat(parts)).digest();
  const totals=[20n,0n,0n,20n,0n,0n],allocation=[10n,0n,0n,10n,0n,0n];
  const commitment=digest([Buffer.from("HYBRID_LAZY_PUBKEY_EPOCH_V1\0"),bytes(mk),bytes(H),genesis,u64(2n),u128(Q),Buffer.from([0]),u32(2),u32(0),bytes(owner),u64(10n),u32(1),bytes(owner2),u64(10n),...totals.map(u64)]);
  const leaves=[owner,owner2].map((who,i)=>digest([Buffer.from("HYBRID_MAKER_PUBKEY_CLAIM_V1\0"),commitment,u32(i),bytes(who),u64(10n),...allocation.map(u64)]));
  const sealed=await rpc.getAccountInfo(twoEpoch,"finalized");
  fail(sealed?.owner.equals(H)&&sealed.data.readUInt32LE(232)===2,"Legacy two-maker epoch header mismatch");
  const root=digest([Buffer.from("HYBRID_MAKER_PUBKEY_NODE_V1\0"),...leaves]);
  fail(sealed.data.subarray(168,200).equals(commitment),"Independent epoch commitment mismatch");
  fail(sealed.data.subarray(200,232).equals(root),"Independent Merkle root mismatch");
  evidence.twoMakerProof={epoch:pk(twoEpoch),commitment:commitment.toString("hex"),root:root.toString("hex"),leaves:leaves.map(x=>x.toString("hex"))};
  for(const [i,who,bal,wallet,signer] of [[1,owner2,balance2,qs2,second],[0,owner,balance,qs,maker]]){
   const payload=Buffer.concat([genesis,u32(i),u64(10n),...allocation.map(u64),Buffer.from([1]),leaves[1-i]]);
   await run("legacy-two-maker-preflight",[meta(mk),meta(twoEpoch),meta(bal),meta(who,false,true)],Buffer.concat([Buffer.from([38]),payload]),[signer]);
   await run("legacy-two-maker-payout",[meta(mk),meta(twoEpoch,true),meta(bal,true),meta(who,false,true),meta(custody),meta(reserve,true),meta(qv,true),meta(wallet,true),meta(quoteMint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([40]),payload]),[signer]);
  }
  fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n&&await amount(bs,baseMint,owner)===990n&&await amount(qs,quoteMint,owner)===1010n&&await amount(bs2,baseMint,owner2)===90n&&await amount(qs2,quoteMint,owner2)===110n&&await amount(tb,baseMint,taker)===1020n&&await amount(tq,quoteMint,taker)===980n,"Legacy two-maker payout conservation failed");
  evidence.pageLifecycle=[];
  for(const side of [0,1]){
   const label=side?"bid":"ask",head=side?bid:ask,headOwner=side?bidOwner:askOwner;
   const tail=pda(label+"-page",u32(1)),tailOwner=pda(label+"-owner-page",u32(1));
   const keys=[meta(mk,true,true),meta(head,true),meta(headOwner,true),meta(tail,true),meta(tailOwner,true)];
   await run("legacy-page-recreate",[...keys,meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.from([28,side]),[legacy]);
   await run("legacy-page-attach",keys,Buffer.from([29,side]),[legacy]);
   const vault=side?qv:bv,wallet=side?qs:bs,mint=side?quoteMint:baseMint;
   await run("legacy-page-deposit",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(wallet,true),meta(vault,true),meta(mint),meta(T),...guard],Buffer.concat([Buffer.from([13,side]),u64(20n)]),[maker]);
   const makerKeys=[meta(mk,true),...keys.slice(1),meta(balance,true),meta(owner,false,true)];
   for(const page of [0,1])await run("legacy-page-place",makerKeys,Buffer.concat([Buffer.from([30,side,page]),u128(Q),u128(Q),u64(10n)]),[maker]);
   for(const address of [head,tail])fail((await rpc.getAccountInfo(address,"finalized")).data.readUInt16LE(0)===1,"Legacy linked order missing");
   for(const [page,address] of [[1,tail],[0,head]]){
    const state=await rpc.getAccountInfo(address,"finalized");
    const sequence=state.data.readBigUInt64LE(16+40);
    await run("legacy-page-cancel",makerKeys,Buffer.concat([Buffer.from([31,side,page]),u64(sequence)]),[maker]);
   }
   await run("legacy-page-detach",keys,Buffer.from([32,side]),[legacy]);
   await run("legacy-page-reattach",keys,Buffer.from([29,side]),[legacy]);
   for(const page of [0,1])await run("legacy-page-replace",makerKeys,Buffer.concat([Buffer.from([30,side,page]),u128(Q),u128(Q),u64(10n)]),[maker]);
   const takerBaseBefore=await amount(tb,baseMint,taker),takerQuoteBefore=await amount(tq,quoteMint,taker);
   const fillKeys=[meta(mk,true),meta(custody,true),meta(taker,false,true),meta(side?tb:tq,true),meta(side?tq:tb,true),meta(side?bv:qv,true),meta(side?qv:bv,true),meta(authority),meta(T),...keys.slice(1),meta(balance,true),...guard];
   await run("legacy-page-fill",fillKeys,Buffer.concat([Buffer.from([side?25:23,2]),u64(20n),u64(20n)]),[f.taker]);
   fail(await amount(tb,baseMint,taker)===takerBaseBefore+(side?-20n:20n)&&await amount(tq,quoteMint,taker)===takerQuoteBefore+(side?20n:-20n),"Legacy multipage fill wallet mismatch");
   for(const address of [head,tail])fail((await rpc.getAccountInfo(address,"finalized")).data.readUInt16LE(0)===0,"Legacy multipage fill left orders");
   // ASK compaction preserves two linked pages; BID compaction retires the tail.
   const headState=await rpc.getAccountInfo(head,"finalized");
   fail(headState.data.readUInt32LE(10)===(side?0xffffffff:1),"Unexpected post-fill page links");
   if(!side)await run("legacy-page-post-fill-detach",keys,Buffer.from([32,side]),[legacy]);
   await run("legacy-page-close",[meta(mk,true),meta(tail,true),meta(tailOwner,true)],Buffer.concat([Buffer.from([27,side]),u32(1)]));
   fail(!(await rpc.getAccountInfo(tail,"finalized"))&&!(await rpc.getAccountInfo(tailOwner,"finalized")),"Legacy tail rent reclamation failed");
   await run("legacy-page-withdraw",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(side?bv:qv,true),meta(side?bs:qs,true),meta(side?baseMint:quoteMint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([14,1-side]),u64(20n)]),[maker]);
   fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n,"Legacy page collateral not restored");
   evidence.pageLifecycle.push({side,tail:pk(tail),tailOwner:pk(tailOwner)});
  }
  // Distinct maker per tick; independently derive both single-leaf epochs.
  const tail=pda("ask-page",u32(1)),tailOwner=pda("ask-owner-page",u32(1));
  const linked=[meta(mk,true,true),meta(ask,true),meta(askOwner,true),meta(tail,true),meta(tailOwner,true)];
  await run("legacy-two-tick-recreate",[...linked,meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.from([28,0]),[legacy]);
  await run("legacy-two-tick-attach",linked,Buffer.from([29,0]),[legacy]);
  const rows=[[owner,balance,bs,qs,maker,Q,10n],[owner2,balance2,bs2,qs2,second,2n*Q,40n]];
  for(const [i,[who,bal,source,dest,signer,tick,quote]] of rows.entries()){
   await run("legacy-two-tick-deposit",[meta(mk),meta(custody,true),meta(bal,true),meta(who,false,true),meta(source,true),meta(bv,true),meta(baseMint),meta(T),...guard],Buffer.concat([Buffer.from([13,0]),u64(10n)]),[signer]);
   await run("legacy-two-tick-place",[meta(mk,true),...linked.slice(1),meta(bal,true),meta(who,false,true)],Buffer.concat([Buffer.from([30,0,i]),u128(tick*tick/Q),u128(tick),u64(10n)]),[signer]);
  }
  const nextId=(await rpc.getAccountInfo(reserve,"finalized")).data.readBigUInt64LE(80);
  const epochs=[nextId,nextId+1n].map(id=>pda("frozen-epoch",u64(id)));
  const sealKeys=[meta(mk,true),meta(custody,true),meta(reserve,true),...epochs.map(ep=>meta(ep,true)),...linked.slice(1),meta(taker,false,true),meta(tq,true),meta(tb,true),meta(qv,true),meta(bv,true),meta(quoteMint),meta(baseMint),meta(authority),meta(T),meta(f.payer.publicKey,true,true),meta(SYS),meta(balance),meta(balance2),...guard];
  const baseBefore=await amount(tb,baseMint,taker),quoteBefore=await amount(tq,quoteMint,taker);
  await run("legacy-two-tick-seal",sealKeys,Buffer.concat([Buffer.from([45]),u64(20n),u64(50n)]),[f.taker]);
  fail(await amount(tb,baseMint,taker)===baseBefore+20n&&await amount(tq,quoteMint,taker)===quoteBefore-50n,"Two-tick taker conservation failed");
  evidence.twoTickProof=[];
  for(const i of [1,0]){
   const [who,bal,source,dest,signer,tick,quote]=rows[i],ep=epochs[i],id=nextId+BigInt(i);
   const amounts=[10n,0n,0n,quote,0n,0n];
   const commitment=digest([Buffer.from("HYBRID_LAZY_PUBKEY_EPOCH_V1\0"),bytes(mk),bytes(H),genesis,u64(id),u128(tick),Buffer.from([0]),u32(1),u32(0),bytes(who),u64(10n),...amounts.map(u64)]);
   const root=digest([Buffer.from("HYBRID_MAKER_PUBKEY_CLAIM_V1\0"),commitment,u32(0),bytes(who),u64(10n),...amounts.map(u64)]);
   const sealed=await rpc.getAccountInfo(ep,"finalized");
   fail(sealed?.data.subarray(168,200).equals(commitment)&&sealed.data.subarray(200,232).equals(root),"Two-tick independent proof mismatch");
   const payload=Buffer.concat([genesis,u32(0),u64(10n),...amounts.map(u64),Buffer.from([0])]);
   const before=await amount(dest,quoteMint,who);
   await run("legacy-two-tick-preflight",[meta(mk),meta(ep),meta(bal),meta(who,false,true)],Buffer.concat([Buffer.from([38]),payload]),[signer]);
   await run("legacy-two-tick-payout",[meta(mk),meta(ep,true),meta(bal,true),meta(who,false,true),meta(custody),meta(reserve,true),meta(qv,true),meta(dest,true),meta(quoteMint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([40]),payload]),[signer]);
   fail(await amount(dest,quoteMint,who)===before+quote,"Two-tick maker payout mismatch");
   evidence.twoTickProof.push({epoch:pk(ep),root:root.toString("hex")});
  }
  fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n,"Two-tick vault conservation failed");
  {
  // BID mirror: descending price order, quote collateral and base claims.
  const tail=pda("bid-page",u32(1)),tailOwner=pda("bid-owner-page",u32(1));
  const linked=[meta(mk,true,true),meta(bid,true),meta(bidOwner,true),meta(tail,true),meta(tailOwner,true)];
  await run("legacy-two-tick-bid-recreate",[...linked,meta(f.payer.publicKey,true,true),meta(SYS)],Buffer.from([28,1]),[legacy]);
  await run("legacy-two-tick-bid-attach",linked,Buffer.from([29,1]),[legacy]);
  const rows=[[owner,balance,qs,bs,maker,2n*Q,40n],[owner2,balance2,qs2,bs2,second,Q,10n]];
  for(const [i,[who,bal,source,dest,signer,tick,quote]] of rows.entries()){
   await run("legacy-two-tick-bid-deposit",[meta(mk),meta(custody,true),meta(bal,true),meta(who,false,true),meta(source,true),meta(qv,true),meta(quoteMint),meta(T),...guard],Buffer.concat([Buffer.from([13,1]),u64(quote)]),[signer]);
   await run("legacy-two-tick-bid-place",[meta(mk,true),...linked.slice(1),meta(bal,true),meta(who,false,true)],Buffer.concat([Buffer.from([30,1,i]),u128(tick*tick/Q),u128(tick),u64(10n)]),[signer]);
  }
  const nextId=(await rpc.getAccountInfo(reserve,"finalized")).data.readBigUInt64LE(80);
  const epochs=[nextId,nextId+1n].map(id=>pda("frozen-epoch",u64(id)));
  const sealKeys=[meta(mk,true),meta(custody,true),meta(reserve,true),...epochs.map(ep=>meta(ep,true)),...linked.slice(1),meta(taker,false,true),meta(tq,true),meta(tb,true),meta(qv,true),meta(bv,true),meta(quoteMint),meta(baseMint),meta(authority),meta(T),meta(f.payer.publicKey,true,true),meta(SYS),meta(balance,true),meta(balance2,true),...guard];
  const baseBefore=await amount(tb,baseMint,taker),quoteBefore=await amount(tq,quoteMint,taker);
  await run("legacy-two-tick-bid-seal",sealKeys,Buffer.concat([Buffer.from([44]),u64(20n),u64(50n)]),[f.taker]);
  fail(await amount(tb,baseMint,taker)===baseBefore-20n&&await amount(tq,quoteMint,taker)===quoteBefore+50n,"Two-tick taker conservation failed");
  evidence.twoTickBidProof=[];
  for(const i of [1,0]){
   const [who,bal,source,dest,signer,tick,quote]=rows[i],ep=epochs[i],id=nextId+BigInt(i);
   const amounts=[0n,10n,quote,0n,0n,0n];
   const commitment=digest([Buffer.from("HYBRID_LAZY_PUBKEY_EPOCH_V1\0"),bytes(mk),bytes(H),genesis,u64(id),u128(tick),Buffer.from([1]),u32(1),u32(0),bytes(who),u64(10n),...amounts.map(u64)]);
   const root=digest([Buffer.from("HYBRID_MAKER_PUBKEY_CLAIM_V1\0"),commitment,u32(0),bytes(who),u64(10n),...amounts.map(u64)]);
   const sealed=await rpc.getAccountInfo(ep,"finalized");
   fail(sealed?.data.subarray(168,200).equals(commitment)&&sealed.data.subarray(200,232).equals(root),"Two-tick independent proof mismatch");
   const payload=Buffer.concat([genesis,u32(0),u64(10n),...amounts.map(u64),Buffer.from([0])]);
   const before=await amount(dest,baseMint,who);
   await run("legacy-two-tick-bid-preflight",[meta(mk),meta(ep),meta(bal),meta(who,false,true)],Buffer.concat([Buffer.from([38]),payload]),[signer]);
   await run("legacy-two-tick-bid-payout",[meta(mk),meta(ep,true),meta(bal,true),meta(who,false,true),meta(custody),meta(reserve,true),meta(bv,true),meta(dest,true),meta(baseMint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([40]),payload]),[signer]);
   fail(await amount(dest,baseMint,who)===before+10n,"Two-tick maker payout mismatch");
   evidence.twoTickBidProof.push({epoch:pk(ep),root:root.toString("hex")});
  }
  fail(await amount(bv,baseMint,authority)===0n&&await amount(qv,quoteMint,authority)===0n,"Two-tick vault conservation failed");
  }
  // Active BUY at the live edge, followed by a passive exact-in BUY.
  {
   const tail=pda("ask-page",u32(1)),tailOwner=pda("ask-owner-page",u32(1));
   const linked=[meta(mk,true,true),meta(ask,true),meta(askOwner,true),meta(tail,true),meta(tailOwner,true)];
   const headState=await rpc.getAccountInfo(ask,"finalized");
   if(headState.data.readUInt32LE(10)===1)await run("legacy-hybrid-detach",linked,Buffer.from([32,0]),[legacy]);
   const nonce2=u64(2n),pos=pda("passive-position",bytes(owner),nonce2);
   await run("legacy-hybrid-lp-open",[meta(mk),meta(custody),meta(pool,true),meta(pos,true),meta(owner,true,true),meta(bs,true),meta(qs,true),meta(bv,true),meta(qv,true),meta(baseMint),meta(quoteMint),meta(T),meta(SYS),...guard],Buffer.concat([Buffer.from([20]),nonce2,u128(Q/2n),u128(2n*Q),u128(1000n),u64(500n),u64(500n)]),[maker]);
   await run("legacy-hybrid-deposit",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(bs,true),meta(bv,true),meta(baseMint),meta(T),...guard],Buffer.concat([Buffer.from([13,0]),u64(10n)]),[maker]);
   await run("legacy-hybrid-place",[meta(mk,true),meta(ask,true),meta(askOwner,true),meta(balance,true),meta(owner,false,true)],Buffer.concat([Buffer.from([6]),u128(Q),u128(Q),u64(10n)]),[maker]);
   const header=(await rpc.getAccountInfo(mk,"finalized")).data;
   const keys=[meta(mk,true),meta(custody,true),meta(pool,true),meta(taker,false,true),meta(tb,true),meta(tq,true),meta(bv,true),meta(qv,true),meta(baseMint),meta(quoteMint),meta(authority),meta(T),meta(pos,true),meta(reserve),meta(ask,true),meta(askOwner,true),meta(balance,true)];
   const legs=Buffer.concat([Buffer.from([23,0]),u64(10n),u64(10n),Buffer.from([0,0,1]),Buffer.from([35,0]),u64(20n),u64(1n),Buffer.from([100,0,1])]);
   const route=(limit)=>Buffer.concat([Buffer.from([46,2,1,1]),legs,header.subarray(48,64),header.subarray(32,40),u64(1n),u64(limit),u64(11n)]);
   evidence.hybridRejections=[];
   await rejectLP("hybrid-late-input-limit",keys,route(1n),f.taker,[pos,reserve],evidence.hybridRejections);
   const beforeBase=await amount(tb,baseMint,taker),beforeQuote=await amount(tq,quoteMint,taker);
   await run("legacy-hybrid-buy",keys,route(30n),[f.taker]);
   const received=(await amount(tb,baseMint,taker))-beforeBase,spent=beforeQuote-(await amount(tq,quoteMint,taker));
   fail(received>10n&&spent>10n&&spent<=30n,"Legacy hybrid did not execute both legs");
   fail((await rpc.getAccountInfo(ask,"finalized")).data.readUInt16LE(0)===0,"Legacy hybrid active fill missing");
   evidence.hybridRoute={received:String(received),spent:String(spent)};
   // Mirror the route against the new live price, using the same funded LP.
   const live=(await rpc.getAccountInfo(mk,"finalized")).data;
   const edge=live.readBigUInt64LE(48)+(live.readBigUInt64LE(56)<<64n);
   const price=edge*edge/Q;
   const quoteLock=(10n*price+Q-1n)/Q;
   await run("legacy-hybrid-sell-deposit",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(qs,true),meta(qv,true),meta(quoteMint),meta(T),...guard],Buffer.concat([Buffer.from([13,1]),u64(quoteLock)]),[maker]);
   await run("legacy-hybrid-sell-place",[meta(mk,true),meta(bid,true),meta(bidOwner,true),meta(balance,true),meta(owner,false,true)],Buffer.concat([Buffer.from([8]),u128(price),u128(edge),u64(10n)]),[maker]);
   const sellHeader=(await rpc.getAccountInfo(mk,"finalized")).data;
   const sellKeys=keys.slice();sellKeys[14]=meta(bid,true);sellKeys[15]=meta(bidOwner,true);
   const sellLegs=Buffer.concat([Buffer.from([25,1]),u64(10n),u64(1n),Buffer.from([0,0,1]),Buffer.from([35,1]),u64(20n),u64(1n),Buffer.from([100,0,1])]);
   const sellRoute=(limit)=>Buffer.concat([Buffer.from([46,2,1,1]),sellLegs,sellHeader.subarray(48,64),sellHeader.subarray(32,40),u64(2n),u64(limit),u64(11n)]);
   await rejectLP("hybrid-late-input-limit",sellKeys,sellRoute(1n),f.taker,[pos,reserve],evidence.hybridRejections);
   const sellBase=await amount(tb,baseMint,taker),sellQuote=await amount(tq,quoteMint,taker);
   await run("legacy-hybrid-sell",sellKeys,sellRoute(30n),[f.taker]);
   const sellReceived=(await amount(tq,quoteMint,taker))-sellQuote,sellSpent=sellBase-(await amount(tb,baseMint,taker));
   fail(sellReceived>10n&&sellSpent>10n&&sellSpent<=30n,"Legacy hybrid SELL did not execute both legs");
   fail((await rpc.getAccountInfo(bid,"finalized")).data.readUInt16LE(0)===0,"Legacy hybrid BID fill missing");
   evidence.hybridSellRoute={received:String(sellReceived),spent:String(sellSpent)};
   // Withdraw active proceeds first; the remaining vault balances belong to the LP.
   const makerState=(await rpc.getAccountInfo(balance,"finalized")).data;
   fail(makerState.readBigUInt64LE(88)===0n&&makerState.readBigUInt64LE(104)===0n,"Hybrid maker collateral still locked");
   for(const [asset,vault,dest,mint] of [[0,bv,bs,baseMint],[1,qv,qs,quoteMint]]){
    const qty=makerState.readBigUInt64LE(asset===0?80:96);
    fail(qty>=10n,"Hybrid maker proceeds missing");
    await run("legacy-hybrid-maker-withdraw",[meta(mk),meta(custody,true),meta(balance,true),meta(owner,false,true),meta(vault,true),meta(dest,true),meta(mint),meta(authority),meta(T),...guard],Buffer.concat([Buffer.from([14,asset]),u64(qty)]),[maker]);
   }
   const redeemKeys=[meta(mk),meta(custody),meta(pool,true),meta(pos,true),meta(owner,true,true),meta(bv,true),meta(qv,true),meta(bs,true),meta(qs,true),meta(baseMint),meta(quoteMint),meta(authority),meta(T),...guard];
   const lpBase=await amount(bs,baseMint,owner),lpQuote=await amount(qs,quoteMint,owner);
   const vaultBase=await amount(bv,baseMint,authority),vaultQuote=await amount(qv,quoteMint,authority);
   await run("legacy-hybrid-lp-redeem",redeemKeys,Buffer.concat([Buffer.from([21]),nonce2]),[maker]);
   fail((await rpc.getAccountInfo(pos,"finalized")).data.every(x=>x===0),"Post-trade LP tombstone missing");
   const paidBase=(await amount(bs,baseMint,owner))-lpBase,paidQuote=(await amount(qs,quoteMint,owner))-lpQuote;
   fail(paidBase>0n&&paidQuote>0n&&paidBase+(await amount(bv,baseMint,authority))===vaultBase&&paidQuote+(await amount(qv,quoteMint,authority))===vaultQuote,"Post-trade LP payout conservation failed");
   evidence.hybridRedemption={paidBase:String(paidBase),paidQuote:String(paidQuote),remainingBase:String(await amount(bv,baseMint,authority)),remainingQuote:String(await amount(qv,quoteMint,authority))};
   const finalPool=(await rpc.getAccountInfo(pool,"finalized")).data;
   fail(finalPool.subarray(48,96).every(x=>x===0),"Residual passive liabilities after final LP redemption");
   for(const bal of [balance,balance2])fail((await rpc.getAccountInfo(bal,"finalized")).data.subarray(80,112).every(x=>x===0),"Residual maker liabilities");
   fail(evidence.hybridRedemption.remainingBase==="0"&&evidence.hybridRedemption.remainingQuote==="0","Unreconciled hybrid vault residual");
   const finalCustody=(await rpc.getAccountInfo(custody,"finalized")).data;
   const finalReserve=(await rpc.getAccountInfo(reserve,"finalized")).data;
   fail(finalCustody.subarray(176,192).every(x=>x===0),"Residual aggregate active custody");
   fail(finalReserve.subarray(88,136).every(x=>x===0),"Residual lazy epoch liabilities or protocol fees");
   fail(finalReserve.readBigUInt64LE(80)===7n,"Unexpected lazy epoch sequence");
   const finalWallets=await Promise.all([[bs,baseMint,owner],[bs2,baseMint,owner2],[tb,baseMint,taker],[qs,quoteMint,owner],[qs2,quoteMint,owner2],[tq,quoteMint,taker]].map(([account,mint,who])=>amount(account,mint,who)));
   fail(finalWallets.slice(0,3).reduce((a,b)=>a+b,0n)===2100n&&finalWallets.slice(3).reduce((a,b)=>a+b,0n)===2100n,"Final wallet supply conservation failed");
   evidence.hybridRedemption.finalWallets=finalWallets.map(String);
   evidence.hybridRedemption.zeroLiabilities=true;
  }
  evidence.complete=true;
  await checkpoint();
 }
 const accounts=await externalAccounts(f),market=key(),mk=market.publicKey,baseSigner=key(),quoteSigner=key(),baseVault=baseSigner.publicKey,quoteVault=quoteSigner.publicKey;
 const [authority,bump]=PublicKey.findProgramAddressSync([Buffer.from("vault-authority"),bytes(mk)],H);
 const frozenBase=key().publicKey,frozenQuote=key().publicKey,frozenMaker=key().publicKey;
 for(const [address,mint] of [[frozenBase,f.baseMint],[frozenQuote,f.quoteMint]]){const fd=classicTokenBytes(mint,f.taker.publicKey,0n);fd[108]=2;await seed(address,T,fd);}
 const fm=classicTokenBytes(f.quoteMint,f.makers[0].publicKey,0n);fm[108]=2;await seed(frozenMaker,T,fm);
 const wrongBase=key().publicKey,wrongQuote=key().publicKey;
 await seed(wrongBase,T,classicTokenBytes(f.quoteMint,f.taker.publicKey,0n));
 await seed(wrongQuote,T,classicTokenBytes(f.baseMint,f.taker.publicKey,0n));
 const prefix=320+seats*(72+4*48),lazyEnd=prefix+seats*16+4*(64+seats*80),space=lazyEnd+16+seats*80,rent=await rpc.getMinimumBalanceForRentExemption(space);
 report.market=pk(mk);report.actors=[...f.makers,f.taker].map(a=>pk(a.publicKey));
 report.walletKeys=accounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}));
 report.mints=[pk(f.baseMint),pk(f.quoteMint)];report.vaults=[pk(baseVault),pk(quoteVault)];
 for(const [v,mint] of [[baseSigner,f.baseMint],[quoteSigner,f.quoteMint]]){
  const lamports=await rpc.getMinimumBalanceForRentExemption(165);
  await send(report,"initialize",v.publicKey,T,[SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:v.publicKey,lamports,space:165,programId:T}),
   ix(T,[meta(v.publicKey,true),meta(mint)],Buffer.concat([Buffer.from([18]),bytes(authority)]))],f.payer,[v]);
 }
 await send(report,"initialize",mk,H,[SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:mk,lamports:rent,space,programId:H}),
  ix(H,[meta(mk,true,true),meta(f.baseMint),meta(f.quoteMint),meta(baseVault),meta(quoteVault),meta(authority),meta(T)],Buffer.concat([Buffer.from([47,6,seats]),u128(Q)]))],f.payer,[market]);
 const expected=Buffer.alloc(space);expected.write("HYBHOTP2");expected[8]=2;expected[9]=bump;expected[10]=6;expected[11]=6;expected.writeUInt16LE(seats,12);
 [mk,f.baseMint,f.quoteMint,baseVault,quoteVault].forEach((k,i)=>bytes(k).copy(expected,16+i*32));bytes(authority).copy(expected,224);
 expected.writeBigUInt64LE(1n,288);expected[296]=6;expected.writeBigUInt64LE(1n,304);u128(Q).copy(expected,lazyEnd);
 const seat=i=>320+i*72,ask=(i,j=0)=>320+seats*72+(2*i+j)*48,bid=(i,j=0)=>320+seats*(72+2*48)+(2*i+j)*48;
 const set=(offset,n)=>expected.writeBigUInt64LE(BigInt(n),offset);
 const check=async(label,b,q)=>{
  const a=await rpc.getAccountInfo(mk,"finalized");
  fail(a?.owner.equals(H)&&a.lamports===rent&&a.data.equals(expected),"Integrated lazy ledger mismatch "+label);
  fail(await amount(baseVault,f.baseMint,authority)===b&&await amount(quoteVault,f.quoteMint,authority)===q,"Vault mismatch "+label);
 };
 const collateral=(op,i,asset,atoms)=>{const data=Buffer.alloc(20);data[0]=op;data[1]=asset;data.writeBigUInt64LE(atoms,2);data.writeUInt16LE(i,10);data.writeBigUInt64LE(1n,12);
  return ix(H,[meta(mk,true),meta(f.makers[i].publicKey,false,true),meta(baseVault,asset===0),meta(quoteVault,asset===1),meta(asset===0?accounts[i].base:accounts[i].quote,true),
  ...((compact&&op===14)?[]:[meta(asset===0?f.baseMint:f.quoteMint)]),meta(authority),meta(T)],data);};
 const orderIx=(op,i,n,price=1n,sqrt=1n)=>{const placing=op===6||op===8;const data=Buffer.alloc(placing?51:19);data[0]=op;data.writeUInt16LE(i,1);data.writeBigUInt64LE(1n,3);data.writeBigUInt64LE(n,11);
  if(placing){data.writeBigUInt64LE(price,27);data.writeBigUInt64LE(sqrt,43);}
  return ix(H,[meta(mk,true),meta(f.makers[i].publicKey,false,true)],data);};
 const writeOrder=(o,qty,seq,price=1,sqrt=1)=>{set(o+8,price);set(o+24,sqrt);set(o+32,qty);set(o+40,seq);set(288,seq+1);};
 const taker=accounts[seats];
 const trade=(op,fill,limit,dest=(op===50||op===55)?taker.base:taker.quote,swapped=false)=>ix(H,[meta(mk,true),meta(f.taker.publicKey,false,true),
  meta(swapped?quoteVault:baseVault,true),meta(swapped?baseVault:quoteVault,true),meta((op===50||op===55)?dest:taker.base,true),meta((op===51||op===56)?dest:taker.quote,true),
  ...(compact?[]:[meta(f.baseMint),meta(f.quoteMint)]),meta(authority),meta(T)],Buffer.concat([Buffer.from([op]),u64(fill),u64(limit)]));
 const claimIx=(i,asset,id,dest=asset===0?accounts[i].base:accounts[i].quote,signer=i)=>{const data=Buffer.alloc(20);data[0]=52;data[1]=asset;data.writeBigUInt64LE(BigInt(id),2);data.writeUInt16LE(i,10);data.writeBigUInt64LE(1n,12);
  return ix(H,[meta(mk,true),meta(f.makers[signer].publicKey,false,true),meta(baseVault,asset===0),meta(quoteVault,asset===1),meta(dest,true),
   ...(compact?[]:[meta(asset===0?f.baseMint:f.quoteMint)]),meta(authority),meta(T)],data);};
 const observed=[mk,baseVault,quoteVault,...accounts.flatMap(a=>[a.base,a.quote]),frozenBase,frozenQuote,frozenMaker,wrongBase,wrongQuote];
 const snapshot=async()=>{const a=await rpc.getMultipleAccountsInfo(observed,"finalized");fail(a.every(Boolean),"Missing rollback account");return a.map(x=>({owner:pk(x.owner),lamports:x.lamports,bytes:x.data.toString("hex")}));};
 async function reject(name,instruction,payer,error,late=false){
  const before=await snapshot(),{blockhash}=await rpc.getLatestBlockhash("confirmed");
  const message=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),instruction]}).compileToV0Message();
  const tx=new VersionedTransaction(message);tx.sign([payer]);const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
  const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
  fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Wrong rejection "+name+": "+JSON.stringify({err:sim.value.err,logs:sim.value.logs,units:sim.value.unitsConsumed}));
  const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true}),reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
  const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market:mk,bs58,expectedError:error});
  fail(JSON.stringify(before)===JSON.stringify(await snapshot()),"Failed instruction mutated state "+name);
  if(late){const logs=receipt.meta.logMessages??[];const success=logs.findIndex(l=>l==="Program "+pk(T)+" success"),failure=logs.findIndex(l=>l.startsWith("Program "+pk(T)+" failed:"));fail(success>=0&&failure>success,"Missing late outgoing CPI failure");}
  report.rejections.push({name,error,...proof,rollbackSha256:hash(Buffer.from(JSON.stringify(before))),late});await checkpoint();
 }
 await check("initialize",0n,0n);
 const invalid={InstructionError:[1,"InvalidAccountData"]},funds={InstructionError:[1,"InsufficientFunds"]},seeds={InstructionError:[1,"InvalidSeeds"]},frozenError={InstructionError:[1,{Custom:17}]};
 let baseAtoms=0n,quoteAtoms=0n;
 const sub=(o,n)=>set(o,expected.readBigUInt64LE(o)-n),add=(o,n)=>set(o,expected.readBigUInt64LE(o)+n);
 const rangeRow=i=>lazyEnd+16+i*80;
 const rangeIx=(op,i,signer=i,lower=Q/2n,upper=2n*Q,L=1000n,swapped=false)=>{
  const b=Buffer.alloc(11);b[0]=op;b.writeUInt16LE(i,1);b.writeBigUInt64LE(1n,3);
  return ix(H,[meta(mk,true),meta(f.makers[signer].publicKey,false,true),meta(swapped?quoteVault:baseVault),meta(swapped?baseVault:quoteVault),meta(authority)],op===53?Buffer.concat([b,u128(lower),u128(upper),u128(L)]):b);
 };
 for(const [i,maker] of f.makers.entries()){
  await send(report,"initialize",mk,H,[ix(H,[meta(mk,true),meta(maker.publicKey,false,true)],Buffer.from([12,i,0]))],maker);
  bytes(maker.publicKey).copy(expected,seat(i));set(seat(i)+32,1);await check("seat",baseAtoms,quoteAtoms);
  for(const asset of [0,1]){
   await send(report,"deposit",mk,H,[collateral(13,i,asset,2000n)],maker);
   set(seat(i)+40+asset*16,2000);add(176+asset*8,2000n);
   if(asset===0)baseAtoms+=2000n;else quoteAtoms+=2000n;
   await check("deposit",baseAtoms,quoteAtoms);
  }
 }
 await reject("range-wrong-owner",rangeIx(53,0,1),f.makers[1],seeds);
 await reject("range-swapped",rangeIx(53,0,0,Q/2n,2n*Q,1000n,true),f.makers[0],invalid);
 await reject("range-invalid",rangeIx(53,0,0,Q,Q,1000n),f.makers[0],invalid);
 await reject("range-unfunded",rangeIx(53,0,0,Q/2n,2n*Q,1000000n),f.makers[0],funds);
 for(const i of indices){
  await send(report,"place",mk,H,[rangeIx(53,i)],f.makers[i]);
  const o=rangeRow(i);u128(Q/2n).copy(expected,o);u128(2n*Q).copy(expected,o+16);u128(1000n).copy(expected,o+32);
  for(const asset of [0,1]){sub(seat(i)+40+asset*16,500n);sub(176+asset*8,500n);add(256+asset*8,500n);set(o+48+asset*8,500);}
  await check("open range",baseAtoms,quoteAtoms);
 }
 await reject("range-duplicate",rangeIx(53,0),f.makers[0],invalid);
 const mixed=(buy,max,min,legs,dest=buy?taker.base:taker.quote,swapped=false)=>ix(H,[meta(mk,true),meta(f.taker.publicKey,false,true),
  meta(swapped?quoteVault:baseVault,true),meta(swapped?baseVault:quoteVault,true),meta(buy?dest:taker.base,true),meta(buy?taker.quote:dest,true),
  ...(compact?[]:[meta(f.baseMint),meta(f.quoteMint)]),meta(authority),meta(T)],Buffer.concat([Buffer.from([buy?57:58,legs.length]),u64(max),u64(min),...legs.map(([kind,n])=>Buffer.concat([Buffer.from([kind]),u64(n)]))]));
 const legs=[[0,100n],...Array.from({length:passiveLegs},()=>[1,101n])];
 await send(report,"place",mk,H,[orderIx(6,0,100n,1n,1n)],f.makers[0]);
 sub(seat(0)+40,100n);set(seat(0)+48,100);writeOrder(ask(0),100,1,1,1);await check("active ASK",baseAtoms,quoteAtoms);
 await reject("buy-bypass",mixed(true,buyMax,1n,[legs[1],legs[0]]),f.taker,invalid);
 await reject("buy-depth",mixed(true,buyMax,1n,[[0,101n],legs[1]]),f.taker,invalid);
 await reject("buy-max-input",mixed(true,buyMax-1n,1n,legs),f.taker,funds);
 await reject("buy-min-output",mixed(true,buyMax,fourLeg?0xffffffffffffffffn:195n,legs),f.taker,funds);
 await reject("buy-swapped",mixed(true,buyMax,fourLeg?1n:194n,legs,taker.base,true),f.taker,invalid);
 await reject("buy-wrong-mint",mixed(true,buyMax,fourLeg?1n:194n,legs,wrongBase),f.taker,invalid);
 await reject("buy-frozen",mixed(true,buyMax,fourLeg?1n:194n,legs,frozenBase),f.taker,frozenError,true);
 const e=prefix+seats*16,r=e+64;
 let sqrt=Q;const L=BigInt(seats)*1000n;
 function passiveExpected(buy){
  const gross=101n,fee=2n,net=gross-fee,old=sqrt;
  sqrt=buy?old+net*Q/L:old*L*Q/(L*Q+net*old)+1n;
  const out=buy?L*(sqrt-old)*Q/(old*sqrt):L*(old-sqrt)/Q;
  u128(sqrt).copy(expected,lazyEnd);
  const input=buy?1:0,output=1-input;
  add(256+input*8,gross);sub(256+output*8,out);
  for(const i of indices){
   const o=rangeRow(i),portion=n=>{let left=n;for(let j=0;j<i;j++)left-=left/BigInt(seats-j);return left/BigInt(seats-i);};
   sub(o+48+output*8,portion(out));add(o+48+input*8,portion(net));add(o+64+input*8,portion(fee));
  }
  if(buy){baseAtoms-=out;quoteAtoms+=gross;}else{baseAtoms+=gross;quoteAtoms-=out;}
  return out;
 }
 await send(report,"execute",mk,H,[mixed(true,buyMax,fourLeg?1n:194n,legs)],f.taker);
 baseAtoms-=100n;quoteAtoms+=101n;sub(176,100n);set(216,1);set(seat(0)+48,0);expected.fill(0,ask(0),ask(0)+48);
 set(e,1);set(e+24,1);set(e+40,1);set(304,2);
 bytes(f.makers[0].publicKey).copy(expected,r);[1,1,100,100,100,1].forEach((v,j)=>set(r+32+j*8,v));
 set(prefix,100);set(272,100);set(200,100);
 let buyOut=0n;for(let j=0;j<passiveLegs;j++)buyOut+=passiveExpected(true);if(!fourLeg)fail(buyOut===94n,"BUY quote mismatch");
 await check("mixed BUY",baseAtoms,quoteAtoms);
 await send(report,"place",mk,H,[orderIx(8,1,100n,4n,2n)],f.makers[1]);
 sub(seat(1)+56,400n);set(seat(1)+64,400);writeOrder(bid(1),100,2,4,2);await check("active BID",baseAtoms,quoteAtoms);
 await reject("sell-bypass",mixed(false,sellMax,1n,[legs[1],legs[0]]),f.taker,invalid);
 await reject("sell-depth",mixed(false,sellMax,1n,[[0,101n],legs[1]]),f.taker,invalid);
 await reject("sell-max-input",mixed(false,sellMax-1n,1n,legs),f.taker,funds);
 await reject("sell-min-output",mixed(false,sellMax,fourLeg?0xffffffffffffffffn:504n,legs),f.taker,funds);
 await reject("sell-swapped",mixed(false,sellMax,fourLeg?1n:503n,legs,taker.quote,true),f.taker,invalid);
 await reject("sell-wrong-mint",mixed(false,sellMax,fourLeg?1n:503n,legs,wrongQuote),f.taker,invalid);
 await reject("sell-frozen",mixed(false,sellMax,fourLeg?1n:503n,legs,frozenQuote),f.taker,frozenError,true);
 await send(report,"execute",mk,H,[mixed(false,sellMax,fourLeg?1n:503n,legs)],f.taker);
 baseAtoms+=100n;quoteAtoms-=400n;sub(184,400n);set(208,1);set(seat(1)+64,0);expected.fill(0,bid(1),bid(1)+48);
 const e2=e+64+seats*80,r2=e2+64+80;
 set(e2,2);expected[e2+8]=1;set(e2+24,4);set(e2+40,2);set(304,3);
 bytes(f.makers[1].publicKey).copy(expected,r2);[1,2,100,400,99,1].forEach((v,j)=>set(r2+32+j*8,v));
 set(prefix+24,400);set(280,400);set(192,99);
 let sellOut=0n;for(let j=0;j<passiveLegs;j++)sellOut+=passiveExpected(false);if(!fourLeg)fail(sellOut===103n,"SELL quote mismatch");
 await check("mixed SELL",baseAtoms,quoteAtoms);
 await reject("redeem-wrong-owner",rangeIx(54,0,1),f.makers[1],seeds);
 for(const i of indices){
  await send(report,"cancel",mk,H,[rangeIx(54,i)],f.makers[i]);
  const o=rangeRow(i);
  for(const asset of [0,1]){
   const n=expected.readBigUInt64LE(o+48+asset*8)+expected.readBigUInt64LE(o+64+asset*8);
   add(seat(i)+40+asset*16,n);add(176+asset*8,n);sub(256+asset*8,n);
  }
  expected.fill(0,o,o+80);await check("redeem",baseAtoms,quoteAtoms);
 }
 await reject("redeem-replay",rangeIx(54,0),f.makers[0],invalid);
 await send(report,"payout",mk,H,[claimIx(0,1,1)],f.makers[0]);
 set(prefix,0);set(272,0);set(200,0);set(e+48,1);quoteAtoms-=100n;await check("active claim",baseAtoms,quoteAtoms);
 await reject("claim-replay",claimIx(0,1,1),f.makers[0],seeds);
 await send(report,"payout",mk,H,[claimIx(1,0,2)],f.makers[1]);
 set(prefix+24,0);set(280,0);set(192,0);set(e2+48,2);baseAtoms-=99n;await check("BID claim",baseAtoms,quoteAtoms);
 const want=[];
 for(const i of indices){
  const paid=[0n,0n];
  for(const asset of [0,1]){
   const n=expected.readBigUInt64LE(seat(i)+40+asset*16);paid[asset]=n;
   await send(report,"payout",mk,H,[collateral(14,i,asset,n)],f.makers[i]);
   set(seat(i)+40+asset*16,0);sub(176+asset*8,n);
   if(asset===0)baseAtoms-=n;else quoteAtoms-=n;
   await check("withdraw",baseAtoms,quoteAtoms);
  }
  want.push({base:FUND-2000n+paid[0]+(i===1?99n:0n),quote:FUND-2000n+paid[1]+(i===0?100n:0n)});
 }
 want.push({base:FUND+100n+buyOut-sellMax,quote:FUND-buyMax+400n+sellOut});
 const wallets=await walletState(accounts,f);
 fail(json(wallets)===json(want)&&baseAtoms===1n&&quoteAtoms===1n,"External wallet conservation");
 fail(wallets.reduce((n,w)=>n+w.base,baseAtoms)===mintSupply&&wallets.reduce((n,w)=>n+w.quote,quoteAtoms)===mintSupply,"Mint conservation");
 report.finalWallets=wallets;report.finalVaults={base:"1",quote:"1"};report.passiveOut=[String(buyOut),String(sellOut)];report.footprint=await footprint([mk,baseVault,quoteVault]);
 report.complete=true;await checkpoint();
 console.log(json({mode,receipts:report.receipts,rejections:report.rejections,finalWallets:wallets,finalVaults:report.finalVaults}));
 }catch(e){report.error=e.message;throw e;}finally{await checkpoint();}
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
