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
import {indexedInitializeMarket,indexedRegisterSeat,indexedTransferCollateral,indexedPlaceOrder,indexedCancelOrder,indexedExecuteActive} from "../../sdk/src/indexed-instructions.mjs";
import {decodeIndexedLiabilities} from "../../sdk/src/indexed-state.mjs";
import {prepareIndexedClaims} from "../../sdk/src/indexed-settlement-rpc.mjs";
import {planIndexedVaultProvisioning} from "../../sdk/src/indexed-vault-plan.mjs";
import {planIndexedMakerSetup,groupIndexedMakerSetups,compileIndexedTransaction} from "../../sdk/src/indexed-transaction-plan.mjs";
import {auditPlannedReceipt} from "./m87-planned-receipt.mjs";
const indexedPair=process.env.M87_INDEXED_PAIR==="1";
const batchedPair=process.env.M87_BATCHED_RESOURCE_PAIR==="1";
fail(!batchedPair||indexedPair,"Explicit indexed batch diagnostic required");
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
async function send(result,stage,market,program,instructions,payer,others=[],simulateTimeout=false,planned=null){
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const allInstructions=[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...instructions];
 const signers=[...new Map([payer,...others].map(k=>[pk(k.publicKey),k])).values()];
 const tx=planned?compileIndexedTransaction(web3,{payer:payer.publicKey,recentBlockhash:blockhash,instructions:allInstructions,requiredSigners:signers.map(k=>k.publicKey),lookupTables:planned.tables??[]}).transaction:
  new VersionedTransaction(new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,instructions:allInstructions}).compileToV0Message());
 tx.sign(planned?signers:[payer,...others]);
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
 const proof=planned?auditPlannedReceipt(receipt,{signature,wire,programId:program,market,bs58,transaction:tx,tables:planned.tables??[],expectedSigners:signers.map(k=>k.publicKey),opcodes:planned.opcodes}):auditExecutedReceipt(receipt,{signature,wire,programId:program,market,bs58});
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
// Explicit isolated candidate: preserve the original full-fill economics,
// individual payouts, receipt auditing and Manifest comparator. Signed vault
// creation included separately in resource aggregation; external wallets/mints seeded.
async function indexedFullFill(f,accounts,result){
 fail(f.partial?f.makers.length===2:[1,8].includes(f.makers.length),"Unsupported indexed fixture");
 const market=key(),mk=market.publicKey,payer=f.payer,price=f.price??1n;
 const [authority]=PublicKey.findProgramAddressSync([Buffer.from("vault-authority"),bytes(mk)],H);
 const provision=await planIndexedVaultProvisioning(web3,{payer:payer.publicKey,market:mk,baseMint:f.baseMint,quoteMint:f.quoteMint,vaultAuthority:authority,tokenProgram:T,rentLamports:await rpc.getMinimumBalanceForRentExemption(165)});
 const {baseVault,quoteVault}=provision;
 const custody={market:mk,baseMint:f.baseMint,quoteMint:f.quoteMint,baseVault,quoteVault,
  vaultAuthority:authority,tokenProgram:T,sponsor:payer.publicKey,systemProgram:SYS};
 const cap=10000000n,fill=ORDER*BigInt(f.makers.length),gross=fill*price,fee=gross/100n;
 Object.assign(result,{programId:pk(H),market:pk(mk),priceAtoms:String(price),receipts:[],
  verified:false,initialization:"signed indexed market and seeded-address SPL vault creation",vaultSetupReceipts:[]});
 if(batchedPair){
  for(const vault of provision.vaults)fail(!(await rpc.getAccountInfo(vault.address,"confirmed")),"Vault already exists");
  const setup={receipts:[]};
  await send(setup,"initialize",baseVault,T,provision.vaults.flatMap(v=>v.instructions),payer,[],false,{opcodes:[18,18]});
  result.vaultSetupReceipts.push(...setup.receipts);
  for(const vault of provision.vaults)fail(await amount(vault.address,vault.mint,authority)===0n,"Signed vault initialization mismatch");
 }else for(const vault of provision.vaults){
  fail(!(await rpc.getAccountInfo(vault.address,"confirmed")),"Vault already exists");
  const setup={receipts:[]};
  await send(setup,"initialize",vault.address,T,vault.instructions,payer);
  result.vaultSetupReceipts.push(...setup.receipts);
  fail(await amount(vault.address,vault.mint,authority)===0n,"Signed vault initialization mismatch");
 }
 const rent=await rpc.getMinimumBalanceForRentExemption(404);
 await send(result,"initialize",mk,H,[SystemProgram.createAccount({fromPubkey:payer.publicKey,
  newAccountPubkey:mk,space:404,lamports:rent,programId:H}),
  indexedInitializeMarket(H,custody,{layout:8,capacity:f.makers.length,sqrtPriceX64:Q})],payer,[market]);
 let lookup;
 if(batchedPair){
  const ALT=web3.AddressLookupTableProgram;
  const [create,tableKey]=ALT.createLookupTable({authority:payer.publicKey,payer:payer.publicKey,recentSlot:await rpc.getSlot("finalized")});
  const addresses=[mk,f.baseMint,f.quoteMint,baseVault,quoteVault,authority,T,payer.publicKey,SYS,...accounts.slice(0,8).map(a=>a.quote),...accounts.slice(0,8).map(a=>a.base)];
  const extend=ALT.extendLookupTable({lookupTable:tableKey,authority:payer.publicKey,payer:payer.publicKey,addresses});
  const setup={receipts:[]};
  await send(setup,"initialize",tableKey,ALT.programId,[create,extend],payer,[],false,{opcodes:[0,2]});
  lookup=(await rpc.getAddressLookupTable(tableKey,{commitment:"finalized"})).value;
  fail(lookup&&lookup.state.authority?.equals(payer.publicKey)&&lookup.state.addresses.length===addresses.length&&addresses.every((a,i)=>a.equals(lookup.state.addresses[i])),"Finalized lookup readback mismatch");
  const tableAccount=await rpc.getAccountInfo(tableKey,"finalized");
  fail(tableAccount?.owner.equals(ALT.programId),"Missing ALT account");
  result.lookupSetupReceipts=setup.receipts;
  result.lookupFootprint={address:pk(tableKey),bytes:tableAccount.data.length,lamports:tableAccount.lamports};
  for(let i=0;i<8;i+=4){
   const bundle=groupIndexedMakerSetups([i,i+1,i+2,i+3].map(index=>planIndexedMakerSetup(H,{...custody,maker:f.makers[index].publicKey,external:accounts[index].base},{index,generation:1n,growthCap:cap,asset:0,amount:ORDER,side:"ask",baseQty:ORDER,priceX64:price*Q,sqrtPriceX64:canonicalSqrtPriceX64(price*Q)})));
   await send(result,"maker-setup",mk,H,bundle.instructions,payer,f.makers.slice(i,i+4),false,{tables:[lookup],opcodes:[12,13,6,12,13,6,12,13,6,12,13,6]});
  }
 }else for(const [index,maker] of f.makers.entries()){
  const a={...custody,maker:maker.publicKey},seat={index,generation:1n,growthCap:cap};
  await send(result,"initialize",mk,H,[indexedRegisterSeat(H,a,seat)],maker,[payer]);
  await send(result,"deposit",mk,H,[indexedTransferCollateral(H,{...a,external:accounts[index].base},
   {...seat,direction:"deposit",asset:0,amount:ORDER})],maker);
  await send(result,"place",mk,H,[indexedPlaceOrder(H,a,{...seat,side:"ask",baseQty:ORDER,
   priceX64:(f.partial?BigInt(index+(f.stress?2:1)):price)*Q,
   sqrtPriceX64:canonicalSqrtPriceX64((f.partial?BigInt(index+(f.stress?2:1)):price)*Q)})],maker,[payer]);
 }
 const read=async()=>{
  const info=await rpc.getAccountInfo(mk,"finalized");
  fail(info?.owner.equals(H),"Indexed market owner mismatch");
  return decodeIndexedLiabilities(info.data,bytes(mk));
 };
 const vaults=async()=>({base:await amount(baseVault,f.baseMint,authority),
  quote:await amount(quoteVault,f.quoteMint,authority)});
 if(f.partial){
  // Manifest credits the seat eagerly. Indexed claims are epoch liabilities,
  // not withdrawable free balance. Project the comparable economic credit
  // for the existing pair validator and retain both raw components.
  const states=async()=>{
   const state=await read(),v=await vaults();
   const credits=Array(f.makers.length).fill(0n);
   for(const epoch of state.epochs){
    fail(epoch.side===0,"Unexpected indexed bid epoch");
    for(const member of epoch.members)if(!member.paid)credits[member.index]+=member.payout;
   }
   let totalBase=0n,totalQuote=0n;
   const makers=f.makers.map((maker,index)=>{
    const seat=state.row(0,index);
    fail(seat&&seat.subarray(0,32).equals(bytes(maker.publicKey))&&seat.readBigUInt64LE(32)===1n,
     "Indexed partial seat identity");
    const freeBase=seat.readBigUInt64LE(40),lockedBase=seat.readBigUInt64LE(48),
     freeQuote=seat.readBigUInt64LE(56),lockedQuote=seat.readBigUInt64LE(64);
    const orders=[state.row(1,index*2),state.row(1,index*2+1)].filter(Boolean).map(row=>{
     const priceX64=row.readBigUInt64LE(0)+(row.readBigUInt64LE(8)<<64n);
     fail(priceX64%Q===0n,"Nonintegral indexed partial price");
     return {sequence:String(row.readBigUInt64LE(40)),base:String(row.readBigUInt64LE(32)),price:String(priceX64/Q)};
    });
    fail(orders.length<=1&&orders.reduce((n,o)=>n+BigInt(o.base),0n)===lockedBase&&lockedQuote===0n,
     "Indexed partial order lock mismatch");
    totalBase+=freeBase+lockedBase;totalQuote+=freeQuote+lockedQuote+credits[index];
    return {owner:pk(maker.publicKey),freeBase:String(freeBase),lockedBase:String(lockedBase),
     freeQuote:String(freeQuote+credits[index]),lockedQuote:String(lockedQuote),orders,
     indexedWithdrawableQuote:String(freeQuote),indexedPendingQuote:String(credits[index])};
   });
   fail(state.masks[1]>>> (state.capacity*2)===0&&state.masks[8]===0&&v.base===totalBase&&v.quote===totalQuote,
    "Indexed partial custody mismatch");
   return {makers,vaultBase:String(v.base),vaultQuote:String(v.quote),
    wallets:await walletState(accounts,f),footprint:await footprint([mk,baseVault,quoteVault])};
  };
  const maker=f.makers[0],a={...custody,maker:maker.publicKey},seat={index:0,generation:1n,growthCap:cap},
   taker=accounts.at(-1);
  const operations={
   trade:()=>send(result,"execute",mk,H,[indexedExecuteActive(H,{...custody,taker:f.taker.publicKey,
    takerBase:taker.base,takerQuote:taker.quote},{side:"buy",baseQty:50n,quoteLimit:50n,growthCap:cap})],f.taker,[payer]),
   cancel:sequence=>send(result,"cancel",mk,H,[indexedCancelOrder(H,a,{...seat,side:"ask",sequence:BigInt(sequence)})],maker,[payer]),
   replace:()=>send(result,"replace",mk,H,[indexedPlaceOrder(H,a,{...seat,side:"ask",
    baseQty:f.stress?100n:50n,priceX64:(f.stress?1n:3n)*Q,
    sqrtPriceX64:canonicalSqrtPriceX64((f.stress?1n:3n)*Q)})],maker,[payer],!f.stress),
   rejectWithdrawal:()=>rejectLockedWithdrawal(result,mk,H,indexedTransferCollateral(H,
    {...a,external:accounts[0].base},{...seat,direction:"withdraw",asset:0,amount:1n}),maker),
   payout:async()=>{
    const state=await read(),epochs=state.epochs.filter(e=>e.members.some(m=>m.index===0&&!m.paid));
    fail(epochs.length===1&&epochs[0].members.find(m=>m.index===0).payout===50n,"Indexed partial claim mismatch");
    const prepared=await prepareIndexedClaims(rpc,{adapter,programId:H,market:mk,
     expectedGenesisHash:pk(genesis),mode:"serial",minContextSlot:result.receipts.at(-1).slot,
     claims:[{index:0,generation:1n,epoch:epochs[0].id,owner:maker.publicKey,
      baseDestination:accounts[0].base,quoteDestination:accounts[0].quote}]});
    return send(result,"payout",mk,H,[prepared.instruction],maker);
   }
  };
  return f.stress?{states,operations}:runPartial(f,result,states,operations);
 }
 async function checkOpen(){
  const state=await read(),v=await vaults();
  fail(state.layout===8&&state.epochs.length===0&&
   state.pending.every(p=>p.every(n=>n===0n))&&v.base===fill&&v.quote===0n,
   "Indexed pre-trade custody mismatch");
  const orders=[];
  for(let i=0;i<state.capacity*4;i++){const row=state.row(1,i);if(row)orders.push(row);}
  fail(orders.length===f.makers.length,"Indexed resting order count mismatch");
  for(let i=0;i<f.makers.length;i++){
   const seat=state.row(0,i);
   fail(seat&&seat.subarray(0,32).equals(bytes(f.makers[i].publicKey))&&seat.readBigUInt64LE(32)===1n,
    "Indexed seat identity mismatch");
  }
  result.preTradeFootprint=await footprint([mk,baseVault,quoteVault]);
  return {market:pk(mk),priceAtoms:String(price),lockedBaseAtoms:String(fill),
   vaultBaseAtoms:String(v.base),slot:result.preTradeFootprint.slot};
 }
 async function finish(){
  await checkOpen();
  const start=await walletState(accounts,f),taker=accounts.at(-1);
  await send(result,"execute",mk,H,[indexedExecuteActive(H,{...custody,taker:f.taker.publicKey,
   takerBase:taker.base,takerQuote:taker.quote},{side:"buy",baseQty:fill,quoteLimit:gross+fee,growthCap:cap})],f.taker,[payer]);
  const pending=await read();
  fail(pending.epochs.length===1&&pending.epochs[0].members.length===f.makers.length&&
   pending.epochs[0].members.every(m=>!m.paid&&m.spent===ORDER&&m.payout===ORDER*price),
   "Indexed execution roster mismatch");
  const epoch=pending.epochs[0].id;
  if(batchedPair){
   for(const indices of [[0,1,2,3,4,5],[6,7]]){
    const prepared=await prepareIndexedClaims(rpc,{adapter,programId:H,market:mk,expectedGenesisHash:pk(genesis),mode:"batch",minContextSlot:result.receipts.at(-1).slot,claims:indices.map(index=>({index,generation:1n,epoch,owner:f.makers[index].publicKey,destination:accounts[index].quote}))});
    const owners=indices.map(i=>f.makers[i]);
    await send(result,"payout",mk,H,[prepared.instruction],owners[0],owners.slice(1),false,{tables:[lookup],opcodes:[59]});
   }
  }else for(const [index,maker] of f.makers.entries()){
   const prepared=await prepareIndexedClaims(rpc,{adapter,programId:H,market:mk,
    expectedGenesisHash:pk(genesis),mode:"serial",minContextSlot:result.receipts.at(-1).slot,
    claims:[{index,generation:1n,epoch,owner:maker.publicKey,
     baseDestination:accounts[index].base,quoteDestination:accounts[index].quote}]});
   await send(result,"payout",mk,H,[prepared.instruction],maker);
  }
  const paid=await read();
  fail(paid.credits.every(n=>n===0n)&&paid.debits.every(n=>n===0n)&&
   paid.pending.every(p=>p.every(n=>n===0n))&&paid.epochs.every(e=>e.members.every(m=>m.paid)),
   "Indexed residual liability");
  result.footprint=await footprint([mk,baseVault,quoteVault]);
  await verifyPayout(result,f,accounts,await vaults(),fee,start);
  return result;
 }
 if(f.deferSettlement)return {checkOpen,finish};
 return finish();
}
async function hybrid(f,accounts,result){
 if(indexedPair)return indexedFullFill(f,accounts,result);
 Object.assign(result,{programId:pk(H),receipts:[],verified:false,initialization:"seeded empty market/book/custody; signed balance/reserve initialization"});
 const market=key();
 const derive=(name,...rest)=>PublicKey.findProgramAddressSync([Buffer.from(name),bytes(market.publicKey),...rest],H);
 // Keep the legacy deterministic key consumption exactly unchanged.
 const askOwner=f.signedSetup?derive("ask-owner-page",u32(0))[0]:key().publicKey;
 const bidOwner=f.signedSetup?derive("bid-owner-page",u32(0))[0]:key().publicKey;
 const [custody,bump]=derive("custody"),[reserve]=derive("lazy-reserve"),[authority]=derive("vault-authority");
 const [askPage]=derive("ask-page",u32(0)),[bidPage]=derive("bid-page",u32(0));
 const baseVaultSigner=key(),quoteVaultSigner=key();
 const baseVault=baseVaultSigner.publicKey,quoteVault=quoteVaultSigner.publicKey;
 const mk=market.publicKey,payer=f.payer,price=f.price??1n,priceX64=price*Q;
 result.market=pk(mk);result.priceAtoms=String(price);
 if(f.signedSetup){
  fail(!f.partial&&!f.stress&&!f.eagerDiagnostic&&[1,8].includes(f.makers.length),"Signed full-fill diagnostic only");
  result.initialization="signed market, vaults, custody, canonical heads and reserve";
  result.signedSetup={};
  await runFundedSignedSetup(rpc,{payer,market,baseVault:baseVaultSigner,quoteVault:quoteVaultSigner,
   baseMint:f.baseMint,quoteMint:f.quoteMint},result.signedSetup,checkpoint);
  fail(result.signedSetup.verified===true&&result.signedSetup.accounts.market===pk(mk),"Signed market mismatch");
  // All four signed transactions are lifecycle receipts, not settlement.
  // Do not submit opcode 39 a second time or add its costs twice.
  result.receipts.push(...result.signedSetup.receipts.map(proof=>({...proof,stage:"initialize"})));
  await checkpoint();
 }else{
  const header=marketBytes(askOwner,bidOwner);header.writeUInt16LE(1,10);
  await seed(mk,H,header);
  for(const [address,sidecar] of [[askPage,false],[bidPage,false],[askOwner,true],[bidOwner,true]])
   await seed(address,H,detachedBookPage(0,sidecar));
  const c=Buffer.alloc(192);c.write("HYBCUST1");c[8]=1;c[9]=bump;c[10]=6;c[11]=6;
  [mk,f.baseMint,f.quoteMint,baseVault,quoteVault].forEach((k,i)=>bytes(k).copy(c,16+i*32));
  await seed(custody,H,c);
  await seed(baseVault,T,classicTokenBytes(f.baseMint,authority));
  await seed(quoteVault,T,classicTokenBytes(f.quoteMint,authority));
  await send(result,"initialize",mk,H,[ix(H,[meta(mk,false,true),meta(custody),meta(reserve,true),meta(payer.publicKey,true,true),meta(SYS)],
   Buffer.concat([Buffer.from([39]),bytes(genesis)]))],payer,[market]);
 }
 const balances=[];
 for(const [i,maker] of f.makers.entries()){
  const [makerBalance]=derive("maker-balance",bytes(maker.publicKey));balances.push(makerBalance);
  await send(result,"initialize",mk,H,[initMakerBalance(H,{market:mk,custody,makerBalance,maker:maker.publicKey,
   payer:maker.publicKey,systemProgram:SYS})],maker);
  await send(result,"deposit",mk,H,[transferMakerCollateral(H,{market:mk,custody,makerBalance,maker:maker.publicKey,
   source:accounts[i].base,vault:baseVault,mint:f.baseMint,tokenProgram:T},{direction:"deposit",asset:"base",amount:ORDER})],maker);
  await send(result,"place",mk,H,[placeOrder(H,{market:mk,page:askPage,ownerPage:askOwner,makerBalance,maker:maker.publicKey},
   {side:"ask",baseQty:ORDER,priceX64:f.partial?BigInt(i+(f.stress?2:1))*Q:priceX64,
    sqrtPriceX64:canonicalSqrtPriceX64(f.partial?BigInt(i+(f.stress?2:1))*Q:priceX64)})],maker);
 }
 const taker=accounts.at(-1);
 const snap=()=>authenticateSettlementCollateral(rpc,{adapter,programId:H,market:mk,side:"ask",
  headOwnerPage:askOwner,genesisHex:hex(genesis),taker:f.taker.publicKey,takerBase:taker.base,takerQuote:taker.quote});
 // Preserve the SDK's slot policy. Capture actual RPC slot pairs on failure,
 // without replacing or inventing a commitment slot.
 async function makerSnapshot(maker,commitment,minContextSlot){
  const diagnostics={commitment,minContextSlot,batches:[]};
  const traced={
   getGenesisHash:()=>rpc.getGenesisHash(),
   async getMultipleAccountsInfoAndContext(keys,opts){
    const response=await rpc.getMultipleAccountsInfoAndContext(keys,opts);
    diagnostics.batches.push({requestedMinSlot:opts.minContextSlot,slot:response.context.slot,accounts:keys.length});
    return response;
   },
   async getSlot(level){const slot=await rpc.getSlot(level);diagnostics.observedSlot=slot;return slot;}
  };
  try{
   return await loadLiveMakerSnapshot(traced,{adapter,programId:H,market:mk,maker:maker.publicKey,
    askHeadOwner:askOwner,bidHeadOwner:bidOwner,expectedGenesisHash:pk(genesis),commitment,minContextSlot,maxLagSlots:32});
  }catch(error){
   result.snapshotDiagnostics=diagnostics;
   throw Error("Hybrid "+commitment+" maker snapshot: "+error.message);
  }
 }
 if(f.partial){
  const keys=[mk,askPage,askOwner,bidPage,bidOwner,custody,reserve,baseVault,quoteVault,...balances];
  const states=async()=>{
   const snapshots=await Promise.all(f.makers.map(maker=>makerSnapshot(maker,"finalized",result.receipts.at(-1).slot)));
   const out=snapshots.map((v,i)=>{
    const {freeBase,lockedBase,freeQuote,lockedQuote}=v.inventory;
    fail(v.ownedOrders.length<=1&&v.ownedOrders.every(o=>o.side==="ask"&&o.priceX64%Q===0n)&&!v.pendingLazySettlement,"Unsupported Hybrid partial book");
    return {owner:pk(f.makers[i].publicKey),freeBase:String(freeBase),lockedBase:String(lockedBase),
     freeQuote:String(freeQuote),lockedQuote:String(lockedQuote),
     orders:v.ownedOrders.map(o=>({sequence:String(o.sequence),base:String(o.baseQty),price:String(o.priceX64/Q)}))};
   });
   const v=snapshots[0];
   const vaultBase=await amount(baseVault,f.baseMint,authority),vaultQuote=await amount(quoteVault,f.quoteMint,authority);
   fail(v.custodyState.totalBase===vaultBase&&v.custodyState.totalQuote===vaultQuote&&
    v.reserveState.baseFees===0n&&v.reserveState.quoteFees===0n,"Hybrid active custody or fee mismatch");
   return {makers:out,vaultBase:String(vaultBase),vaultQuote:String(vaultQuote),
    wallets:await walletState(accounts,f),footprint:await footprint(keys)};
  };
  const roles={market:mk,page:askPage,ownerPage:askOwner,makerBalance:balances[0],maker:f.makers[0].publicKey};
  const operations={
   trade:()=>send(result,"execute",mk,H,[swap(H,{market:mk,custody,page:askPage,ownerPage:askOwner,
    taker:f.taker.publicKey,takerQuote:taker.quote,takerBase:taker.base,quoteVault,baseVault,
    vaultAuthority:authority,tokenProgram:T,makerBalances:[balances[0]]},{side:"buy",mode:"exact-out",amount:50n,limit:50n})],f.taker),
   cancel:sequence=>send(result,"cancel",mk,H,[cancelOrder(H,roles,{side:"ask",sequence:BigInt(sequence)})],f.makers[0]),
   replace:()=>send(result,"replace",mk,H,[placeOrder(H,roles,{side:"ask",baseQty:f.stress?100n:50n,priceX64:(f.stress?1n:3n)*Q,
    sqrtPriceX64:canonicalSqrtPriceX64((f.stress?1n:3n)*Q)})],f.makers[0],[],!f.stress),
   rejectWithdrawal:()=>rejectLockedWithdrawal(result,mk,H,transferMakerCollateral(H,{market:mk,custody,makerBalance:balances[0],
    maker:f.makers[0].publicKey,vault:baseVault,destination:accounts[0].base,mint:f.baseMint,
    vaultAuthority:authority,tokenProgram:T},{direction:"withdraw",asset:"base",amount:1n}),f.makers[0]),
   payout:()=>send(result,"payout",mk,H,[transferMakerCollateral(H,{market:mk,custody,makerBalance:balances[0],
    maker:f.makers[0].publicKey,vault:quoteVault,destination:accounts[0].quote,mint:f.quoteMint,
    vaultAuthority:authority,tokenProgram:T},{direction:"withdraw",asset:"quote",amount:50n})],f.makers[0])
  };
  return f.stress?{states,operations}:runPartial(f,result,states,operations);
 }
 const fill=ORDER*BigInt(f.makers.length),gross=fill*price,fee=gross/100n;
 async function checkOpen(){
  const before=await snap();
  fail(before.orders.length===f.makers.length&&before.orders.every((o,i)=>o.baseQty===ORDER&&o.priceX64===priceX64&&
   Buffer.from(o.owner).equals(bytes(f.makers[i].publicKey)))&&before.custodyState.totalBase===fill&&
   before.custodyState.totalQuote===0n&&before.vaultAmounts.base===fill&&before.vaultAmounts.quote===0n,"Hybrid pre-trade depth/custody mismatch");
  for(const maker of f.makers){
   const state=await makerSnapshot(maker,"confirmed",result.receipts.at(-1).slot);
   fail(state.inventory.lockedBase===ORDER&&state.inventory.freeBase===0n&&state.ownedOrders.length===1,
    "Hybrid maker inventory mismatch");
  }
  result.preTradeFootprint=await footprint([mk,askPage,askOwner,bidPage,bidOwner,custody,reserve,baseVault,quoteVault,...balances]);
  return {market:pk(mk),priceAtoms:String(price),lockedBaseAtoms:String(fill),vaultBaseAtoms:String(before.vaultAmounts.base),slot:before.slot};
 }
 async function finish(){
 await checkOpen();
 const start=await walletState(accounts,f);
 if(f.eagerDiagnostic||f.directDiagnostic){
  fail(price===1n&&!f.partial&&[1,8].includes(f.makers.length)&&!(f.eagerDiagnostic&&f.directDiagnostic),"Unsupported direct/eager diagnostic");
  const direct=!!f.directDiagnostic,chargedFee=direct?fee:0n;
  result.settlementMode=direct?"direct-pro-rata-full-fill":"eager-fifo-full-fill";
  const execution=direct?ix(H,[meta(mk,true),meta(custody,true),meta(reserve,true),meta(askPage,true),meta(askOwner,true),
   meta(f.taker.publicKey,false,true),meta(taker.quote,true),meta(taker.base,true),meta(quoteVault,true),meta(baseVault,true),
   meta(f.quoteMint),meta(f.baseMint),meta(authority),meta(T),...balances.map(b=>meta(b,true))],
   Buffer.concat([Buffer.from([48]),u64(fill),u64(gross+chargedFee)])):
   swap(H,{market:mk,custody,page:askPage,ownerPage:askOwner,
    taker:f.taker.publicKey,takerQuote:taker.quote,takerBase:taker.base,quoteVault,baseVault,
    vaultAuthority:authority,tokenProgram:T,makerBalances:balances},
    {side:"buy",mode:"exact-out",amount:fill,limit:gross});
  await send(result,"execute",mk,H,[execution],f.taker);
  // Before external payout, independently reconcile every eager credit.
  const credited=[];
  for(const maker of f.makers){
   const state=await makerSnapshot(maker,"finalized",result.receipts.at(-1).slot);
   fail(state.ownedOrders.length===0&&state.inventory.freeBase===0n&&state.inventory.lockedBase===0n&&
    state.inventory.lockedQuote===0n&&state.inventory.freeQuote===ORDER*price&&!state.pendingLazySettlement,
    "Eager maker credit mismatch");
   credited.push({owner:pk(maker.publicKey),freeBase:"0",lockedBase:"0",lockedQuote:"0",
    freeQuote:String(state.inventory.freeQuote),orderCount:0,slot:state.slot});
  }
  const cCredit=decodeSettlementCustody((await rpc.getAccountInfo(custody,"finalized")).data);
  fail(cCredit.totalBase===0n&&cCredit.totalQuote===gross&&
   await amount(baseVault,f.baseMint,authority)===0n&&await amount(quoteVault,f.quoteMint,authority)===gross+chargedFee,
   "Direct/eager credited custody mismatch");
  result.credited=credited;
  result.creditedVaults={base:"0",quote:String(gross+chargedFee)};
  await checkpoint();
  for(const [i,maker] of f.makers.entries()){
   await send(result,"payout",mk,H,[transferMakerCollateral(H,{market:mk,custody,makerBalance:balances[i],
    maker:maker.publicKey,vault:quoteVault,destination:accounts[i].quote,mint:f.quoteMint,
    vaultAuthority:authority,tokenProgram:T},{direction:"withdraw",asset:"quote",amount:ORDER*price})],maker);
  }
  const cFinal=decodeSettlementCustody((await rpc.getAccountInfo(custody,"finalized")).data);
  fail(cFinal.totalBase===0n&&cFinal.totalQuote===0n,"Eager final custody mismatch");
  const finalMakers=[];
  for(const maker of f.makers){
   const state=await makerSnapshot(maker,"finalized",result.receipts.at(-1).slot);
   fail(state.ownedOrders.length===0&&["freeBase","lockedBase","freeQuote","lockedQuote"].every(k=>state.inventory[k]===0n)&&
    !state.pendingLazySettlement&&state.reserveState.baseFees===0n&&state.reserveState.quoteFees===chargedFee&&
    state.reserveState.nextEpochId===0n,
    "Direct/eager final maker or reserve mismatch");
   finalMakers.push({owner:pk(maker.publicKey),freeBase:"0",lockedBase:"0",freeQuote:"0",lockedQuote:"0",
    orderCount:0,slot:state.slot});
  }
  const [epochZero]=derive("frozen-epoch",u64(0n));
  fail(!(await rpc.getAccountInfo(epochZero,"finalized")),"Eager diagnostic unexpectedly sealed epoch");
  result.noEpoch=true;result.finalMakers=finalMakers;
  result.footprint=await footprint([mk,askPage,askOwner,bidPage,bidOwner,custody,reserve,baseVault,quoteVault,...balances]);
  await verifyPayout(result,f,accounts,{base:await amount(baseVault,f.baseMint,authority),quote:await amount(quoteVault,f.quoteMint,authority)},chargedFee,start);
  return result;
 }
 const fresh=await snap(),prepared=prepareSettlement(H,fresh,{payer:f.taker.publicKey,systemProgram:SYS},
  {baseFill:fill,quoteLimit:gross+fee});
 await send(result,"execute",mk,H,[prepared.instruction],f.taker);
 const load=()=>loadSettlementEpochs(rpc,{adapter,programId:H,market:mk,genesisHex:hex(genesis),epochIds:[0n],commitment:"finalized"});
 const sealed=await load(),epoch=sealed.epochs[0];
 fail(epoch.totals.every((v,i)=>v===prepared.plan.ticks[0].totals[i]),"Hybrid sealed totals mismatch");
 result.sealedEpoch={root:epoch.claimRoot,totals:epoch.totals,claimedCount:epoch.claimedCount};
 for(const proof of recoverEpochProofs(epoch,prepared.plan.ticks[0].makers)){
  const i=f.makers.findIndex(m=>hex(m.publicKey)===proof.makerHex);fail(i>=0,"Unknown maker");
  const claim=buildSettlementClaim(H,{market:mk,epoch:epoch.address,makerBalance:balances[i],maker:f.makers[i].publicKey,
   custody,reserve,vault:quoteVault,destination:accounts[i].quote,mint:f.quoteMint,vaultAuthority:authority,tokenProgram:T},epoch,proof);
  await send(result,"payout",mk,H,[claim],f.makers[i]);
 }
 const final=await load(),r=final.reserve;
 fail(final.epochs[0].claimedCount===f.makers.length&&final.epochs[0].remaining.every(v=>v===0n)&&
  [r.makerBaseDebit,r.makerQuoteDebit,r.makerBaseCredit,r.makerQuoteCredit,r.baseFees].every(v=>v===0n)&&r.quoteFees===fee,
  "Hybrid unclaimed liabilities");
 const cFinal=decodeSettlementCustody((await rpc.getAccountInfo(custody,"finalized")).data);
 const floor=reserveVaultFloor(r,cFinal.totalBase,cFinal.totalQuote);
 fail(cFinal.totalBase===0n&&cFinal.totalQuote===0n&&floor.base===0n&&floor.quote===fee,"Hybrid final custody mismatch");
 for(const maker of f.makers){
  const state=await makerSnapshot(maker,"finalized",result.receipts.at(-1).slot);
  fail(state.ownedOrders.length===0&&["freeBase","lockedBase","freeQuote","lockedQuote"].every(k=>state.inventory[k]===0n),
   "Hybrid residual orders or collateral");
 }
 result.footprint=await footprint([mk,askPage,askOwner,bidPage,bidOwner,custody,reserve,epoch.address,baseVault,quoteVault,...balances]);
 await verifyPayout(result,f,accounts,{base:await amount(baseVault,f.baseMint,authority),quote:await amount(quoteVault,f.quoteMint,authority)},fee,start);
 return result;
 }
 if(f.deferSettlement)return {checkOpen,finish};
 return finish();
}
// Narrow exact decoder for the pinned Manifest v3.1.0 market, classic SPL
// local Limit orders only. Every reachable node validated for bounds/parent/alias.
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
  const place=ix(M,prefix,data);
  if(batchedPair)await send(result,"maker-setup",mk,M,[register,deposit,place],maker,[],false,{opcodes:[1,2,6]});
  else{
   await send(result,"initialize",mk,M,[register],maker);
   await send(result,"deposit",mk,M,[deposit],maker);
   await send(result,"place",mk,M,[place],maker);
  }
 }
 const readBook=async()=>{const a=await rpc.getAccountInfo(mk,"finalized");fail(a?.owner.equals(M),"Manifest market owner mismatch");
  return manifestBook(a.data,f,baseVault,quoteVault);};
 if(f.partial){
  const states=async()=>{
   const book=await readBook();
   const makers=f.makers.map(maker=>{
    const seat=book.seats.find(s=>s.owner.equals(maker.publicKey));
    fail(seat,"Missing Manifest maker seat");
    const orders=book.asks.filter(o=>o.owner.equals(maker.publicKey));
    fail(orders.length<=1&&orders.every(o=>o.price%(10n**18n)===0n),"Unsupported Manifest partial book");
    return {owner:pk(maker.publicKey),freeBase:String(seat.base),lockedBase:String(orders.reduce((n,o)=>n+o.base,0n)),
     freeQuote:String(seat.quote),lockedQuote:"0",orders:orders.map(o=>({sequence:String(o.sequence),base:String(o.base),price:String(o.price/(10n**18n))}))};
   });
   fail(book.asks.length===makers.reduce((n,m)=>n+m.orders.length,0)&&book.seats.every(s=>
    f.makers.some(m=>m.publicKey.equals(s.owner))||(s.base===0n&&s.quote===0n)),"Unexpected Manifest liabilities");
   return {makers,vaultBase:String(await amount(baseVault,f.baseMint,baseVault)),
    vaultQuote:String(await amount(quoteVault,f.quoteMint,quoteVault)),
    wallets:await walletState(accounts,f),footprint:await footprint([mk,baseVault,quoteVault])};
  };
  const taker=accounts.at(-1),prefix=[meta(f.makers[0].publicKey,true,true),meta(mk,true),meta(SYS)];
  const operations={
   trade:()=>send(result,"execute",mk,M,[ix(M,[meta(f.taker.publicKey,true,true),meta(mk,true),meta(SYS),
    meta(taker.base,true),meta(taker.quote,true),meta(baseVault,true),meta(quoteVault,true),meta(T)],
    Buffer.concat([Buffer.from([4]),u64(50n),u64(50n),Buffer.from([0,0])]))],f.taker),
   cancel:sequence=>send(result,"cancel",mk,M,[ix(M,prefix,Buffer.concat([Buffer.from([6,0]),u32(1),u64(BigInt(sequence)),Buffer.from([0]),u32(0)]))],f.makers[0]),
   replace:()=>send(result,"replace",mk,M,[ix(M,prefix,Buffer.concat([Buffer.from([6,0]),u32(0),u32(1),u64(f.stress?100n:50n),u32(f.stress?1:3),Buffer.from([0,0]),u32(0),Buffer.from([0])]))],f.makers[0],[],!f.stress),
   rejectWithdrawal:()=>rejectLockedWithdrawal(result,mk,M,balances(3,f.makers[0],accounts[0].base,baseVault,f.baseMint,1n),f.makers[0]),
   payout:()=>send(result,"payout",mk,M,[balances(3,f.makers[0],accounts[0].quote,quoteVault,f.quoteMint,50n)],f.makers[0])
  };
  return f.stress?{states,operations}:runPartial(f,result,states,operations);
 }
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
async function runPartial(f,result,states,operations){
 result.states={};
 const take=async name=>{const state=await states();result.states[name]=state;await checkpoint();return state;};
 const before=await take("before");
 await operations.trade();await take("partial");
 await operations.cancel(before.makers[0].orders[0].sequence);
 await take("cancelled"); // finalized cancellation followed by a fresh read
 await operations.replace();await take("replaced");
 await operations.payout();
 const final=await take("final");
 Object.assign(result,{verified:true,grossBaseAtoms:"50",grossQuoteAtoms:"50",protocolFeeQuoteAtoms:"0",
  payouts:["50","0"],inventoryUtilization:{numerator:"200",denominator:String(2n*FUND)},
  footprint:final.footprint,metrics:summarizeReceipts(result.receipts)});
 return result;
}
async function twoMarket(f,accounts,run,result,fee){
 const walletKeys=accounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}));
 Object.assign(result,{programId:pk(run===hybrid?H:M),walletKeys,initialWallets:await walletState(accounts,f),markets:[{},{}]});
 fail(result.initialWallets.every(a=>a.base===FUND&&a.quote===FUND),"Shared wallet initial funding mismatch");
 const handles=[];
 for(const [i,price] of [1n,2n].entries())
  handles.push(await run({...f,price,deferSettlement:true},accounts,result.markets[i]));
 // Both books have open collateral simultaneously, before any trade.
 result.concurrentOpen=await Promise.all(handles.map(h=>h.checkOpen()));
 result.concurrentWallets=await walletState(accounts,f);
 fail(result.concurrentWallets[0].base===FUND-2n*ORDER&&result.concurrentWallets[0].quote===FUND&&
  result.concurrentWallets[1].base===FUND&&result.concurrentWallets[1].quote===FUND,"Shared wallet collateral not simultaneously funded");
 await checkpoint();
 for(const h of handles)await h.finish();
 result.finalWallets=await walletState(accounts,f);
 const [maker,taker]=result.finalWallets;
 fail(maker.base===FUND-200n&&maker.quote===FUND+300n&&taker.base===FUND+200n&&
  taker.quote===FUND-300n-fee,"Two-market shared wallet conservation mismatch");
 result.inventoryUtilization={numerator:"200",denominator:String(FUND)};
 result.protocolFeeQuoteAtoms=String(fee);
 result.verified=true;
 await checkpoint();
}
async function stressPair(f,accounts,run,result){
 Object.assign(result,{programId:pk(run===hybrid?H:M),markets:[{},{}],
  walletKeys:accounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)})),
  initialWallets:await walletState(accounts,f)});
 fail(result.initialWallets.every(a=>a.base===FUND&&a.quote===FUND),"Stress initial funding mismatch");
 const handles=[];
 for(const market of result.markets){
  market.states={};
  handles.push(await run({...f,partial:true,stress:true},accounts,market));
  market.states={};
 }
 const take=async(i,name)=>{
  const state=await handles[i].states();
  result.markets[i].states[name]=state;await checkpoint();return state;
 };
 const initial=[];
 for(let i=0;i<2;i++)initial.push(await take(i,"before"));
 // Both markets are funded and resting before any adverse update.
 result.concurrentWallets=await walletState(accounts,f);
 for(let i=0;i<2;i++){
  const {operations}=handles[i],market=result.markets[i],other=1-i;
  // Capture the other market's complete protocol state without wallet values
  // (the wallet is deliberately shared and changes on a legitimate trade).
  market.otherBefore=await handles[other].states();
  await operations.cancel(initial[i].makers[0].orders[0].sequence);
  await take(i,"cancelled");
  await operations.replace();await take(i,"repriced");
  await operations.trade();await take(i,"partial");
  await operations.rejectWithdrawal();await take(i,"rejected");
  await operations.payout();const final=await take(i,"final");
  market.otherAfter=await handles[other].states();
  Object.assign(market,{verified:true,grossBaseAtoms:"50",grossQuoteAtoms:"50",protocolFeeQuoteAtoms:"0",
   payouts:["50","0"],footprint:final.footprint,metrics:summarizeReceipts(market.receipts)});
  await checkpoint();
 }
 Object.assign(result,{verified:true,finalWallets:await walletState(accounts,f),
  inventoryUtilization:{numerator:"400",denominator:String(2n*FUND)},protocolFeeQuoteAtoms:"0"});
 await checkpoint();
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
 const selected=process.env.M84_CASE_MAKERS===undefined?[1,8,2,4,5]:[Number(process.env.M84_CASE_MAKERS)];
 fail(selected.every(m=>[1,8,2,4,5].includes(m)),"Unknown benchmark case selection");
 if(batchedPair)fail(selected.length===1&&selected[0]===8,"Batch diagnostic requires eight-maker full fill");
 if(indexedPair)fail(selected.every(m=>[1,8,2,4,5].includes(m))&&process.env.M87_INDEXED_SBF_PATH,"Explicit indexed ELF and supported full-fill selection required");
 const trial=Number(process.env.M86_FIXTURE_TRIAL??"0");
 fail(Number.isSafeInteger(trial)&&trial>=0&&trial<20,"Invalid fixture trial");
 const report={schemaVersion:1,kind:batchedPair?"indexed-batched-resource-diagnostic":indexedPair?"indexed-full-fill-paired-diagnostic":"preliminary-paired-full-fill",network:"offline-surfpool",selectedMakers:selected,
  fixtureScheme:FIXTURE_SCHEME,fixtureTrial:trial,
  hybridCommit,manifestCommit,genesis:pk(genesis),...(process.env.M86_PROFILE_ONLY==="1"?{instrumented:true}:{}),toolchain:{node:process.version,
   solana:execFileSync("solana",["--version"],{encoding:"utf8"}).trim(),
   rust:execFileSync("rustc",["--version"],{encoding:"utf8"}).trim(),
   surfpool:execFileSync("surfpool",["--version"],{encoding:"utf8"}).trim(),
   surfpoolBinarySha256:process.env.M84_SURFPOOL_SHA256||null,
   runner:process.env.GITHUB_RUN_ID||"local",job:process.env.GITHUB_JOB||"local",
   caseMakers:selected.join(","),arch:process.arch},cases:[],complete:false,
  unmeasured:[]};
 const evidencePath=join(dir,indexedPair?"m87-indexed-paired-diagnostic.json":"m84-empirical.json");
 checkpoint=async()=>{
  const next=evidencePath+".next";
  await writeFile(next,json(report),{mode:0o600});
  await rename(next,evidencePath);
 };
 await checkpoint();
 try{
  report.hybridBuild=await deploy(H,indexedPair?process.env.M87_INDEXED_SBF_PATH:process.env.HYBRID_SBF_PATH);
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
   if(selection===2){
    await twoMarket(f,h,hybrid,row.hybrid,3n);
    await twoMarket(f,m,manifest,row.manifest,0n);
    validateTwoMarketPair(row);
   }else if(selection===4){
    await hybrid({...f,partial:true},h,row.hybrid);
    await manifest({...f,partial:true},m,row.manifest);
    validatePartialPair(row);
   }else if(selection===5){
    await stressPair(f,h,hybrid,row.hybrid);
    await stressPair(f,m,manifest,row.manifest);
    validateStressPair(row);
   }else{
    await hybrid(f,h,row.hybrid);await manifest(f,m,row.manifest);
    validateFullFillPair(row,{indexedBatch:batchedPair});
    if(indexedPair){await checkpoint();continue;}
    // Diagnostic only: keep the primary lazy/Manifest pair intact. New
    // mints and token accounts isolate funding; same actor identities and
    // order economics, but eager charges no protocol fee.
    const eager={...f,eagerDiagnostic:true,baseMint:key().publicKey,quoteMint:key().publicKey};
    for(const mint of [eager.baseMint,eager.quoteMint]){
     const data=classicMintBytes(f.payer.publicKey);data.writeBigUInt64LE(BigInt(makers+1)*FUND,36);
     await seed(mint,T,data);
    }
    const eagerAccounts=await externalAccounts(eager);
    row.eagerDiagnostic={baseMint:pk(eager.baseMint),quoteMint:pk(eager.quoteMint),
     walletKeys:eagerAccounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}))};
    await checkpoint();
    await hybrid(eager,eagerAccounts,row.eagerDiagnostic);
    validateEagerDiagnostic(row);
    // Separate fee-equivalent direct settlement, never replaces lazy primary.
    if(process.env.M86_DIRECT_DIAGNOSTIC==="1"&&trial===0){
     const direct={...f,directDiagnostic:true,baseMint:key().publicKey,quoteMint:key().publicKey};
     for(const mint of [direct.baseMint,direct.quoteMint]){
      const data=classicMintBytes(f.payer.publicKey);data.writeBigUInt64LE(BigInt(makers+1)*FUND,36);
      await seed(mint,T,data);
     }
     const directAccounts=await externalAccounts(direct);
     row.directDiagnostic={baseMint:pk(direct.baseMint),quoteMint:pk(direct.quoteMint),
      walletKeys:directAccounts.map(a=>({owner:pk(a.owner.publicKey),base:pk(a.base),quote:pk(a.quote)}))};
     await checkpoint();
     await hybrid(direct,directAccounts,row.directDiagnostic);
     validateDirectDiagnostic(row);
    }
   }
   if(indexedPair){await checkpoint();continue;}
   // Opt-in only, after the original paired workload and eager diagnostic.
   // Extra fixture keys never replace any primary market or wallet account.
   if(process.env.M86_SIGNED_SETUP_DIAGNOSTIC==="1"){
    row.signedSetupDiagnostic={};
    await runFundedSignedSetup(rpc,{payer:f.payer,market:key(),baseVault:key(),quoteVault:key(),
     baseMint:f.baseMint,quoteMint:f.quoteMint},row.signedSetupDiagnostic,checkpoint);
   }
   // Independent opt-in paired signed-market lifecycle diagnostic. Never
   // substitute this pair for the historical primary observation.
   if(process.env.M86_SIGNED_LIFECYCLE_DIAGNOSTIC==="1"&&selection===1&&trial===0){
    const signed={...f,signedSetup:true,baseMint:key().publicKey,quoteMint:key().publicKey};
    for(const mint of [signed.baseMint,signed.quoteMint]){
     const data=classicMintBytes(signed.payer.publicKey);data.writeBigUInt64LE(supply,36);await seed(mint,T,data);
    }
    const sh=await externalAccounts(signed),sm=await externalAccounts(signed);
    const pair={name:"signed-one-maker-full-fill-diagnostic",makers:row.makers,
     baseMint:pk(signed.baseMint),quoteMint:pk(signed.quoteMint),makerOwners:row.makerOwners,
     taker:row.taker,orderBaseAtoms:row.orderBaseAtoms,initialMakerBaseAtoms:row.initialMakerBaseAtoms,
     hybrid:{},manifest:{}};
    row.signedLifecycleDiagnostic=pair;await checkpoint();
    await hybrid(signed,sh,pair.hybrid);await manifest(signed,sm,pair.manifest);
    pair.comparison=summarizeSignedFullFill(pair,row);await checkpoint();
   }
   await checkpoint();
  }
  report.complete=true;
 }catch(error){report.error=error.message;throw error;}
 finally{await checkpoint();}
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
