// Disposable, signed eight-maker indexed settlement diagnostic; never a public RPC.
import * as web3 from "@solana/web3.js";
import bs58 from "bs58";
import {indexedBatchClaim, indexedSerialClaim, indexedRegisterSeat, indexedPlaceOrder, indexedTransferCollateral, indexedInitializeMarket, indexedExecuteActive} from "../../sdk/src/indexed-instructions.mjs";
import {readFile,mkdir,writeFile} from "node:fs/promises";
import {createHash} from "node:crypto";
import {execFileSync} from "node:child_process";
import {classicMintBytes,classicTokenBytes,surfpoolAccountPayload} from "./provision-surfpool.js";
import {programChunks} from "./deploy-surfpool.js";
import {waitForFinalized} from "./m84-metrics.mjs";
import {TOKEN_PROGRAM_ID} from "./abi.js";
const {Connection,PublicKey,Keypair,SystemProgram,ComputeBudgetProgram,TransactionMessage,VersionedTransaction}=web3;
const fail=(condition,message)=>{if(!condition)throw Error(message);};
const endpoint=new URL(process.env.SOLANA_RPC_URL||"http://127.0.0.1:8899");
fail(endpoint.protocol==="http:"&&endpoint.hostname==="127.0.0.1"&&endpoint.port&&endpoint.pathname==="/"&&!endpoint.username&&!endpoint.password&&!endpoint.search&&!endpoint.hash&&process.env.M84_OFFLINE_FIXTURE==="1","Explicit offline fixture required");
const head=execFileSync("git",["rev-parse","HEAD"],{encoding:"utf8"}).trim();
fail(head===process.env.HYBRID_BENCHMARK_COMMIT,"Wrong checkout");
const rpc=new Connection(endpoint.href,{commitment:"confirmed",disableRetryOnRateLimit:true,fetch:(input,init)=>fetch(input,{...init,signal:AbortSignal.timeout(10000),redirect:"error"})});
const P=new PublicKey(Buffer.alloc(32,0x91)),T=new PublicKey(TOKEN_PROGRAM_ID),SYS=SystemProgram.programId;
const hash=b=>createHash("sha256").update(b).digest("hex");
const meta=(pubkey,isWritable=false,isSigner=false)=>({pubkey,isWritable,isSigner});
const ix=(keys,data,programId=P)=>({programId,keys,data});
const u64=n=>{const b=Buffer.alloc(8);b.writeBigUInt64LE(BigInt(n));return b;};
const u16=n=>{const b=Buffer.alloc(2);b.writeUInt16LE(n);return b;};
const q=Buffer.concat([u64(0),u64(1)]);
const actor=()=>Keypair.generate();
const feeOptimized=process.env.M87_INDEXED_FEE_OPTIMIZED==="1";
const derivedPending=process.env.M87_INDEXED_DERIVED_PENDING==="1";
const layout=derivedPending?8:7;
const claimantPays=derivedPending&&feeOptimized;
const serialClaims=process.env.M87_INDEXED_SERIAL_CLAIMS==="1";
fail(!serialClaims||claimantPays,"Serial diagnostic requires derived claimant-payer layout");
const [payer,independentSponsor,market,baseKeypair,quoteKeypair,taker]=Array.from({length:6},actor);
const sponsor=feeOptimized?payer:independentSponsor;
const seedDomain=hash(market.publicKey.toBuffer()).slice(0,20);
const baseSeed="m87-base-"+seedDomain,quoteSeed="m87-quote-"+seedDomain;
const base=feeOptimized?{publicKey:await PublicKey.createWithSeed(payer.publicKey,baseSeed,T)}:baseKeypair;
const quote=feeOptimized?{publicKey:await PublicKey.createWithSeed(payer.publicKey,quoteSeed,T)}:quoteKeypair;
const makers=Array.from({length:8},actor);
const bm=actor().publicKey,qm=actor().publicKey;
const actors=[...makers,taker].map(owner=>({owner,base:actor().publicKey,quote:actor().publicKey}));
const [authority,authorityBump]=PublicKey.findProgramAddressSync([Buffer.from("vault-authority"),market.publicKey.toBuffer()],P);
const elf=await readFile(process.env.M87_INDEXED_SBF_PATH);
const report={kind:"m87-indexed-eight",variant:serialClaims?"derived-serial":claimantPays?"derived-claimant-payer":feeOptimized?"sponsor-payer-seeded":"separate-sponsor",head,layout,authorityBump,program:P.toBase58(),elfSha256:hash(elf),elfBytes:elf.length,genesis:await rpc.getGenesisHash(),receipts:[],snapshots:[],complete:false};
await mkdir(".m87-indexed-evidence",{recursive:true});
const save=()=>writeFile(".m87-indexed-evidence/"+(serialClaims?"eight-serial":feeOptimized?"eight-fees":"eight")+".json",JSON.stringify(report,null,2)+"\n");
async function cheat(method,params){
 const r=await fetch(endpoint.href,{method:"POST",signal:AbortSignal.timeout(10000),redirect:"error",headers:{"content-type":"application/json"},body:JSON.stringify({jsonrpc:"2.0",id:1,method,params})});
 const v=await r.json();fail(r.ok&&!v.error,"Offline fixture RPC failed: "+method);return v.result;
}
async function seed(key,owner,data){
 fail(!(await rpc.getAccountInfo(key,"confirmed")),"Fixture address exists");
 const rent=await rpc.getMinimumBalanceForRentExemption(data.length);
 await cheat("surfnet_setAccount",[key.toBase58(),surfpoolAccountPayload({owner:owner.toBase58(),data},rent)]);
 const a=await rpc.getAccountInfo(key,"confirmed");fail(a?.owner.equals(owner)&&a.data.equals(data),"Fixture seed mismatch");
}
async function send(name,instructions,signers=[],expectedError=null,tables=[],feePayer=payer){
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const message=new TransactionMessage({payerKey:feePayer.publicKey,recentBlockhash:blockhash,instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000+report.receipts.length}),...instructions]}).compileToV0Message(tables);
 const unique=[...new Map([feePayer,...signers].map(a=>[a.publicKey.toBase58(),a])).values()];
 fail(message.header.numRequiredSignatures===unique.length,"Unexpected signer count");
 const tx=new VersionedTransaction(message);tx.sign(unique);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 fail(wire.length<=1232,name+" exceeds Solana packet bound: "+wire.length);
 const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
 fail(JSON.stringify(sim.value.err)===JSON.stringify(expectedError),name+" unexpected simulation: "+JSON.stringify(sim.value.err)+" "+JSON.stringify(sim.value.logs));
 fail(await rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:expectedError!==null})===signature,"Signature mismatch");
 const receipt=await waitForFinalized(rpc,signature,{expectedError});
 report.receipts.push({name,signature,slot:receipt.slot,wireSha256:hash(wire),wireBytes:wire.length,feePayer:feePayer.publicKey.toBase58(),signers:unique.length,computeUnits:receipt.meta.computeUnitsConsumed,fee:receipt.meta.fee,error:receipt.meta.err,logs:receipt.meta.logMessages});
 console.log(JSON.stringify(report.receipts.at(-1)));
 await save();
}

