// Disposable, signed layout-7 runtime fixture; never a public RPC.
import * as web3 from "@solana/web3.js";
import bs58 from "bs58";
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
const [payer,sponsor,maker,market,base,quote,taker]=Array.from({length:7},actor);
const bm=actor().publicKey,qm=actor().publicKey,external=actor().publicKey;
const makerQuote=actor().publicKey,takerBase=actor().publicKey,takerQuote=actor().publicKey;
const [authority]=PublicKey.findProgramAddressSync([Buffer.from("vault-authority"),market.publicKey.toBuffer()],P);
const elf=await readFile(process.env.M87_INDEXED_SBF_PATH);
const report={kind:"m87-indexed-runtime",head,program:P.toBase58(),elfSha256:hash(elf),elfBytes:elf.length,genesis:await rpc.getGenesisHash(),receipts:[],snapshots:[],complete:false};
await mkdir(".m87-indexed-evidence",{recursive:true});
const save=()=>writeFile(".m87-indexed-evidence/runtime.json",JSON.stringify(report,null,2)+"\n");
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
async function send(name,instructions,signers=[],expectedError=null){
 const {blockhash}=await rpc.getLatestBlockhash("confirmed");
 const message=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:blockhash,instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000+report.receipts.length}),...instructions]}).compileToV0Message();
 const tx=new VersionedTransaction(message);tx.sign([payer,...signers]);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
 fail(JSON.stringify(sim.value.err)===JSON.stringify(expectedError),name+" unexpected simulation: "+JSON.stringify(sim.value.err)+" "+JSON.stringify(sim.value.logs));
 fail(await rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:expectedError!==null})===signature,"Signature mismatch");
 const receipt=await waitForFinalized(rpc,signature,{expectedError});
 report.receipts.push({name,signature,slot:receipt.slot,wireSha256:hash(wire),wireBytes:wire.length,computeUnits:receipt.meta.computeUnitsConsumed,fee:receipt.meta.fee,error:receipt.meta.err,logs:receipt.meta.logMessages});
 console.log(JSON.stringify(report.receipts.at(-1)));
 await save();
}
async function snapshot(name,bytes,baseAtoms,externalAtoms){
 const [m,s,b,e]=await rpc.getMultipleAccountsInfo([market.publicKey,sponsor.publicKey,base.publicKey,external],"finalized");
 fail(m?.owner.equals(P)&&m.data.length===bytes&&m.data[296]===7&&m.data.subarray(320,352).equals(sponsor.publicKey.toBuffer()),name+" market mismatch");
 const rent=await rpc.getMinimumBalanceForRentExemption(bytes);
 fail(m.lamports===rent+37,name+" rent/surplus mismatch");
 fail(b.data.readBigUInt64LE(64)===BigInt(baseAtoms)&&e.data.readBigUInt64LE(64)===BigInt(externalAtoms),name+" token mismatch");
 const row={name,bytes,rent,marketLamports:m.lamports,sponsorLamports:s.lamports,marketHash:hash(m.data),baseAtoms,externalAtoms};
 report.snapshots.push(row);await save();return row;
}
const ordinary=(data,signSponsor)=>ix([meta(market.publicKey,true),meta(maker.publicKey,false,true),meta(sponsor.publicKey,true,signSponsor),meta(SYS)],data);
const collateral=(op,amount,asset=0)=>ix([meta(market.publicKey,true),meta(maker.publicKey,false,true),meta(bm),meta(qm),meta(base.publicKey,true),meta(quote.publicKey,true),meta(asset===0?external:makerQuote,true),meta(authority),meta(T)],Buffer.concat([Buffer.from([op,asset]),u16(0),u64(1),u64(amount)]));
const register=cap=>Buffer.concat([Buffer.from([12]),u16(0),u64(cap)]);
const place=(cap,bid=false)=>Buffer.concat([Buffer.from([bid?8:6]),u16(0),u64(1),u64(100),q,q,u64(cap)]);
const cancel=Buffer.concat([Buffer.from([7]),u16(0),u64(1),u64(1),u64(0)]);
const denied={InstructionError:[1,"InsufficientFunds"]};
try{
 for(const chunk of programChunks(elf))await cheat("surfnet_writeProgram",[P.toBase58(),chunk.data,chunk.offset]);
 fail((await rpc.getAccountInfo(P,"confirmed"))?.executable,"Probe deployment failed");
 for(const a of [payer,sponsor,maker,taker]){
  const sig=await rpc.requestAirdrop(a.publicKey,2000000000);
  await waitForFinalized(rpc,sig,{receiptRequired:false});
 }
 for(const mint of [bm,qm]){
  const data=classicMintBytes(payer.publicKey);data.writeBigUInt64LE(2000n,36);await seed(mint,T,data);
 }
 await seed(external,T,classicTokenBytes(bm,maker.publicKey,1000n));
 await seed(makerQuote,T,classicTokenBytes(qm,maker.publicKey,1000n));
 await seed(takerBase,T,classicTokenBytes(bm,taker.publicKey,1000n));
 await seed(takerQuote,T,classicTokenBytes(qm,taker.publicKey,1000n));
 for(const [vault,mint] of [[base,bm],[quote,qm]]){
  const lamports=await rpc.getMinimumBalanceForRentExemption(165);
  await send("vault-init",[SystemProgram.createAccount({fromPubkey:payer.publicKey,newAccountPubkey:vault.publicKey,lamports,space:165,programId:T}),ix([meta(vault.publicKey,true),meta(mint)],Buffer.concat([Buffer.from([18]),authority.toBuffer()]),T)],[vault]);
 }
 const rent=await rpc.getMinimumBalanceForRentExemption(404);
 await send("market-init",[SystemProgram.createAccount({fromPubkey:payer.publicKey,newAccountPubkey:market.publicKey,lamports:rent+37,space:404,programId:P}),ix([meta(market.publicKey,true,true),meta(bm),meta(qm),meta(base.publicKey),meta(quote.publicKey),meta(authority),meta(T),meta(sponsor.publicKey,true,true)],Buffer.concat([Buffer.from([47,7,8]),q]))],[market,sponsor]);
 const empty=await snapshot("empty",404,0,1000);
 await send("unsigned-growth",[ordinary(register(10000000),false)],[maker],denied);
 const unchanged=await snapshot("unsigned-growth-rollback",404,0,1000);
 fail(unchanged.marketHash===empty.marketHash&&unchanged.sponsorLamports===empty.sponsorLamports,"Unsigned growth mutated state");
 await send("capped-growth",[ordinary(register(0),true)],[maker,sponsor],denied);
 const capped=await snapshot("capped-growth-rollback",404,0,1000);
 fail(capped.marketHash===empty.marketHash&&capped.sponsorLamports===empty.sponsorLamports,"Capped growth mutated state");
 await send("register",[ordinary(register(10000000),true)],[maker,sponsor]);
 const seated=await snapshot("registered",476,0,1000);
 fail(empty.sponsorLamports-seated.sponsorLamports===seated.rent-empty.rent,"Registration rent debit mismatch");
 await send("deposit",[collateral(13,100)],[maker]);
 await send("place",[ordinary(place(10000000),true)],[maker,sponsor]);
 const resting=await snapshot("resting",524,100,900);
 fail(seated.sponsorLamports-resting.sponsorLamports===resting.rent-seated.rent,"Order rent debit mismatch");
 await send("locked-withdrawal",[collateral(14,1)],[maker],denied);
 const locked=await snapshot("locked-withdrawal-rollback",524,100,900);
 fail(locked.marketHash===resting.marketHash&&locked.sponsorLamports===resting.sponsorLamports,"Locked withdrawal mutated state");
 await send("cancel",[ordinary(cancel,false)],[maker]);
 const cancelled=await snapshot("cancelled",476,100,900);
 fail(cancelled.sponsorLamports-resting.sponsorLamports===resting.rent-cancelled.rent,"Refund mismatch");
 await send("withdraw",[collateral(14,100)],[maker]);
 const paid=await snapshot("withdrawn",476,0,1000);
 fail(paid.sponsorLamports===seated.sponsorLamports,"Unexpected sponsor change");
 const settlement=(who,eb,eq,data,signSponsor)=>ix([meta(market.publicKey,true),meta(who.publicKey,false,true),meta(bm),meta(qm),meta(base.publicKey,true),meta(quote.publicKey,true),meta(eb,true),meta(eq,true),meta(authority),meta(T),meta(sponsor.publicKey,true,signSponsor),meta(SYS)],data);
 const trade=(bid,cap)=>settlement(taker,takerBase,takerQuote,Buffer.concat([Buffer.from([bid?51:50]),u64(100),u64(bid?100:101),u64(cap)]),cap!==0);
 const claim=(epoch)=>settlement(maker,external,makerQuote,Buffer.concat([Buffer.from([52]),u16(0),u64(1),u64(epoch)]),false);
 const wallets=async()=>{
  const keys=[base.publicKey,quote.publicKey,external,makerQuote,takerBase,takerQuote];
  const rows=await rpc.getMultipleAccountsInfo(keys,"finalized");
  fail(rows.every(a=>a?.owner.equals(T)&&a.data.length===165),"Invalid token accounts");
  return rows.map(a=>Number(a.data.readBigUInt64LE(64)));
 };
 const exact=async(expected)=>{const actual=await wallets();fail(JSON.stringify(actual)===JSON.stringify(expected),"SPL conservation mismatch "+JSON.stringify(actual));return actual;};
 await send("ask-deposit",[collateral(13,100)],[maker]);
 await send("ask-place",[ordinary(place(10000000),true)],[maker,sponsor]);
 const preAsk=await snapshot("ask-resting",524,100,900);
 await exact([100,0,900,1000,1000,1000]);
 await send("trade-growth-cap",[trade(false,0)],[taker],denied);
 const capRollback=await snapshot("trade-cap-rollback",524,100,900);
 fail(capRollback.marketHash===preAsk.marketHash&&capRollback.sponsorLamports===preAsk.sponsorLamports,"Trade cap rollback mismatch");
 await exact([100,0,900,1000,1000,1000]);
 // Force a later instruction to fail after the real trade, resize and
 // token CPIs succeeded. Runtime must roll the entire transaction back.
 await send("late-trade-rollback",[trade(false,10000000),ix([],Buffer.from([255]))],[taker,sponsor],{InstructionError:[2,"NotEnoughAccountKeys"]});
 const late=await snapshot("late-trade-rollback",524,100,900);
 fail(late.marketHash===preAsk.marketHash&&late.sponsorLamports===preAsk.sponsorLamports,"Late trade rollback mismatch");
 await exact([100,0,900,1000,1000,1000]);
 await send("ask-trade",[trade(false,10000000)],[taker,sponsor]);
 const pending=await snapshot("ask-pending",636,0,900);
 fail(preAsk.sponsorLamports-pending.sponsorLamports===pending.rent-preAsk.rent,"Trade growth rent mismatch");
 await exact([0,101,900,1000,1100,899]);
 await send("late-claim-rollback",[claim(1),ix([],Buffer.from([255]))],[maker],{InstructionError:[2,"NotEnoughAccountKeys"]});
 const claimRollback=await snapshot("late-claim-rollback",636,0,900);
 fail(claimRollback.marketHash===pending.marketHash&&claimRollback.sponsorLamports===pending.sponsorLamports,"Late claim rollback mismatch");
 await exact([0,101,900,1000,1100,899]);
 await send("ask-claim",[claim(1)],[maker]);
 const askPaid=await snapshot("ask-paid",620,0,900);
 fail(askPaid.sponsorLamports-pending.sponsorLamports===pending.rent-askPaid.rent,"Claim refund mismatch");
 await exact([0,1,900,1100,1100,899]);
 await send("replay-claim",[claim(1)],[maker],{InstructionError:[1,"InvalidSeeds"]});
 const replay=await snapshot("claim-replay-rollback",620,0,900);
 fail(replay.marketHash===askPaid.marketHash&&replay.sponsorLamports===askPaid.sponsorLamports,"Claim replay changed state");
 await exact([0,1,900,1100,1100,899]);
 await send("bid-deposit",[collateral(13,100,1)],[maker]);
 await send("bid-place",[ordinary(place(10000000,true),true)],[maker,sponsor]);
 const preBid=await snapshot("bid-resting",668,0,900);
 await exact([0,101,900,1000,1100,899]);
 await send("bid-trade",[trade(true,10000000)],[taker,sponsor]);
 // The first completely paid epoch slot is reused; the new roster
 // replaces the old one instead of growing a second epoch.
 const bidPending=await snapshot("bid-pending",636,100,900);
 fail(bidPending.sponsorLamports-preBid.sponsorLamports===preBid.rent-bidPending.rent,"Bid trade refund mismatch");
 await exact([100,1,900,1000,1000,999]);
 await send("bid-claim",[claim(2)],[maker]);
 const bidPaid=await snapshot("bid-paid",620,1,999);
 fail(bidPaid.sponsorLamports-bidPending.sponsorLamports===bidPending.rent-bidPaid.rent,"Bid claim refund mismatch");
 await exact([1,1,999,1000,1000,999]);
 // Keep both assets pending for the same maker in two different epochs.
 await send("batch-ask-deposit",[collateral(13,100)],[maker]);
 await send("batch-ask-place",[ordinary(place(10000000),true)],[maker,sponsor]);
 await send("batch-ask-trade",[trade(false,10000000)],[taker,sponsor]);
 await send("batch-bid-deposit",[collateral(13,100,1)],[maker]);
 await send("batch-bid-place",[ordinary(place(10000000,true),true)],[maker,sponsor]);
 await send("batch-bid-trade",[trade(true,10000000)],[taker,sponsor]);
 const both=await snapshot("batch-pending",780,101,899);
 await exact([101,102,899,900,1000,998]);
 const batch=(secondEpoch=4)=>ix([
  meta(market.publicKey,true),meta(bm),meta(qm),meta(base.publicKey,true),meta(quote.publicKey,true),meta(authority),meta(T),meta(sponsor.publicKey,true),meta(SYS),
  meta(maker.publicKey,false,true),meta(makerQuote,true),meta(maker.publicKey,false,true),meta(external,true),
 ],Buffer.concat([Buffer.from([59,2,1]),u16(0),u64(1),u64(3),Buffer.from([0]),u16(0),u64(1),u64(secondEpoch)]));
 await send("invalid-last-batch-claim",[batch(999)],[maker],{InstructionError:[1,"InvalidAccountData"]});
 const invalid=await snapshot("invalid-batch-rollback",780,101,899);
 fail(invalid.marketHash===both.marketHash&&invalid.sponsorLamports===both.sponsorLamports,"Invalid batch mutated state");
 await exact([101,102,899,900,1000,998]);
 await send("late-batch-rollback",[batch(),ix([],Buffer.from([255]))],[maker],{InstructionError:[2,"NotEnoughAccountKeys"]});
 const lateBatch=await snapshot("late-batch-rollback",780,101,899);
 fail(lateBatch.marketHash===both.marketHash&&lateBatch.sponsorLamports===both.sponsorLamports,"Late batch mutated state");
 await exact([101,102,899,900,1000,998]);
 await send("batch-claim",[batch()],[maker]);
 const batchPaid=await snapshot("batch-paid",764,2,998);
 fail(batchPaid.sponsorLamports-both.sponsorLamports===both.rent-batchPaid.rent,"Batch rent refund mismatch");
 report.finalTokenAtoms=await exact([2,2,998,1000,1000,998]);
 await send("batch-replay",[batch()],[maker],{InstructionError:[1,"InvalidSeeds"]});
 const batchReplay=await snapshot("batch-replay-rollback",764,2,998);
 fail(batchReplay.marketHash===batchPaid.marketHash&&batchReplay.sponsorLamports===batchPaid.sponsorLamports,"Batch replay mutated state");
 await exact(report.finalTokenAtoms);
 report.complete=true;
}catch(error){report.error=error.message;throw error;}finally{await save();}
