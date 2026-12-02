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
import {fixtureKeyFactory,FIXTURE_SCHEME} from "./m86-fixture.mjs";
import {runFundedSignedSetup} from "./m86-funded-signed-setup.mjs";
import {summarizeSignedFullFill} from "./m86-signed-lifecycle.mjs";
import {parseCuProfile} from "./m86-cu-profile.mjs";
let key=()=>{throw Error("Fixture not initialized");};
const bytes=k=>k.toBuffer(),hex=k=>bytes(k).toString("hex"),pk=k=>k.toBase58();
const meta=(pubkey,isWritable=false,isSigner=false)=>({pubkey,isWritable,isSigner});
const u32=n=>{const b=Buffer.alloc(4);b.writeUInt32LE(n);return b;};
const u64=n=>{const b=Buffer.alloc(8);b.writeBigUInt64LE(n);return b;};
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
 fail(sim.value.err===null,"Simulation failed "+stage+" "+JSON.stringify(sim.value.err));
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
 result.receipts.push({stage,...proof,simulationComputeUnits:sim.value.unitsConsumed});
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
 const report={kind:"m86-integrated-lazy-feature-regression",head,mode,run:process.env.GITHUB_RUN_ID,genesis:await rpc.getGenesisHash(),
 toolchain:{node:process.version,solana:execFileSync("solana",["--version"],{encoding:"utf8"}).trim(),rust:execFileSync("rustc",["--version"],{encoding:"utf8"}).trim(),surfpool:execFileSync("surfpool",["--version"],{encoding:"utf8"}).trim(),surfpoolSha256:process.env.M84_SURFPOOL_SHA256},receipts:[],rejections:[],complete:false};
 checkpoint=async()=>{const path=join(dir,"m86-hot-lazy.json");await writeFile(path+".next",json(report),{mode:0o600});await rename(path+".next",path);};
 try{
 report.build=await deploy(H,process.env.HYBRID_SBF_PATH);
 key=fixtureKeyFactory(Keypair,{selection:5,trial:0,offline:true});
 const f={makers:[key(),key()],taker:key(),payer:key(),baseMint:key().publicKey,quoteMint:key().publicKey};
 for(const actor of [f.payer,f.taker,...f.makers]){
  const sig=await rpc.requestAirdrop(actor.publicKey,2000000000);await waitForFinalized(rpc,sig,{receiptRequired:false});
 }
 for(const mint of [f.baseMint,f.quoteMint]){const data=classicMintBytes(f.payer.publicKey);data.writeBigUInt64LE(3n*FUND,36);await seed(mint,T,data);}
 const accounts=await externalAccounts(f),market=key(),mk=market.publicKey,baseSigner=key(),quoteSigner=key(),baseVault=baseSigner.publicKey,quoteVault=quoteSigner.publicKey;
 const [authority,bump]=PublicKey.findProgramAddressSync([Buffer.from("vault-authority"),bytes(mk)],H);
 const frozenBase=key().publicKey,frozenQuote=key().publicKey,frozenMaker=key().publicKey;
 for(const [address,mint] of [[frozenBase,f.baseMint],[frozenQuote,f.quoteMint]]){const fd=classicTokenBytes(mint,f.taker.publicKey,0n);fd[108]=2;await seed(address,T,fd);}
 const fm=classicTokenBytes(f.quoteMint,f.makers[0].publicKey,0n);fm[108]=2;await seed(frozenMaker,T,fm);
 const wrongBase=key().publicKey,wrongQuote=key().publicKey;
 await seed(wrongBase,T,classicTokenBytes(f.quoteMint,f.taker.publicKey,0n));
 await seed(wrongQuote,T,classicTokenBytes(f.baseMint,f.taker.publicKey,0n));
 const prefix=320+2*(72+4*48),space=prefix+2*16+4*(64+2*80),rent=await rpc.getMinimumBalanceForRentExemption(space);
 report.market=pk(mk);report.actors=[...f.makers,f.taker].map(a=>pk(a.publicKey));
 report.walletKeys=accounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}));
 report.mints=[pk(f.baseMint),pk(f.quoteMint)];report.vaults=[pk(baseVault),pk(quoteVault)];
 for(const [v,mint] of [[baseSigner,f.baseMint],[quoteSigner,f.quoteMint]]){
  const lamports=await rpc.getMinimumBalanceForRentExemption(165);
  await send(report,"initialize",v.publicKey,T,[SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:v.publicKey,lamports,space:165,programId:T}),
   ix(T,[meta(v.publicKey,true),meta(mint)],Buffer.concat([Buffer.from([18]),bytes(authority)]))],f.payer,[v]);
 }
 await send(report,"initialize",mk,H,[SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:mk,lamports:rent,space,programId:H}),
  ix(H,[meta(mk,true,true),meta(f.baseMint),meta(f.quoteMint),meta(baseVault),meta(quoteVault),meta(authority),meta(T)],Buffer.from([47,5,2]))],f.payer,[market]);
 const expected=Buffer.alloc(space);expected.write("HYBHOTP2");expected[8]=2;expected[9]=bump;expected[10]=6;expected[11]=6;expected.writeUInt16LE(2,12);
 [mk,f.baseMint,f.quoteMint,baseVault,quoteVault].forEach((k,i)=>bytes(k).copy(expected,16+i*32));bytes(authority).copy(expected,224);
 expected.writeBigUInt64LE(1n,288);expected[296]=5;expected.writeBigUInt64LE(1n,304);
 const seat=i=>320+i*72,ask=(i,j=0)=>464+(2*i+j)*48,bid=(i,j=0)=>656+(2*i+j)*48;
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
 const taker=accounts[2];
 const trade=(op,fill,limit,dest=op===50?taker.base:taker.quote,swapped=false)=>ix(H,[meta(mk,true),meta(f.taker.publicKey,false,true),
  meta(swapped?quoteVault:baseVault,true),meta(swapped?baseVault:quoteVault,true),meta(op===50?dest:taker.base,true),meta(op===51?dest:taker.quote,true),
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
  fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Wrong rejection "+name+": "+JSON.stringify(sim.value.err));
  const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true}),reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
  const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market:mk,bs58,expectedError:error});
  fail(JSON.stringify(before)===JSON.stringify(await snapshot()),"Failed instruction mutated state "+name);
  if(late){const logs=receipt.meta.logMessages??[];const success=logs.findIndex(l=>l==="Program "+pk(T)+" success"),failure=logs.findIndex(l=>l.startsWith("Program "+pk(T)+" failed:"));fail(success>=0&&failure>success,"Missing late outgoing CPI failure");}
  report.rejections.push({name,error,...proof,rollbackSha256:hash(Buffer.from(JSON.stringify(before))),late});await checkpoint();
 }
 await check("initialize",0n,0n);
 const invalid={InstructionError:[1,"InvalidAccountData"]},funds={InstructionError:[1,"InsufficientFunds"]},frozenError={InstructionError:[1,{Custom:17}]};
 let baseAtoms=0n,quoteAtoms=0n;
 const qty=[150n,50n],quoteLock=[300n,200n];
 for(const [i,maker] of f.makers.entries()){
  await send(report,"initialize",mk,H,[ix(H,[meta(mk,true),meta(maker.publicKey,false,true)],Buffer.from([12,i,0]))],maker);
  bytes(maker.publicKey).copy(expected,seat(i));set(seat(i)+32,1);await check("claim",baseAtoms,quoteAtoms);
  await send(report,"deposit",mk,H,[collateral(13,i,0,qty[i])],maker);
  baseAtoms+=qty[i];set(seat(i)+40,qty[i]);set(176,baseAtoms);await check("base deposit",baseAtoms,quoteAtoms);
  await send(report,"deposit",mk,H,[collateral(13,i,1,quoteLock[i])],maker);
  quoteAtoms+=quoteLock[i];set(seat(i)+56,quoteLock[i]);set(184,quoteAtoms);await check("quote deposit",baseAtoms,quoteAtoms);
 }
 // Seat 0 has a worse 100-atom order and best 50-atom order.
 // Seat 1 joins the best tick later. One maker weight per tick.
 let sequence=0;
 const sub=(o,n)=>set(o,expected.readBigUInt64LE(o)-n);
 const add=(o,n)=>set(o,expected.readBigUInt64LE(o)+n);
 async function place(op,i,j,n,price,sqrt){
  await send(report,"place",mk,H,[orderIx(op,i,n,price,sqrt)],f.makers[i]);
  const asset=op===8?1:0,lock=asset===1?n*price:n,offset=seat(i)+40+asset*16;
  sub(offset,lock);add(offset+8,lock);writeOrder(op===8?bid(i,j):ask(i,j),n,++sequence,price,sqrt);
  await check("place",baseAtoms,quoteAtoms);
 }
 async function cancel(op,i,j,seq){
  await send(report,"cancel",mk,H,[orderIx(op,i,BigInt(seq))],f.makers[i]);
  const asset=op===9?1:0,o=asset===1?bid(i,j):ask(i,j),n=expected.readBigUInt64LE(o+32);
  const lock=asset===1?n*expected.readBigUInt64LE(o+8):n,offset=seat(i)+40+asset*16;
  sub(offset+8,lock);add(offset,lock);expected.fill(0,o,o+48);await check("cancel",baseAtoms,quoteAtoms);
 }
 await place(8,0,0,100n,1n,1n);
 await reject("duplicate-bid-tick",orderIx(8,0,1n,1n,1n),f.makers[0],invalid);
 await place(8,0,1,50n,4n,2n);
 await place(8,1,0,50n,4n,2n);
 await reject("third-bid-slot",orderIx(8,0,1n,9n,3n),f.makers[0],invalid);
 await reject("crossed-ask",orderIx(6,0,100n,4n,2n),f.makers[0],invalid);
 await place(6,0,0,100n,16n,4n);
 await reject("duplicate-ask-tick",orderIx(6,0,1n,16n,4n),f.makers[0],invalid);
 await place(6,0,1,50n,9n,3n);
 await place(6,1,0,50n,9n,3n);
 await reject("third-ask-slot",orderIx(6,0,1n,25n,5n),f.makers[0],invalid);
 await reject("cross-seat-ask-cancel",orderIx(7,1,4n),f.makers[1],invalid);
 await reject("cross-seat-bid-cancel",orderIx(9,1,1n),f.makers[1],invalid);
 await reject("locked-base",collateral(14,0,0,1n),f.makers[0],funds);
 await reject("locked-quote",collateral(14,0,1,1n),f.makers[0],funds);
 const seeds={InstructionError:[1,"InvalidSeeds"]};
 const epoch=slot=>prefix+32+slot*224,pending=(i,asset)=>prefix+i*16+asset*8;
 function seal(slot,id,side,price,sqrt,rows){
  const e=epoch(slot);expected.fill(0,e,e+224);set(e,id);expected[e+8]=side;set(e+24,price);set(e+40,sqrt);set(304,id+1);
  for(const [i,seq,weight,debit,credit,fee] of rows){
   const r=e+64+i*80;bytes(f.makers[i].publicKey).copy(expected,r);
   [1,seq,weight,debit,credit,fee].forEach((v,j)=>set(r+32+j*8,v));
   add(pending(i,side),BigInt(debit));add(272+side*8,BigInt(debit));add(192+(1-side)*8,BigInt(credit));
  }
 }
 await reject("ask-limit",trade(50,150n,1716n),f.taker,funds);
 await reject("ask-depth",trade(50,201n,10000n),f.taker,invalid);
 await reject("ask-swapped",trade(50,150n,1717n,taker.base,true),f.taker,invalid);
 await reject("ask-wrong-mint",trade(50,150n,1717n,wrongBase),f.taker,invalid);
 await reject("ask-frozen",trade(50,150n,1717n,frozenBase),f.taker,frozenError,true);
 await send(report,"execute",mk,H,[trade(50,150n,1717n)],f.taker);
 baseAtoms-=150n;quoteAtoms+=1717n;set(176,50);set(216,17);
 set(seat(0)+48,50);set(ask(0,0)+32,50);expected.fill(0,ask(0,1),ask(0,1)+48);
 set(seat(1)+48,0);expected.fill(0,ask(1),ask(1)+48);
 seal(0,1,0,9,3,[[0,5,50,50,450,4],[1,6,50,50,450,5]]);
 seal(1,2,0,16,4,[[0,4,100,50,800,8]]);
 await check("sealed ASK",baseAtoms,quoteAtoms);
 await reject("reserved-quote",collateral(14,0,1,1n),f.makers[0],funds);
 await reject("bid-limit",trade(51,150n,451n),f.taker,funds);
 await reject("bid-depth",trade(51,201n,1n),f.taker,invalid);
 await reject("bid-swapped",trade(51,150n,450n,taker.quote,true),f.taker,invalid);
 await reject("bid-wrong-mint",trade(51,150n,450n,wrongQuote),f.taker,invalid);
 await reject("bid-frozen",trade(51,150n,450n,frozenQuote),f.taker,frozenError,true);
 await send(report,"execute",mk,H,[trade(51,150n,450n)],f.taker);
 baseAtoms+=150n;quoteAtoms-=450n;set(184,50);set(208,1);
 set(seat(0)+64,50);set(bid(0,0)+32,50);expected.fill(0,bid(0,1),bid(0,1)+48);
 set(seat(1)+64,0);expected.fill(0,bid(1),bid(1)+48);
 seal(2,3,1,4,2,[[0,2,50,200,50,0],[1,3,50,200,49,1]]);
 seal(3,4,1,1,1,[[0,1,100,50,50,0]]);
 await check("sealed BID",baseAtoms,quoteAtoms);
 await reject("journal-full",trade(50,1n,100n),f.taker,invalid);
 await reject("reserved-base",collateral(14,0,0,1n),f.makers[0],funds);
 await reject("claim-wrong-owner",claimIx(0,1,1,accounts[1].quote,1),f.makers[1],seeds);
 await reject("claim-wrong-asset",claimIx(0,0,1),f.makers[0],invalid);
 await reject("claim-alias-base-destination",claimIx(0,1,1,baseVault),f.makers[0],invalid);
 await reject("claim-alias-quote-destination",claimIx(0,1,1,quoteVault),f.makers[0],invalid);
 const aliasedVaults=claimIx(0,1,1);
 aliasedVaults.keys[2]={...aliasedVaults.keys[2],pubkey:quoteVault};
 await reject("claim-alias-vaults",aliasedVaults,f.makers[0],invalid);
 await reject("claim-frozen",claimIx(0,1,1,frozenMaker),f.makers[0],frozenError);
 await cancel(7,0,0,4);
 await cancel(9,0,0,1);
 async function claim(slot,id,i,side,debit,credit){
  const asset=1-side,e=epoch(slot);
  await send(report,"payout",mk,H,[claimIx(i,asset,id)],f.makers[i]);
  sub(pending(i,side),BigInt(debit));sub(272+side*8,BigInt(debit));sub(192+asset*8,BigInt(credit));
  set(e+48,expected.readBigUInt64LE(e+48)|(1n<<BigInt(i)));
  if(asset===0)baseAtoms-=BigInt(credit);else quoteAtoms-=BigInt(credit);
  await check("claim payout",baseAtoms,quoteAtoms);
 }
 await claim(3,4,0,1,50,50);
 await claim(1,2,0,0,50,800);
 await claim(2,3,1,1,200,49);
 await claim(0,1,1,0,50,450);
 await claim(2,3,0,1,200,50);
 await claim(0,1,0,0,50,450);
 await reject("claim-replay",claimIx(0,1,1),f.makers[0],seeds);
 await place(6,0,0,50n,9n,3n);
 await send(report,"execute",mk,H,[trade(50,50n,454n)],f.taker);
 baseAtoms-=50n;quoteAtoms+=454n;set(176,0);set(216,21);set(seat(0)+48,0);expected.fill(0,ask(0),ask(0)+48);
 seal(0,5,0,9,3,[[0,7,50,50,450,4]]);
 await check("reuse epoch slot",baseAtoms,quoteAtoms);
 await reject("recycled-epoch-replay",claimIx(0,1,1),f.makers[0],invalid);
 await claim(0,5,0,0,50,450);
 await send(report,"payout",mk,H,[collateral(14,0,1,50n)],f.makers[0]);set(seat(0)+56,0);set(184,0);quoteAtoms-=50n;await check("resting quote refund",baseAtoms,quoteAtoms);
 const wallets=await walletState(accounts,f),want=[{base:FUND-50n,quote:FUND+1450n},{base:FUND-1n,quote:FUND+250n},{base:FUND+50n,quote:FUND-1721n}];
 fail(json(wallets)===json(want)&&baseAtoms===1n&&quoteAtoms===21n,"External wallet conservation");
 fail(wallets.reduce((n,w)=>n+w.base,baseAtoms)===3n*FUND&&wallets.reduce((n,w)=>n+w.quote,quoteAtoms)===3n*FUND,"Mint conservation");
 report.finalWallets=wallets;report.finalVaults={base:"1",quote:"21"};report.footprint=await footprint([mk,baseVault,quoteVault]);
 report.complete=true;await checkpoint();
 console.log(json({mode,receipts:report.receipts,rejections:report.rejections,finalWallets:wallets,finalVaults:report.finalVaults}));
 }catch(e){report.error=e.message;throw e;}finally{await checkpoint();}
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