const cap=10000000;
const makerAccounts=maker=>({market:market.publicKey,maker:maker.publicKey,sponsor:sponsor.publicKey,systemProgram:SYS});
const custodyAccounts=()=>({market:market.publicKey,baseMint:bm,quoteMint:qm,baseVault:base.publicKey,quoteVault:quote.publicKey,vaultAuthority:authority,tokenProgram:T,sponsor:sponsor.publicKey,systemProgram:SYS});
const deposit=(a,i)=>indexedTransferCollateral(P,{...custodyAccounts(),maker:a.owner.publicKey,external:a.base},{direction:"deposit",asset:0,index:i,generation:1,amount:100});
const settlement=()=>indexedExecuteActive(P,{...custodyAccounts(),taker:taker.publicKey,takerBase:actors[8].base,takerQuote:actors[8].quote},{side:"buy",baseQty:800,quoteLimit:808,growthCap:cap});
const batch=(indices,wrong=false)=>indexedBatchClaim(P,{
 market:market.publicKey,baseMint:bm,quoteMint:qm,baseVault:base.publicKey,
 quoteVault:quote.publicKey,vaultAuthority:authority,tokenProgram:T,
 sponsor:sponsor.publicKey,systemProgram:SYS,
},indices.map((i,j)=>({owner:makers[i].publicKey,destination:actors[i].quote,
 asset:1,index:i,generation:1,epoch:wrong&&j===indices.length-1?999:1})));
