// Local-only paired full-fill SBF comparison. No public endpoint or wallet keys.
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
import {initMakerBalance,transferMakerCollateral,placeOrder,cancelOrder,swap,integratedMarketBytes,planIntegratedMarketSetup,planIntegratedMakerSetup} from "../../sdk/src/instructions.mjs";
import {authenticateSettlementCollateral,loadSettlementEpochs,decodeSettlementCustody} from "../../sdk/src/settlement-rpc.mjs";
import {prepareSettlement} from "../../sdk/src/settlement-plan.mjs";
import {buildSettlementClaim,recoverEpochProofs,reserveVaultFloor} from "../../sdk/src/settlement.mjs";
import {loadLiveMakerSnapshot} from "../../sdk/src/maker-live-snapshot.mjs";
import {canonicalSqrtPriceX64} from "../../sdk/src/quote-orders.mjs";
import {auditExecutedReceipt,summarizeReceipts,validateFullFillPair,validateTwoMarketPair,validatePartialPair,validateStressPair,validateEagerDiagnostic,validateDirectDiagnostic,submitAndReconcileOnce,waitForFinalized,MANIFEST_PIN} from "./m84-metrics.mjs";
import {validateBatchFullFillPair} from "./m86-batch-metrics.mjs";
const {PublicKey,Keypair,Connection,SystemProgram,ComputeBudgetProgram,TransactionMessage,VersionedTransaction}=web3;
const H=new PublicKey(PROGRAM_ID),M=new PublicKey("MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms");
const T=new PublicKey(TOKEN_PROGRAM_ID),T22=new PublicKey("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const mode=process.env.M86_HOT_TRADE_MODE;
failMode();
function failMode(){if(!["narrow","integrated-eager","integrated-lazy"].includes(mode))throw Error("Invalid hot trade mode");}
const compact=true,layout=mode==="narrow"?1:mode==="integrated-eager"?4:6;
const batch=process.env.M86_BATCH_CLAIM==="1";
const codecProfile=process.env.M87_CODEC_SBF_PATH;
const resizeProfile=process.env.M87_RESIZE_PROFILE==="1";
if(resizeProfile&&!codecProfile)throw Error("Resize profile requires isolated codec ELF");
const codecProgram=new PublicKey(Buffer.alloc(32,0x87));
if(codecProfile&&(layout!==6||batch))throw Error("Codec profile requires serial layout-6");
const bundledSetup=process.env.M87_BUNDLED_SETUP==="1";
const seededVaults=process.env.M87_SEEDED_VAULTS==="1";
if(seededVaults&&!bundledSetup)throw Error("Seeded-vault diagnostic requires bundled maker setup");
if(bundledSetup&&(layout!==6||batch))throw Error("Bundled setup requires layout-6 serial payouts");
const batchSize=Number(process.env.M86_BATCH_SIZE??"3");
if(![3,6].includes(batchSize))throw Error("Unsupported batch size");
if(batch&&layout!==6)throw Error("Batch diagnostic requires integrated lazy layout");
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
 const proof=auditExecutedReceipt(receipt,{signature,wire,programId:program,market,bs58,allowBatchSignatures:batch&&program.equals(H)&&instructions[0].data[0]===59,...(stage==="maker-setup"?{makerSetup:{owner:payer.publicKey,opcodes:program.equals(H)?[12,13,6]:[1,2,6]}}:{})});
 result.receipts.push({stage,...proof,simulationComputeUnits:sim.value.unitsConsumed,...(stage==="initialize"&&program.equals(T)?{vaultAddress:pk(market),feePayer:pk(payer.publicKey),signerCount:message.header.numRequiredSignatures}:{}),...(proof.opcode===59&&program.equals(H)?{batchDataHex:Buffer.from(instructions[0].data).toString("hex"),signerCount:message.header.numRequiredSignatures}: {})});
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
// Deliberate negative test on a disposable offline fixture only. A signed
// withdrawal must fail specifically on locked collateral; never retry it.
async function rejectLockedWithdrawal(result,market,program,instruction,payer){
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const message=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,
  instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),instruction]}).compileToV0Message();
 const tx=new VersionedTransaction(message);tx.sign([payer]);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 const expectedError={InstructionError:[1,"InsufficientFunds"]};
 const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
 fail(JSON.stringify(sim.value.err)===JSON.stringify(expectedError),"Expected locked-collateral simulation rejection, got "+JSON.stringify(sim.value.err));
 result.pendingAttempt={stage:"rejected-withdrawal",signature,status:"submission-attempted"};
 await checkpoint();
 fail(await rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true})===signature,"Rejected withdrawal signature mismatch");
 const receipt=await waitForFinalized(rpc,signature,{expectedError});
 const proof=auditExecutedReceipt(receipt,{signature,wire,programId:program,market,bs58,expectedError});
 result.rejectedWithdrawal={...proof,expectedError,simulationError:sim.value.err,
  simulationComputeUnits:sim.value.unitsConsumed,amountBaseAtoms:"1",sendAttempts:1};
 delete result.pendingAttempt;
 await checkpoint();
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
async function verifyPayout(result,f,accounts,vaults,fee,start){
 const fill=ORDER*BigInt(f.makers.length),price=f.price??1n,gross=fill*price,state=await walletState(accounts,f);
 const makers=state.slice(0,-1),taker=state.at(-1);
 const pre=start??accounts.map((_,i)=>({base:i===accounts.length-1?FUND:FUND-ORDER,quote:FUND}));
 fail(makers.every((a,i)=>a.base===pre[i].base&&a.quote===pre[i].quote+ORDER*price)&&
  taker.base===pre.at(-1).base+fill&&taker.quote===pre.at(-1).quote-gross-fee&&
  vaults.base===0n&&vaults.quote===fee,"Final external SPL conservation mismatch");
 const sum=(rows,field)=>rows.reduce((a,x)=>a+x[field],0n);
 fail(sum(state,"base")+vaults.base===sum(pre,"base")+fill&&
  sum(state,"quote")+vaults.quote===sum(pre,"quote"),"Mint atom conservation mismatch");
 Object.assign(result,{verified:true,grossBaseAtoms:String(fill),grossQuoteAtoms:String(gross),
  payouts:makers.map((a,i)=>String(a.quote-pre[i].quote)),protocolFeeQuoteAtoms:String(fee),
  preSettlementWallets:pre,
  inventoryUtilization:{numerator:String(fill),denominator:String(BigInt(f.makers.length)*FUND)},
  finalWallets:state,finalVaults:vaults,metrics:summarizeReceipts(result.receipts)});
}
// Research-only integrated market, signed setup and complete external payouts.
async function hybrid(f,accounts,result){
 Object.assign(result,{programId:pk(H),receipts:[],rejections:[],verified:false,initialization:"signed integrated market and vaults",walletKeys:accounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}))});
 const market=key(),mk=market.publicKey,baseSigner=key(),quoteSigner=key();
 const setup=seededVaults?await planIntegratedMarketSetup(web3,H,{payer:f.payer.publicKey,market:mk,baseMint:f.baseMint,quoteMint:f.quoteMint},{
  seats:f.makers.length,vaultRentLamports:await rpc.getMinimumBalanceForRentExemption(165),
  marketRentLamports:await rpc.getMinimumBalanceForRentExemption(integratedMarketBytes(f.makers.length)),
 }):null;
 const baseVault=setup?setup.accounts.baseVault:baseSigner.publicKey;
 const quoteVault=setup?setup.accounts.quoteVault:quoteSigner.publicKey;
 if(setup)result.seededVaultSetup={base:pk(f.payer.publicKey),seeds:setup.seeds,addresses:[pk(baseVault),pk(quoteVault)]};
 const [authority,bump]=PublicKey.findProgramAddressSync([Buffer.from("vault-authority"),bytes(mk)],H);
 const n=f.makers.length,fill=ORDER*BigInt(n),fee=fill/100n;
 const prefix=320+n*(72+4*48),lazyEnd=prefix+n*16+4*(64+n*80);
 const space=layout===1?320+n*120:layout===4?prefix:lazyEnd+16+n*80;
 fail(layout!==6||n<=8,"Explicit layout-6 eight-seat research cap");
 result.layout=layout;
 result.market=pk(mk);result.priceAtoms="1";
 // Two signed classic SPL vault creations. Audit target is the actual vault
 // and SPL program, not a fabricated Hybrid instruction.
 for(const [i,[v,mint,address]] of [[baseSigner,f.baseMint,baseVault],[quoteSigner,f.quoteMint,quoteVault]].entries()){
  const rent=await rpc.getMinimumBalanceForRentExemption(165);
  const instructions=setup?setup.transactions[i].instructions:[
   SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:address,lamports:rent,space:165,programId:T}),
   ix(T,[meta(address,true),meta(mint)],Buffer.concat([Buffer.from([18]),bytes(authority)]))
  ];
  await send(result,"initialize",address,T,instructions,f.payer,setup?[]:[v]);
  fail(await amount(address,mint,authority)===0n,"Nonempty signed vault");
 }
 const rent=await rpc.getMinimumBalanceForRentExemption(space);
 if(setup)fail(setup.marketBytes===space&&setup.accounts.vaultAuthority.equals(authority),"SDK market setup layout mismatch");
 await send(result,"initialize",mk,H,setup?setup.transactions[2].instructions:[SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:mk,lamports:rent,space,programId:H}),
  ix(H,[meta(mk,true,true),meta(f.baseMint),meta(f.quoteMint),meta(baseVault),meta(quoteVault),meta(authority),meta(T)],(layout===6?Buffer.concat([Buffer.from([47,6,n]),u64(0n),u64(1n)]):Buffer.from([47,layout])))],f.payer,[market]);
 const expected=Buffer.alloc(space);
 expected.write("HYBHOTP2");expected[8]=2;expected[9]=bump;expected[10]=6;expected[11]=6;expected.writeUInt16LE(n,12);
 [mk,f.baseMint,f.quoteMint,baseVault,quoteVault].forEach((k,i)=>bytes(k).copy(expected,16+i*32));
 bytes(authority).copy(expected,224);expected.writeBigUInt64LE(1n,288);expected[296]=layout;if(layout===6){expected.writeBigUInt64LE(1n,304);expected.writeBigUInt64LE(1n,lazyEnd+8);}
 const mirror=resizeProfile?key():null;
 const profileResize=async(label,compactBytes)=>{
  if(!resizeProfile)return;
  const snap=async()=>{
   const [s,m,p]=await rpc.getMultipleAccountsInfo([mk,mirror.publicKey,f.payer.publicKey],"finalized");
   fail(s?.owner.equals(H)&&p?.owner.equals(SYS),"Resize snapshot account identity");
   return {source:{bytes:s.data.toString("hex"),lamports:s.lamports},mirror:m?{owner:pk(m.owner),bytes:m.data.toString("hex"),lamports:m.lamports}:null,sponsor:p.lamports};
  };
  const initial=label==="empty",size=72+compactBytes,minimum=await rpc.getMinimumBalanceForRentExemption(size);
  const initialRent=await rpc.getMinimumBalanceForRentExemption(72);
  const one=async(name,op,cap,sponsor=f.payer,signSponsor=true,error=null,create=false)=>{
   const feePayer=f.taker,before=await snap();
   const sponsorBefore=await rpc.getBalance(sponsor.publicKey,"finalized");
   const instruction=ix(codecProgram,[meta(mk),meta(mirror.publicKey,true,create),meta(sponsor.publicKey,true,signSponsor),meta(SYS)],Buffer.concat([Buffer.from([op]),u64(cap)]));
   const {blockhash}=await rpc.getLatestBlockhash("confirmed");
   const instructions=[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...(create?[SystemProgram.createAccount({fromPubkey:feePayer.publicKey,newAccountPubkey:mirror.publicKey,lamports:initialRent,space:72,programId:codecProgram})]:[]),instruction];
   const message=new TransactionMessage({payerKey:feePayer.publicKey,recentBlockhash:blockhash,instructions}).compileToV0Message();
   const tx=new VersionedTransaction(message);tx.sign([feePayer,...(create?[mirror]:[]),...(signSponsor?[sponsor]:[])]);
   const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
   const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
   fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Wrong resize simulation "+name+" "+JSON.stringify(sim.value.err));
   const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:error!==null}),reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
   const proof=auditExecutedReceipt(receipt,{signature,wire,programId:codecProgram,market:mirror.publicKey,bs58,expectedError:error});
   const after=await snap(),sponsorAfter=await rpc.getBalance(sponsor.publicKey,"finalized");
   fail(JSON.stringify(before.source)===JSON.stringify(after.source),"Mirror mutated live source");
   if(error){
    fail(JSON.stringify(before)===JSON.stringify(after)&&sponsorBefore===sponsorAfter,"Rejected resize changed state or rent");
   }else{
    const payload=Buffer.from(after.mirror.bytes,"hex");
    fail(after.mirror.owner===pk(codecProgram)&&payload.length===size&&after.mirror.lamports===minimum&&payload.subarray(0,8).equals(Buffer.from("M87MIRR1"))&&payload.subarray(8,40).equals(bytes(mk))&&payload.subarray(40,72).equals(bytes(f.payer.publicKey)),"Invalid mirror bytes or rent");
    const oldRent=create?initialRent:before.mirror.lamports;
    fail(sponsorBefore-sponsorAfter===minimum-oldRent,"Wrong actual top-up or refund");
   }
   const observed={name,label,error,...proof,signerCount:message.header.numRequiredSignatures,mirrorBytes:after.mirror?after.mirror.bytes.length/2:0,mirrorLamports:after.mirror?.lamports??0,sponsorDelta:sponsorAfter-sponsorBefore,rollbackSha256:error?hash(Buffer.from(JSON.stringify(before))):null};
   (result.resizeProfiles??=[]).push(observed);console.log(JSON.stringify({resizeProfile:observed}));await checkpoint();
  };
  if(initial){await one("initialize",1,100000000n,f.payer,true,null,true);return;}
  if(label==="resting"){
   await one("unsigned-growth",2,100000000n,f.payer,false,{InstructionError:[1,"MissingRequiredSignature"]});
   await one("capped-growth",2,0n,f.payer,true,{InstructionError:[1,"InsufficientFunds"]});
   await one("late-growth-rollback",3,100000000n,f.payer,true,{InstructionError:[1,{Custom:87}]});
  }
  if(label==="paid"){
   await one("substituted-refund",2,0n,f.makers[0],false,{InstructionError:[1,"InvalidSeeds"]});
   await one("late-shrink-rollback",3,0n,f.payer,false,{InstructionError:[1,{Custom:87}]});
  }
  await one(label,2,100000000n,f.payer,label!=="paid");
 };
 const profile=async(label)=>{
  if(!codecProfile)return;
  const before=await rpc.getAccountInfo(mk,"finalized");
  const {blockhash}=await rpc.getLatestBlockhash("confirmed");
  const message=new TransactionMessage({payerKey:f.payer.publicKey,recentBlockhash:blockhash,instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),ix(codecProgram,[meta(mk)],Buffer.from([0]))]}).compileToV0Message();
  const tx=new VersionedTransaction(message);tx.sign([f.payer]);
  const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
  const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
  fail(sim.value.err===null,"Codec profile failed "+label+" "+JSON.stringify(sim.value.err));
  const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:false}),reconcile:sig=>waitForFinalized(rpc,sig)});
  const proof=auditExecutedReceipt(receipt,{signature,wire,programId:codecProgram,market:mk,bs58});
  const logs=receipt.meta.logMessages??[],find=tag=>logs.findIndex(x=>x==="Program log: "+tag);
  const remaining=tag=>{const i=find(tag);const match=logs[i+1]?.match(/([0-9]+) units remaining/);fail(i>=0&&match,"Missing CU marker "+tag);return Number(match[1]);};
  const encodeCU=remaining("M87_CODEC_ENCODE")-remaining("M87_CODEC_DECODE"),decodeCU=remaining("M87_CODEC_DECODE")-remaining("M87_CODEC_COMPARE");
  const sizes=logs.find(x=>x.startsWith("Program log: M87_CODEC_BYTES "))?.match(/M87_CODEC_BYTES (\d+) (\d+) (\d+)$/);
  fail(sizes&&Number(sizes[1])===before.data.length&&Number(sizes[3])===before.data.length*2+14&&encodeCU>0&&decodeCU>0,"Invalid codec profile");
  const after=await rpc.getAccountInfo(mk,"finalized");fail(after?.owner.equals(before.owner)&&after.lamports===before.lamports&&after.data.equals(before.data),"Read-only codec changed market");
  const row={label,...proof,fixedBytes:Number(sizes[1]),compactBytes:Number(sizes[2]),workspaceBytes:Number(sizes[3]),encodeCU,decodeCU,marketSha256:hash(before.data)};
  (result.codecProfiles??=[]).push(row);console.log(JSON.stringify({codecProfile:row}));await checkpoint();
  await profileResize(label,row.compactBytes);
 };
 const check=async label=>{
  const a=await rpc.getAccountInfo(mk,"finalized");
  fail(a?.owner.equals(H)&&a.lamports===rent&&a.data.equals(expected),"Integrated ledger bytes mismatch: "+label);
 };
 await check("init");await profile("empty");
 const seat=i=>320+i*72,order=i=>320+n*72+i*(layout===1?48:96);
 const collateral=(op,i,asset,atoms)=>{const data=Buffer.alloc(20);data[0]=op;data[1]=asset;data.writeBigUInt64LE(atoms,2);data.writeUInt16LE(i,10);data.writeBigUInt64LE(1n,12);
  return ix(H,[meta(mk,true),meta(f.makers[i].publicKey,false,true),meta(baseVault,asset===0),meta(quoteVault,asset===1),
   meta(asset===0?accounts[i].base:accounts[i].quote,true),...((compact&&op!==13)?[]:[meta(asset===0?f.baseMint:f.quoteMint)]),meta(authority),meta(T)],data);};
 const place=i=>{const data=Buffer.alloc(51);data[0]=6;data.writeUInt16LE(i,1);data.writeBigUInt64LE(1n,3);data.writeBigUInt64LE(ORDER,11);
  data.writeBigUInt64LE(1n,27);data.writeBigUInt64LE(1n,43);
  return ix(H,[meta(mk,true),meta(f.makers[i].publicKey,false,true)],data);};
 for(const [i,maker] of f.makers.entries()){
  const sdkPlan=bundledSetup?planIntegratedMakerSetup(H,{market:mk,maker:maker.publicKey,baseVault,quoteVault,baseMint:f.baseMint,quoteMint:f.quoteMint,wallet:accounts[i].base,vaultAuthority:authority,tokenProgram:T},{
   side:"ask",index:i,depositAmount:ORDER,baseQty:ORDER,priceX64:Q,sqrtPriceX64:Q,
  }):null;
  const [register,deposit,orderIx]=sdkPlan?sdkPlan.instructions:[
   ix(H,[meta(mk,true),meta(maker.publicKey,false,true)],Buffer.from([12,i,0])),collateral(13,i,0,ORDER),place(i),
  ];
  if(bundledSetup&&i===0){
   const watched=[mk,baseVault,quoteVault,accounts[i].base,accounts[i].quote];
   const snapshot=async()=>{const a=await rpc.getMultipleAccountsInfo(watched,"finalized");fail(a.every(Boolean),"Missing setup rollback account");return a.map(x=>({owner:pk(x.owner),lamports:x.lamports,data:x.data.toString("hex")}));};
   const before=await snapshot(),bad=ix(H,orderIx.keys,Buffer.from(orderIx.data));
   bad.data.writeBigUInt64LE(2n,3);
   const {blockhash}=await rpc.getLatestBlockhash("confirmed");
   const message=new TransactionMessage({payerKey:maker.publicKey,recentBlockhash:blockhash,
    instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),register,deposit,bad]}).compileToV0Message();
   const tx=new VersionedTransaction(message);tx.sign([maker]);
   const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]),error={InstructionError:[3,"InvalidSeeds"]};
   const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
   fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Unexpected setup rejection "+JSON.stringify(sim.value.err));
   result.pendingAttempt={stage:"rejected-maker-setup",signature,status:"submission-attempted"};await checkpoint();
   const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true}),reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
   const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market:mk,bs58,expectedError:error,makerSetup:{owner:maker.publicKey,opcodes:[12,13,6]}});
   fail(JSON.stringify(before)===JSON.stringify(await snapshot()),"Rejected maker setup changed market or SPL state");
   result.setupRejection={...proof,error,rollbackSha256:hash(Buffer.from(JSON.stringify(before)))};
   delete result.pendingAttempt;await checkpoint();
  }
  if(bundledSetup)await send(result,"maker-setup",mk,H,[register,deposit,orderIx],maker);
  else await send(result,"initialize",mk,H,[register],maker);
  bytes(maker.publicKey).copy(expected,seat(i));expected.writeBigUInt64LE(1n,seat(i)+32);
  if(!bundledSetup){await check("seat");await send(result,"deposit",mk,H,[deposit],maker);}
  expected.writeBigUInt64LE(ORDER,seat(i)+40);expected.writeBigUInt64LE(ORDER*BigInt(i+1),176);
  if(!bundledSetup){await check("deposit");await send(result,"place",mk,H,[orderIx],maker);}
  expected.writeBigUInt64LE(0n,seat(i)+40);expected.writeBigUInt64LE(ORDER,seat(i)+48);
  expected.writeBigUInt64LE(1n,order(i)+8);expected.writeBigUInt64LE(1n,order(i)+24);
  expected.writeBigUInt64LE(ORDER,order(i)+32);expected.writeBigUInt64LE(BigInt(i+1),order(i)+40);
  expected.writeBigUInt64LE(BigInt(i+2),288);
  await check("place");
 }
 result.preTradeFootprint=await footprint([mk,baseVault,quoteVault]);
 await profile("resting");
 const start=await walletState(accounts,f),taker=accounts.at(-1);
 fail(start.every((a,i)=>a.base===(i<n?FUND-ORDER:FUND)&&a.quote===FUND)&&await amount(baseVault,f.baseMint,authority)===fill&&await amount(quoteVault,f.quoteMint,authority)===0n,"Pretrade conservation");
 const trade=(limit,dest=taker.base,swapVaults=false)=>ix(H,[meta(mk,true),meta(f.taker.publicKey,false,true),
  meta(swapVaults?quoteVault:baseVault,true),meta(swapVaults?baseVault:quoteVault,true),meta(dest,true),meta(taker.quote,true),
  ...(compact?[]:[meta(f.baseMint),meta(f.quoteMint)]),meta(authority),meta(T)],Buffer.concat([Buffer.from([layout===6?50:48]),u64(fill),u64(limit)]));
 // Failed limit, swapped vaults and late outgoing CPI failure, no state
 // changes including every external wallet and the incoming quote vault.
 const frozen=key().publicKey,fd=classicTokenBytes(f.baseMint,f.taker.publicKey,0n);fd[108]=2;
 await seed(frozen,T,fd);
 const wrongMint=key().publicKey;
 await seed(wrongMint,T,classicTokenBytes(f.quoteMint,f.taker.publicKey,0n));
 const observed=[mk,baseVault,quoteVault,...accounts.flatMap(a=>[a.base,a.quote]),frozen,wrongMint];
 const snapshot=async()=>{const a=await rpc.getMultipleAccountsInfo(observed,"finalized");fail(a.every(Boolean),"Missing rollback account");return a.map(x=>({owner:pk(x.owner),lamports:x.lamports,bytes:x.data.toString("hex")}));};
 for(const [name,instruction,error] of [
  ["price-limit",trade(fill+fee-1n),{InstructionError:[1,"InsufficientFunds"]}],
  ["swapped-vaults",trade(fill+fee,taker.base,true),{InstructionError:[1,"InvalidAccountData"]}],
  ["wrong-mint",trade(fill+fee,wrongMint),{InstructionError:[1,"InvalidAccountData"]}],
  ["frozen-outgoing",trade(fill+fee,frozen),{InstructionError:[1,{Custom:17}]}]
 ]){
  const before=await snapshot();
  const {blockhash}=await rpc.getLatestBlockhash("confirmed");
  const message=new TransactionMessage({payerKey:f.taker.publicKey,recentBlockhash:blockhash,
   instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),instruction]}).compileToV0Message();
  const tx=new VersionedTransaction(message);tx.sign([f.taker]);
  const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
  const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
  fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Wrong rejection "+name+": "+JSON.stringify(sim.value.err));
  const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true}),
   reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
  const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market:mk,bs58,expectedError:error});
  const after=await snapshot();
  fail(JSON.stringify(before)===JSON.stringify(after),"Failed trade changed state "+name);
  const logs=receipt.meta.logMessages??[];
  if(name==="frozen-outgoing"){
   const success=logs.findIndex(l=>l==="Program "+pk(T)+" success");
   const failure=logs.findIndex(l=>l.startsWith("Program "+pk(T)+" failed:"));
   fail(success>=0&&failure>success,"Expected successful incoming then failed outgoing token CPI");
  }
  result.rejections.push({name,error,...proof,rollbackSha256:hash(Buffer.from(JSON.stringify(before)))});
  await checkpoint();
 }
 await send(result,"execute",mk,H,[trade(fill+fee)],f.taker);
 expected.writeBigUInt64LE(0n,176);expected.writeBigUInt64LE(layout===6?0n:fill,184);expected.writeBigUInt64LE(fee,216);
 if(layout===6){expected.writeBigUInt64LE(fill,200);expected.writeBigUInt64LE(fill,272);expected.writeBigUInt64LE(2n,304);const e=prefix+n*16;expected.writeBigUInt64LE(1n,e);expected.writeBigUInt64LE(1n,e+24);expected.writeBigUInt64LE(1n,e+40);}
 for(let i=0;i<n;i++){
  expected.writeBigUInt64LE(0n,seat(i)+48);expected.writeBigUInt64LE(layout===6?0n:ORDER,seat(i)+56);
  if(layout===6){const r=prefix+n*16+64+i*80;bytes(f.makers[i].publicKey).copy(expected,r);[1n,BigInt(i+1),ORDER,ORDER,ORDER,ORDER/100n].forEach((v,j)=>expected.writeBigUInt64LE(v,r+32+j*8));expected.writeBigUInt64LE(ORDER,prefix+i*16);}
  expected.fill(0,order(i),order(i)+48);
 }
 await check("execute");await profile("pending");
 fail(await amount(baseVault,f.baseMint,authority)===0n&&await amount(quoteVault,f.quoteMint,authority)===fill+fee,"Post-trade vaults");
 const recordClaim=i=>{
  expected.writeBigUInt64LE(0n,seat(i)+56);
  if(layout===6){const left=fill-ORDER*BigInt(i+1);expected.writeBigUInt64LE(left,200);expected.writeBigUInt64LE(left,272);expected.writeBigUInt64LE(0n,prefix+i*16);expected.writeBigUInt64LE((1n<<BigInt(i+1))-1n,prefix+n*16+48);}
  else expected.writeBigUInt64LE(fill-ORDER*BigInt(i+1),184);
 };
 if(batch){
  const batchIx=(indices,{frozenDest=null,missingSigner=false,wrongGeneration=false,alias=false}={})=>{
   const rows=indices.map((i,j)=>{const r=Buffer.alloc(19);r[0]=1;r.writeBigUInt64LE(1n,1);r.writeUInt16LE(i,9);r.writeBigUInt64LE(wrongGeneration&&j===indices.length-1?2n:1n,11);return r;});
   return ix(H,[meta(mk,true),meta(baseVault,true),meta(quoteVault,true),meta(authority),meta(T),
    ...indices.flatMap((i,j)=>[meta(f.makers[i].publicKey,false,!(missingSigner&&j===indices.length-1)),meta(alias&&j===indices.length-1?accounts[indices[0]].quote:frozenDest&&j===indices.length-1?frozenDest:accounts[i].quote,true)])],Buffer.concat([Buffer.from([59,indices.length]),rows[0].subarray(0,9),...rows.map(r=>r.subarray(9))]));
  };
  result.batchRejections=[];result.batchSize=batchSize;
  const rejectBatch=async(name,instruction,signers,error,late=false,extra=[])=>{
   const watched=[...observed,...extra];
   const snap=async()=>{const a=await rpc.getMultipleAccountsInfo(watched,"finalized");fail(a.every(Boolean),"Missing batch rollback account");return a.map(x=>({owner:pk(x.owner),lamports:x.lamports,bytes:x.data.toString("hex")}));};
   const before=await snap();
   const {blockhash}=await rpc.getLatestBlockhash("confirmed");
   const message=new TransactionMessage({payerKey:signers[0].publicKey,recentBlockhash:blockhash,instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),instruction]}).compileToV0Message();
   const tx=new VersionedTransaction(message);tx.sign(signers);
   const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
   const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
   fail(JSON.stringify(sim.value.err)===JSON.stringify(error),"Wrong batch rejection "+name+": "+JSON.stringify(sim.value.err));
   const {receipt}=await submitAndReconcileOnce({signature,sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:true}),reconcile:sig=>waitForFinalized(rpc,sig,{expectedError:error})});
   const proof=auditExecutedReceipt(receipt,{signature,wire,programId:H,market:mk,bs58,expectedError:error,allowBatchSignatures:true});
   fail(JSON.stringify(before)===JSON.stringify(await snap()),"Failed batch changed state "+name);
   const logs=receipt.meta.logMessages??[];
   const failure=logs.findIndex(l=>l.startsWith("Program "+pk(T)+" failed:"));
   const successfulCpisBeforeFailure=failure<0?0:logs.slice(0,failure).filter(l=>l==="Program "+pk(T)+" success").length;
   if(late)fail(successfulCpisBeforeFailure===instruction.data[1]-1,"Missing all prior token CPIs before late rollback");
   result.batchRejections.push({name,error,...proof,lateCpi:late,successfulCpisBeforeFailure,rollbackSha256:hash(Buffer.from(JSON.stringify(before)))});
   await checkpoint();
  };
  if(n>1){
   const indices=[0,1],signers=indices.map(i=>f.makers[i]);
   await rejectBatch("missing-signer",batchIx(indices,{missingSigner:true}),[signers[0]],{InstructionError:[1,"MissingRequiredSignature"]});
   await rejectBatch("destination-alias",batchIx(indices,{alias:true}),signers,{InstructionError:[1,"InvalidAccountData"]});
   await rejectBatch("late-generation",batchIx(indices,{wrongGeneration:true}),signers,{InstructionError:[1,"InvalidSeeds"]});
   const full=Array.from({length:Math.min(n,batchSize)},(_,i)=>i);
   const frozenQuote=key().publicKey,fd=classicTokenBytes(f.quoteMint,f.makers[full.at(-1)].publicKey,0n);fd[108]=2;await seed(frozenQuote,T,fd);
   await rejectBatch("late-frozen",batchIx(full,{frozenDest:frozenQuote}),full.map(i=>f.makers[i]),{InstructionError:[1,{Custom:17}]},true,[frozenQuote]);
   const oversized=batchIx(indices);oversized.data[1]=7;
   await rejectBatch("oversized-count",oversized,signers,{InstructionError:[1,"InvalidInstructionData"]});
  }
  for(let start=0;start<n;start+=batchSize){
   const indices=Array.from({length:Math.min(batchSize,n-start)},(_,j)=>start+j),signers=indices.map(i=>f.makers[i]);
   await send(result,"payout",mk,H,[batchIx(indices)],signers[0],signers.slice(1));
   indices.forEach(recordClaim);await check("batch payout");
  }
  await rejectBatch("replay",batchIx([0]),[f.makers[0]],{InstructionError:[1,"InvalidSeeds"]});
 }else{
  for(const [i,maker] of f.makers.entries()){
   await send(result,"payout",mk,H,[layout===6?collateral(52,i,1,1n):collateral(14,i,1,ORDER)],maker);
   recordClaim(i);await check("payout");
  }
 }
 await profile("paid");
 result.footprint=await footprint([mk,baseVault,quoteVault]);
 await verifyPayout(result,f,accounts,{base:await amount(baseVault,f.baseMint,authority),quote:await amount(quoteVault,f.quoteMint,authority)},fee,start);
 return result;
}
function manifestBook(data,f,baseVault,quoteVault){
 fail(data.length>=256&&data.readBigUInt64LE(0)===4859840929024028656n&&data[8]===0&&
  data[9]===6&&data[10]===6&&[f.baseMint,f.quoteMint,baseVault,quoteVault].every((k,i)=>data.subarray(16+32*i,48+32*i).equals(bytes(k)))&&
  data.readUInt32LE(152)===data.length-256,"Manifest market layout/domain mismatch");
 const used=new Set(),dynamic=data.subarray(256);
 function nodes(root){
  const stack=[[root,NIL]],out=[];
  while(stack.length){const [offset,parent]=stack.pop();if(offset===NIL)continue;
   fail(offset%80===0&&offset+80<=dynamic.length&&!used.has(offset),"Manifest tree offset/alias mismatch");
   used.add(offset);fail(dynamic.readUInt32LE(offset+8)===parent,"Manifest tree parent mismatch");
   out.push({offset,body:dynamic.subarray(offset+16,offset+80)});
   stack.push([dynamic.readUInt32LE(offset),offset],[dynamic.readUInt32LE(offset+4),offset]);
  }return out;
 }
 const seats=new Map(nodes(data.readUInt32LE(172)).map(({offset,body})=>[offset,{owner:new PublicKey(body.subarray(0,32)),
  base:body.readBigUInt64LE(32),quote:body.readBigUInt64LE(40)}]));
 const bids=nodes(data.readUInt32LE(156)),asks=nodes(data.readUInt32LE(164)).map(({body})=>{
  const seat=seats.get(body.readUInt32LE(32));fail(seat&&body[40]===0&&body[41]===0&&body.readUInt32LE(36)===0,"Unsupported Manifest resting order");
  return {owner:seat.owner,base:body.readBigUInt64LE(16),sequence:body.readBigUInt64LE(24),
   price:body.readBigUInt64LE(0)+(body.readBigUInt64LE(8)<<64n)};
 });
 fail(bids.length===0,"Unexpected Manifest bids");
 return {seats:[...seats.values()],asks};
}
async function manifest(f,accounts,result){
 Object.assign(result,{programId:pk(M),receipts:[],verified:false,initialization:"signed core market and seat initialization"});
 const market=key(),mk=market.publicKey,price=f.price??1n;
 result.market=pk(mk);result.priceAtoms=String(price);
 const vault=m=>PublicKey.findProgramAddressSync([Buffer.from("vault"),bytes(mk),bytes(m)],M)[0];
 const baseVault=vault(f.baseMint),quoteVault=vault(f.quoteMint);
 const rent=await rpc.getMinimumBalanceForRentExemption(256);
 await send(result,"initialize",mk,M,[SystemProgram.createAccount({fromPubkey:f.payer.publicKey,newAccountPubkey:mk,
  space:256,lamports:rent,programId:M}),ix(M,[meta(f.payer.publicKey,true,true),meta(mk,true),meta(SYS),
  meta(f.baseMint),meta(f.quoteMint),meta(baseVault,true),meta(quoteVault,true),meta(T),meta(T22)],Buffer.from([0]))],f.payer,[market]);
 const balances=(op,maker,tokenAccount,vault,mint,quantity=ORDER)=>ix(M,[meta(maker.publicKey,true,true),meta(mk,true),
  meta(tokenAccount,true),meta(vault,true),meta(T),meta(mint)],Buffer.concat([Buffer.from([op]),u64(quantity),Buffer.from([0])]));
 for(const [i,maker] of f.makers.entries()){
  const prefix=[meta(maker.publicKey,true,true),meta(mk,true),meta(SYS)];
  const register=ix(M,prefix,Buffer.from([1])),deposit=balances(2,maker,accounts[i].base,baseVault,f.baseMint);
  const data=Buffer.concat([Buffer.from([6,0]),u32(0),u32(1),u64(ORDER),u32(f.partial?i+(f.stress?2:1):Number(price)),Buffer.from([0,0]),u32(0),Buffer.from([0])]);
  const orderIx=ix(M,prefix,data);
  if(bundledSetup)await send(result,"maker-setup",mk,M,[register,deposit,orderIx],maker);
  else{await send(result,"initialize",mk,M,[register],maker);await send(result,"deposit",mk,M,[deposit],maker);await send(result,"place",mk,M,[orderIx],maker);}
 }
 const readBook=async()=>{const a=await rpc.getAccountInfo(mk,"finalized");fail(a?.owner.equals(M),"Manifest market owner mismatch");
  return manifestBook(a.data,f,baseVault,quoteVault);};
 const fill=ORDER*BigInt(f.makers.length),gross=fill*price;
 async function checkOpen(){
  const book=await readBook(),vaultBase=await amount(baseVault,f.baseMint,baseVault);
  fail(book.asks.length===f.makers.length&&book.seats.length===f.makers.length&&
   f.makers.every(m=>book.asks.filter(o=>o.owner.equals(m.publicKey)&&o.base===ORDER&&o.price===price*10n**18n).length===1)&&
   book.seats.every(s=>s.base===0n&&s.quote===0n)&&vaultBase===fill&&
   await amount(quoteVault,f.quoteMint,quoteVault)===0n,"Manifest pre-trade collateral mismatch");
  result.preTradeFootprint=await footprint([mk,baseVault,quoteVault]);
  return {market:pk(mk),priceAtoms:String(price),lockedBaseAtoms:String(fill),vaultBaseAtoms:String(vaultBase),slot:result.preTradeFootprint.slot};
 }
 async function finish(){
 await checkOpen();
 const start=await walletState(accounts,f),taker=accounts.at(-1);
 await send(result,"execute",mk,M,[ix(M,[meta(f.taker.publicKey,true,true),meta(mk,true),meta(SYS),
  meta(taker.base,true),meta(taker.quote,true),meta(baseVault,true),meta(quoteVault,true),meta(T)],
  Buffer.concat([Buffer.from([4]),u64(gross),u64(fill),Buffer.from([0,0])]))],f.taker);
 const post=await readBook();
 fail(post.asks.length===0&&f.makers.every(m=>post.seats.filter(s=>s.owner.equals(m.publicKey)&&s.base===0n&&s.quote===ORDER*price).length===1),
  "Manifest executed fill/seat mismatch");
 for(const [i,maker] of f.makers.entries())
  await send(result,"payout",mk,M,[balances(3,maker,accounts[i].quote,quoteVault,f.quoteMint,ORDER*price)],maker);
 const final=await readBook();fail(final.asks.length===0&&final.seats.every(s=>s.base===0n&&s.quote===0n),"Manifest residual liability");
 result.footprint=await footprint([mk,baseVault,quoteVault]);
 await verifyPayout(result,f,accounts,{base:await amount(baseVault,f.baseMint,baseVault),quote:await amount(quoteVault,f.quoteMint,quoteVault)},0n,start);
 return result;
 }
 if(f.deferSettlement)return {checkOpen,finish};
 return finish();
}
async function main(){
 const endpoint=new URL(process.env.SOLANA_RPC_URL||"http://127.0.0.1:8899");
 fail(endpoint.protocol==="http:"&&endpoint.hostname==="127.0.0.1"&&endpoint.port&&endpoint.pathname==="/"&&
  !endpoint.username&&!endpoint.password&&!endpoint.search&&!endpoint.hash&&process.env.M84_OFFLINE_FIXTURE==="1",
  "Explicit isolated offline Surfpool required");
 url=endpoint.href;
 // web3.js must never wait indefinitely for HTTP or retry HTTP 429.
 const boundedFetch=(input,init)=>fetch(input,{...init,signal:AbortSignal.timeout(10000),redirect:"error"});
 rpc=new Connection(url,{commitment:"confirmed",disableRetryOnRateLimit:true,fetch:boundedFetch});
 genesis=new PublicKey(await rpc.getGenesisHash());
 const rev=path=>execFileSync("git",["-C",path,"rev-parse","HEAD"],{encoding:"utf8"}).trim();
 const hybridCommit=rev(".."),manifestCommit=rev(process.env.MANIFEST_REPO);
 fail(hybridCommit===process.env.HYBRID_BENCHMARK_COMMIT&&manifestCommit===MANIFEST_PIN,"Unpinned checkout");
 const dir=resolve(process.env.M84_EVIDENCE_DIR||".m84-evidence");await mkdir(dir,{recursive:true,mode:0o700});
 const selected=[Number(process.env.M84_CASE_MAKERS)];
 fail(selected.every(m=>[1,8].includes(m)),"Unknown benchmark case selection");
 const trial=Number(process.env.M86_FIXTURE_TRIAL??"0");
 fail(Number.isSafeInteger(trial)&&trial>=0&&trial<20,"Invalid fixture trial");
 const report={schemaVersion:1,kind:codecProfile?"m87-compact-profile":seededVaults?"m87-seeded-vaults":bundledSetup?"m87-bundled-setup":batch?"m86-batch-claim":"m86-competitive-reentry",mode,network:"offline-surfpool",selectedMakers:selected,
  fixtureScheme:FIXTURE_SCHEME,fixtureTrial:trial,
  hybridCommit,manifestCommit,genesis:pk(genesis),...(process.env.M86_PROFILE_ONLY==="1"?{instrumented:true}:{}),toolchain:{node:process.version,
   solana:execFileSync("solana",["--version"],{encoding:"utf8"}).trim(),
   rust:execFileSync("rustc",["--version"],{encoding:"utf8"}).trim(),
   surfpool:execFileSync("surfpool",["--version"],{encoding:"utf8"}).trim(),
   surfpoolBinarySha256:process.env.M84_SURFPOOL_SHA256||null,
   runner:process.env.GITHUB_RUN_ID||"local",job:process.env.GITHUB_JOB||"local",
   caseMakers:selected.join(","),arch:process.arch},cases:[],complete:false,
  unmeasured:[]};
 const evidencePath=join(dir,"m86-competitive-reentry.json");
 checkpoint=async()=>{
  const next=evidencePath+".next";
  await writeFile(next,json(report),{mode:0o600});
  await rename(next,evidencePath);
 };
 await checkpoint();
 try{
  report.hybridBuild=await deploy(H,process.env.HYBRID_SBF_PATH);
  if(codecProfile)report.codecBuild=await deploy(codecProgram,codecProfile);
  report.manifestBuild=await deploy(M,process.env.MANIFEST_SBF_PATH);
  await checkpoint();
  for(const selection of selected){
   key=fixtureKeyFactory(Keypair,{selection,trial,offline:true});
   const makers=selection===2?1:[4,5].includes(selection)?2:selection;
   const f={makers:Array.from({length:makers},key),taker:key(),payer:key(),baseMint:key().publicKey,quoteMint:key().publicKey};
   // Distinct newly generated actor accounts: issue funding once per actor,
   // then wait for all finalized balances concurrently. No trade is parallelized.
   const funding=await Promise.all([f.payer,f.taker,...f.makers].map(async actor=>{
    fail(!(await rpc.getAccountInfo(actor.publicKey,"confirmed")),"Expected unused disposable actor");
    const signature=await rpc.requestAirdrop(actor.publicKey,2000000000);
    return {actor,signature};
   }));
   await Promise.all(funding.map(async({actor,signature})=>{
    await waitForFinalized(rpc,signature,{receiptRequired:false});
    fail(await rpc.getBalance(actor.publicKey,"finalized")>=2000000000,"Airdrop funding unavailable in finalized bank");
   }));
   const supply=2n*BigInt(makers+1)*FUND;
   for(const mint of [f.baseMint,f.quoteMint]){
    const data=classicMintBytes(f.payer.publicKey);data.writeBigUInt64LE(supply,36);await seed(mint,T,data);
   }
   const h=await externalAccounts(f),m=await externalAccounts(f);
   const row={name:selection===5?"adverse-price-collateral-stress":selection===4?"partial-fill-cancel-replace-retry":selection===2?"two-market-inventory":makers===1?"one-maker-one-level-full-fill":"eight-maker-fanout-full-fill",makers,
    baseMint:pk(f.baseMint),quoteMint:pk(f.quoteMint),makerOwners:f.makers.map(x=>pk(x.publicKey)),
    taker:pk(f.taker.publicKey),orderBaseAtoms:String(ORDER),initialMakerBaseAtoms:String(FUND),initialMakerQuoteAtoms:String(FUND),
    initialTakerBaseAtoms:String(FUND),initialTakerQuoteAtoms:String(FUND),baseDecimals:6,quoteDecimals:6};
   report.cases.push(row);
   row.hybrid={};row.manifest={};
   await hybrid(f,h,row.hybrid);
   await manifest(f,m,row.manifest);
   row.manifest.walletKeys=m.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}));
   if(batch)validateBatchFullFillPair(row,batchSize);else validateFullFillPair(row);
   await checkpoint();
  }
  if(codecProfile)fail(report.cases.every(c=>c.hybrid.codecProfiles?.map(x=>x.label).join(",")==="empty,resting,pending,paid"),"Missing codec profiles");
  if(resizeProfile)fail(report.cases.every(c=>c.hybrid.resizeProfiles?.map(x=>x.name).join(",")==="initialize,unsigned-growth,capped-growth,late-growth-rollback,resting,pending,substituted-refund,late-shrink-rollback,paid"),"Missing funded resize evidence");
  report.complete=true;
 }catch(error){report.error=error.message;throw error;}
 finally{await checkpoint();}
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
