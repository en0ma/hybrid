import test from "node:test";
import assert from "node:assert/strict";
import {Keypair,PublicKey,ComputeBudgetProgram,TransactionMessage,VersionedTransaction} from "@solana/web3.js";
import bs58 from "bs58";
import {planSignedActiveSetup} from "./m86-signed-setup.mjs";
import {auditSignedSetup} from "./m86-signed-setup-receipts.mjs";

function fixture(){
 const roles=["payer","market","baseMint","quoteMint","baseVault","quoteVault"];
 const signers=Object.fromEntries(roles.map(role=>[role,Keypair.generate()]));
 const args={...Object.fromEntries(roles.map(role=>[role,signers[role].publicKey])),
  marketRent:1000000,vaultRent:2000000,genesis:Keypair.generate().publicKey};
 const plan=planSignedActiveSetup(args);
 const make=(i,mutate=x=>x)=>{
  const g=plan.groups[i],role=["baseVault","quoteVault","market","market"][i];
  const message=new TransactionMessage({payerKey:args.payer,
   recentBlockhash:PublicKey.default.toBase58(),
   instructions:mutate([ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...g.instructions])}).compileToV0Message();
  const tx=new VersionedTransaction(message);
  tx.sign([signers.payer,signers[role]]);
  const signatures=tx.signatures.map(s=>bs58.encode(s));
  return {stage:g.stage,signature:signatures[0],wire:Buffer.from(tx.serialize()),
   receipt:{version:0,slot:100+i,meta:{err:null,computeUnitsConsumed:1000+i,fee:10000},
    transaction:{signatures,message}}};
 };
 return {args,evidence:plan.groups.map((_,i)=>make(i)),make};
}
test("audit all signed setup costs and target identities without mixing settlement",()=>{
 const {args,evidence}=fixture(),out=auditSignedSetup(args,evidence);
 assert.deepEqual(out.receipts.map(r=>r.opcode),[18,18,47,39]);
 assert.deepEqual(out.receipts.map(r=>r.target),[args.baseVault,args.quoteVault,args.market,args.market].map(k=>k.toBase58()));
 assert.equal(out.metrics.transactionCount,4);
 assert.equal(out.metrics.computeUnits,4006);
 assert.equal(out.metrics.feeLamports,40000);
 assert.equal(out.metrics.packetBytesTotal,evidence.reduce((n,r)=>n+r.wire.length,0));
});
test("reject incomplete, duplicate, reordered, changed or failed signed setup receipts",()=>{
 const {args,evidence,make}=fixture();
 const replace=(i,r)=>evidence.map((v,j)=>i===j?r:v);
 assert.throws(()=>auditSignedSetup(args,evidence.slice(0,3)));
 assert.throws(()=>auditSignedSetup(args,[evidence[1],evidence[0],evidence[2],evidence[3]]));
 assert.throws(()=>auditSignedSetup(args,replace(1,{...evidence[1],signature:evidence[0].signature})));
 assert.throws(()=>auditSignedSetup(args,replace(0,{...evidence[0],wire:Buffer.alloc(evidence[0].wire.length)})));
 assert.throws(()=>auditSignedSetup(args,replace(1,{...evidence[1],receipt:{...evidence[1].receipt,slot:99}})));
 assert.throws(()=>auditSignedSetup(args,replace(2,{...evidence[2],receipt:{...evidence[2].receipt,
  meta:{...evidence[2].receipt.meta,err:{InstructionError:[2,"InvalidAccountData"]}}}})));
 assert.throws(()=>auditSignedSetup({...args,vaultRent:args.vaultRent+1},evidence));
 assert.throws(()=>auditSignedSetup({...args,genesis:Keypair.generate().publicKey},evidence));
 assert.throws(()=>auditSignedSetup(args,replace(0,make(0,ix=>[
  ComputeBudgetProgram.setComputeUnitLimit({units:300000}),...ix.slice(1)]))));
 assert.throws(()=>auditSignedSetup(args,replace(2,make(2,ix=>[...ix,ix[0]]))));
});