// For the co-sponsor variant, distinguish the sponsor's market-rent
// movements from its separate transaction fees and lookup-table rent.
// Never substitute normalized balances for actual account observations.
const totalFees=()=>report.receipts.filter(r=>r.feePayer===sponsor.publicKey.toBase58()).reduce((sum,r)=>sum+r.fee,0);
const normalizedSponsor=lamports=>lamports+(feeOptimized?totalFees()+(report.lookupTable?.lamports||0):0);
async function snapshot(name,bytes,expectedBase,expectedQuote,paidCount){
 const keys=[market.publicKey,sponsor.publicKey,base.publicKey,quote.publicKey,...actors.flatMap(a=>[a.base,a.quote])];
 const {context,value:rows}=await rpc.getMultipleAccountsInfoAndContext(keys,{commitment:"finalized"});
 fail(rows.every(Boolean),"Missing finalized account");
 const [m,s,b,c,...external]=rows;
 fail(m.owner.equals(P)&&m.data.length===bytes&&m.data[296]===layout&&(!derivedPending||m.data.readUInt32LE(376)===0)&&m.data[9]===authorityBump&&m.data.subarray(224,256).equals(authority.toBuffer())&&m.data.subarray(320,352).equals(sponsor.publicKey.toBuffer()),name+" market mismatch");
 const rent=await rpc.getMinimumBalanceForRentExemption(bytes);
 fail(m.lamports===rent&&b.owner.equals(T)&&c.owner.equals(T)&&b.data.length===165&&c.data.length===165,name+" rent/vault mismatch");
 const amounts=[b,c,...external].map(a=>Number(a.data.readBigUInt64LE(64)));
 fail(amounts[0]===expectedBase&&amounts[1]===expectedQuote,name+" vault balance mismatch");
 for(let i=0;i<8;i++){
  fail(amounts[2+2*i]===900&&amounts[3+2*i]===(i<paidCount?1100:1000),name+" maker balance mismatch");
 }
 const traded=name!=="resting";
 fail(amounts[18]===(traded?1800:1000)&&amounts[19]===(traded?192:1000),name+" taker balance mismatch");
 fail(amounts.filter((_,i)=>i%2===0).reduce((a,b)=>a+b,0)===9000&&amounts.filter((_,i)=>i%2===1).reduce((a,b)=>a+b,0)===9000,name+" mint conservation mismatch");
 const row={name,slot:context.slot,marketBytes:bytes,footprintBytes:bytes+330,marketRent:rent,footprintLamports:m.lamports+b.lamports+c.lamports,sponsorLamports:s.lamports,sponsorMarketRentLedger:normalizedSponsor(s.lamports),marketHash:hash(m.data),amounts};
 report.snapshots.push(row);console.log(JSON.stringify(row));await save();return row;
}
try{
 for(const chunk of programChunks(elf))await cheat("surfnet_writeProgram",[P.toBase58(),chunk.data,chunk.offset]);
 fail((await rpc.getAccountInfo(P,"confirmed"))?.executable,"Probe deployment failed");
 const funding=await Promise.all([payer,...(feeOptimized?[]:[sponsor]),taker,...makers].map(a=>rpc.requestAirdrop(a.publicKey,2000000000)));
 await Promise.all(funding.map(sig=>waitForFinalized(rpc,sig,{receiptRequired:false})));
 for(const mint of [bm,qm]){
  const data=classicMintBytes(payer.publicKey);data.writeBigUInt64LE(9000n,36);await seed(mint,T,data);
 }
 for(const a of actors){
  await seed(a.base,T,classicTokenBytes(bm,a.owner.publicKey,1000n));
  await seed(a.quote,T,classicTokenBytes(qm,a.owner.publicKey,1000n));
 }
 const vaultSetup=[];
 for(const [vault,mint,seed] of [[base,bm,baseSeed],[quote,qm,quoteSeed]]){
  const lamports=await rpc.getMinimumBalanceForRentExemption(165);
  fail(!(await rpc.getAccountInfo(vault.publicKey,"confirmed")),"Vault already exists");
  const create=feeOptimized?SystemProgram.createAccountWithSeed({fromPubkey:payer.publicKey,basePubkey:payer.publicKey,seed,newAccountPubkey:vault.publicKey,lamports,space:165,programId:T}):SystemProgram.createAccount({fromPubkey:payer.publicKey,newAccountPubkey:vault.publicKey,lamports,space:165,programId:T});
  const instructions=[create,ix([meta(vault.publicKey,true),meta(mint)],Buffer.concat([Buffer.from([18]),authority.toBuffer()]),T)];
  if(claimantPays) vaultSetup.push(...instructions);
  else await send("vault-init",instructions,feeOptimized?[]:[vault]);
 }
 if(claimantPays) await send("vault-init",vaultSetup);
 const rent=await rpc.getMinimumBalanceForRentExemption(404);
 await send("market-init",[SystemProgram.createAccount({fromPubkey:payer.publicKey,newAccountPubkey:market.publicKey,lamports:rent,space:404,programId:P}),indexedInitializeMarket(P,custodyAccounts(),{layout,capacity:8,sqrtPriceX64:1n<<64n})],[market,sponsor]);
 // Measure ALT provisioning separately. The current signed ABI cannot
 // assume a six-owner static-key packet fits. Use a real signed table,
 // not a fabricated in-memory lookup account.
 const ALT=web3.AddressLookupTableProgram;
 const recentSlot=await rpc.getSlot("finalized");
 const [create,tableKey]=ALT.createLookupTable({authority:payer.publicKey,payer:payer.publicKey,recentSlot});
 if(!claimantPays) await send("alt-create",[create]);
 const addresses=[market.publicKey,bm,qm,base.publicKey,quote.publicKey,authority,T,sponsor.publicKey,SYS,...actors.slice(0,8).map(a=>a.quote),...(claimantPays?actors.slice(0,8).map(a=>a.base):[])];
 const extend=ALT.extendLookupTable({lookupTable:tableKey,authority:payer.publicKey,payer:payer.publicKey,addresses});
 if(claimantPays) await send("alt-create-extend",[create,extend]);
 else await send("alt-extend",[extend]);
 const lookup=(await rpc.getAddressLookupTable(tableKey,{commitment:"finalized"})).value;
 fail(lookup&&lookup.state.addresses.length===addresses.length&&addresses.every((a,i)=>a.equals(lookup.state.addresses[i])),"Lookup readback mismatch");
 const altAccount=await rpc.getAccountInfo(tableKey,"finalized");
 fail(altAccount,"Missing lookup account");
 report.lookupTable={address:tableKey.toBase58(),bytes:altAccount.data.length,lamports:altAccount.lamports,setupStages:claimantPays?["alt-create-extend"]:["alt-create","alt-extend"]};
 const sponsorStart=normalizedSponsor(await rpc.getBalance(sponsor.publicKey,"finalized"));
 const makerInstructions=i=>{
  const a=actors[i];
  return [
   indexedRegisterSeat(P,makerAccounts(a.owner),{index:i,growthCap:cap}),
   deposit(a,i),
   indexedPlaceOrder(P,makerAccounts(a.owner),{side:"ask",index:i,generation:1,baseQty:100,priceX64:1n<<64n,sqrtPriceX64:1n<<64n,growthCap:cap}),
  ];
 };
 // Use the finalized lookup table to group four independent makers.
 // Every owner and the rent sponsor still sign.
 if(claimantPays){
  for(let i=0;i<8;i+=4) await send("maker-setup-"+i,[i,i+1,i+2,i+3].flatMap(makerInstructions),[...makers.slice(i,i+4),sponsor],null,[lookup]);
 }else{
  for(let i=0;i<8;i++) await send("maker-setup-"+i,makerInstructions(i),[makers[i],sponsor]);
 }
 const resting=await snapshot("resting",1364,800,0,0);
 fail(sponsorStart-resting.sponsorMarketRentLedger===resting.marketRent-rent,"Maker setup rent delta mismatch");
 await send("execute", [settlement()],[taker,sponsor]);
 const pending=await snapshot("pending",derivedPending?1684:1812,0,808,0);
 fail(resting.sponsorMarketRentLedger-pending.sponsorMarketRentLedger===pending.marketRent-resting.marketRent,"Execution rent mismatch");
 const first=[0,1,2,3,4,5],last=[6,7];
 await send("bad-last-batch",[batch(first,true)],makers.slice(0,6),{InstructionError:[1,"InvalidAccountData"]},[lookup],claimantPays?makers[0]:payer);
 const failed=await snapshot("bad-batch-rollback",derivedPending?1684:1812,0,808,0);
 fail(failed.marketHash===pending.marketHash&&failed.sponsorMarketRentLedger===pending.sponsorMarketRentLedger,"Bad batch changed state");
 if(serialClaims){
  let previous=pending;
  for(let i=0;i<8;i++){
   const a=actors[i];
   const claim=indexedSerialClaim(P,{
    market:market.publicKey,baseMint:bm,quoteMint:qm,baseVault:base.publicKey,
    quoteVault:quote.publicKey,vaultAuthority:authority,tokenProgram:T,
    sponsor:sponsor.publicKey,systemProgram:SYS,
   },{owner:a.owner.publicKey,baseDestination:a.base,quoteDestination:a.quote,
    index:i,generation:1,epoch:1});
   await send("serial-"+i,[claim],[a.owner],null,[],a.owner);
   const current=await snapshot(i===7?"paid":"serial-paid-"+i,1684,0,808-100*(i+1),i+1);
   fail(current.sponsorMarketRentLedger===previous.sponsorMarketRentLedger,"Serial rent mismatch");
   previous=current;
  }
 }else{
 await send("batch-6",[batch(first)],makers.slice(0,6),null,[lookup],claimantPays?makers[0]:payer);
 const six=await snapshot("six-paid",derivedPending?1684:1716,0,208,6);
 fail(six.sponsorMarketRentLedger-pending.sponsorMarketRentLedger===pending.marketRent-six.marketRent,"Six claim refund mismatch");
 await send("batch-2",[batch(last)],makers.slice(6),null,[lookup],claimantPays?makers[6]:payer);
 await snapshot("paid",1684,0,8,8);
 fail(report.snapshots.at(-1).sponsorMarketRentLedger-six.sponsorMarketRentLedger===six.marketRent-report.snapshots.at(-1).marketRent,"Final refund mismatch");
 }
 const paid=report.snapshots.at(-1);
 const success=report.receipts.filter(r=>r.error===null),settle=success.filter(r=>["execute","batch-6","batch-2"].includes(r.name)||r.name.startsWith("serial-"));
 if(feeOptimized&&!serialClaims){
  fail(success.filter(r=>r.name==="vault-init").every(r=>r.signers===1),"Seeded vault signature mismatch");
  fail(success.filter(r=>r.name.startsWith("maker-setup-")).every(r=>r.signers===(claimantPays?5:2)),"Sponsor/payer signature mismatch");
  fail(settle[0].signers===2&&settle[1].signers===(claimantPays?6:7)&&settle[2].signers===(claimantPays?2:3),"Settlement signature mismatch");
  fail(success.reduce((n,r)=>n+r.fee,0)===(claimantPays?120000:170000),"Unexpected optimized lifecycle network fees");
 }
 const totals=rows=>({transactions:rows.length,computeUnits:rows.reduce((n,r)=>n+r.computeUnits,0),feesLamports:rows.reduce((n,r)=>n+r.fee,0),wireBytes:rows.reduce((n,r)=>n+r.wireBytes,0),maxPacketBytes:Math.max(...rows.map(r=>r.wireBytes))});
 report.metrics={settlement:totals(settle),fullLifecycleIncludingLookup:totals(success),lookupSetup:totals(success.filter(r=>r.name.startsWith("alt-"))),footprint:{resting:resting.footprintBytes,pending:pending.footprintBytes,paid:paid.footprintBytes,restingLamports:resting.footprintLamports,paidLamports:paid.footprintLamports},failedTransactions:totals(report.receipts.filter(r=>r.error!==null)),scope:"isolated indexed diagnostic; not paired Manifest acceptance; lookup rent reported separately"};
 report.complete=true;console.log(JSON.stringify(report.metrics));
}catch(error){report.error=error.message;throw error;}finally{await save();}
