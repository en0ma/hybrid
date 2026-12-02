// Disposable offline Surfpool setup diagnostic. Never use on a public RPC.
import {PublicKey,ComputeBudgetProgram,TransactionMessage,VersionedTransaction} from "@solana/web3.js";
import {createHash} from "node:crypto";
import bs58 from "bs58";
import {PROGRAM_ID,TOKEN_PROGRAM_ID} from "./abi.js";
import {marketBytes,detachedBookPage,classicTokenBytes} from "./provision-surfpool.js";
import {planSignedActiveSetup,MARKET_BYTES,VAULT_BYTES,RESERVE_BYTES} from "./m86-signed-setup.mjs";
import {auditSignedSetup} from "./m86-signed-setup-receipts.mjs";
import {submitAndReconcileOnce,waitForFinalized} from "./m84-metrics.mjs";

const H=new PublicKey(PROGRAM_ID),T=new PublicKey(TOKEN_PROGRAM_ID);
const pk=key=>key.toBase58();
const fail=(ok,message)=>{if(!ok)throw Error(message);};
const digest=data=>createHash("sha256").update(data).digest("hex");

export async function runFundedSignedSetup(rpc,{payer,market,baseVault,quoteVault,baseMint,quoteMint},
 result,checkpoint){
 const endpoint=new URL(rpc.rpcEndpoint);
 fail(process.env.M84_OFFLINE_FIXTURE==="1"&&endpoint.protocol==="http:"&&
  endpoint.hostname==="127.0.0.1"&&endpoint.port&&endpoint.pathname==="/"&&
  !endpoint.username&&!endpoint.password&&!endpoint.search&&!endpoint.hash,
  "Explicit offline Surfpool required for signed setup");
 const genesis=await rpc.getGenesisHash();
 const args={genesis:new PublicKey(genesis),payer:payer.publicKey,market:market.publicKey,baseVault:baseVault.publicKey,
  quoteVault:quoteVault.publicKey,baseMint,quoteMint,
  marketRent:await rpc.getMinimumBalanceForRentExemption(MARKET_BYTES),
  vaultRent:await rpc.getMinimumBalanceForRentExemption(VAULT_BYTES)};
 const plan=planSignedActiveSetup(args),a=plan.accounts;
 const targets=[a.market,a.custody,a.askPage,a.askOwnerPage,a.bidPage,a.bidOwnerPage,a.baseVault,a.quoteVault,a.reserve];
 Object.assign(result,{kind:"signed-active-setup-diagnostic",network:"offline-surfpool",genesis,
  verified:false,accounts:Object.fromEntries(Object.entries(a).map(([k,v])=>[k,pk(v)])),
  vaultAuthority:pk(plan.vaultAuthority),marketRent:args.marketRent,vaultRent:args.vaultRent,attempts:[]});
 await checkpoint();
 const before=await rpc.getMultipleAccountsInfoAndContext([a.payer,...targets],{commitment:"finalized"});
 fail(before.value[0]&&before.value.slice(1).every(x=>x===null),"Expected fresh setup targets and funded payer");
 result.payerBefore={slot:before.context.slot,lamports:before.value[0].lamports};
 const evidence=[];
 for(const [i,group] of plan.groups.entries()){
  const signer=[baseVault,quoteVault,market,market][i];
  const {blockhash}=await rpc.getLatestBlockhash("confirmed");
  const message=new TransactionMessage({payerKey:a.payer,recentBlockhash:blockhash,
   instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...group.instructions]}).compileToV0Message();
  const tx=new VersionedTransaction(message);tx.sign([payer,signer]);
  const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
  fail(wire.length<=1232,"Oversize setup packet");
  const attempt={stage:group.stage,signature,wireBase64:wire.toString("base64"),status:"prepared"};
  result.attempts.push(attempt);await checkpoint();
  const sim=await rpc.simulateTransaction(tx,{sigVerify:true,replaceRecentBlockhash:false,commitment:"confirmed"});
  fail(sim.value.err===null,"Signed setup simulation failed "+group.stage+" "+JSON.stringify(sim.value.err));
  attempt.status="submission-attempted";await checkpoint();
  const {receipt}=await submitAndReconcileOnce({signature,
   sendOnce:()=>rpc.sendRawTransaction(wire,{maxRetries:0,skipPreflight:false}),
   reconcile:sig=>waitForFinalized(rpc,sig)});
  evidence.push({stage:group.stage,receipt,wire,signature});
  Object.assign(attempt,{status:"finalized",slot:receipt.slot,computeUnits:receipt.meta.computeUnitsConsumed,
   feeLamports:receipt.meta.fee,simulationComputeUnits:sim.value.unitsConsumed});
  await checkpoint();
 }
 const audited=auditSignedSetup(args,evidence);
 result.receipts=audited.receipts;result.metrics=audited.metrics;
 const last=audited.receipts.at(-1).slot;
 const after=await rpc.getMultipleAccountsInfoAndContext([a.payer,...targets],
  {commitment:"finalized",minContextSlot:last});
 fail(after.context.slot>=last&&after.value.every(Boolean),"Missing finalized setup accounts");
 fail(await rpc.getGenesisHash()===genesis,"Genesis changed during setup");
 const header=marketBytes(a.askOwnerPage,a.bidOwnerPage);header.writeUInt16LE(1,10);
 const custody=Buffer.alloc(192);
 const bump=PublicKey.findProgramAddressSync([Buffer.from("custody"),a.market.toBuffer()],H)[1];
 custody.write("HYBCUST1");custody[8]=1;custody[9]=bump;custody[10]=6;custody[11]=6;
 [a.market,baseMint,quoteMint,a.baseVault,a.quoteVault].forEach((key,i)=>key.toBuffer().copy(custody,16+i*32));
 const reserve=Buffer.alloc(RESERVE_BYTES);
 reserve.write("HYBLAZY1");reserve[8]=1;
 reserve[9]=PublicKey.findProgramAddressSync([Buffer.from("lazy-reserve"),a.market.toBuffer()],H)[1];
 a.market.toBuffer().copy(reserve,16);args.genesis.toBuffer().copy(reserve,48);
 const expected=[header,custody,detachedBookPage(0),detachedBookPage(0,true),
  detachedBookPage(0),detachedBookPage(0,true),
  classicTokenBytes(baseMint,plan.vaultAuthority),classicTokenBytes(quoteMint,plan.vaultAuthority),reserve];
 const rents=await Promise.all(expected.map(data=>rpc.getMinimumBalanceForRentExemption(data.length)));
 const footprint=targets.map((key,i)=>{
  const account=after.value[i+1],owner=i===6||i===7?T:H;
  fail(account.owner.equals(owner)&&!account.executable&&account.data.equals(expected[i])&&
   account.lamports===rents[i],"Signed setup readback mismatch: "+pk(key));
  return {address:pk(key),owner:pk(owner),bytes:account.data.length,lamports:account.lamports,
   dataSha256:digest(account.data)};
 });
 const allocatedLamports=footprint.reduce((n,x)=>n+x.lamports,0);
 const payerAfter=after.value[0].lamports;
 fail(Number.isSafeInteger(payerAfter)&&result.payerBefore.lamports-payerAfter===allocatedLamports+audited.metrics.feeLamports,
  "Signed setup payer/fee/rent reconciliation mismatch");
 Object.assign(result,{payerAfter:{slot:after.context.slot,lamports:payerAfter},
  footprint:{slot:after.context.slot,accounts:footprint,bytes:footprint.reduce((n,x)=>n+x.bytes,0),
   lamports:allocatedLamports},verified:true});
 await checkpoint();
 return result;
}
