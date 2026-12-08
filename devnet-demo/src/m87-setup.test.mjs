import test from "node:test";
import assert from "node:assert/strict";
import {Keypair,TransactionMessage,VersionedTransaction,PublicKey,ComputeBudgetProgram} from "@solana/web3.js";
import bs58 from "bs58";
import {auditExecutedReceipt,summarizeReceipts} from "./m84-metrics.mjs";
test("maker bundle requires exact wire, order, market and one maker signer",()=>{
 const payer=Keypair.generate(),programId=Keypair.generate().publicKey,market=Keypair.generate().publicKey;
 const instructions=[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...[12,13,6].map(op=>({programId,keys:[{pubkey:market,isWritable:true,isSigner:false},{pubkey:payer.publicKey,isWritable:false,isSigner:true}],data:Buffer.from([op])}))];
 const message=new TransactionMessage({payerKey:payer.publicKey,recentBlockhash:new PublicKey(Buffer.alloc(32,8)).toBase58(),instructions}).compileToV0Message();
 const tx=new VersionedTransaction(message);tx.sign([payer]);
 const wire=Buffer.from(tx.serialize()),signature=bs58.encode(tx.signatures[0]);
 const receipt={version:0,slot:1,meta:{err:null,computeUnitsConsumed:100,fee:5000},transaction:{signatures:[signature],message}};
 const opts={signature,wire,programId,market,bs58,makerSetup:{owner:payer.publicKey,opcodes:[12,13,6]}};
 const proof=auditExecutedReceipt(receipt,opts);
 assert.deepEqual(proof.opcodes,[12,13,6]);assert.equal(proof.signerCount,1);
 assert.throws(()=>auditExecutedReceipt(receipt,{...opts,makerSetup:null}),/market/);
 assert.throws(()=>auditExecutedReceipt(receipt,{...opts,makerSetup:{...opts.makerSetup,opcodes:[1,2,6]}}),/sequence/);
 assert.throws(()=>auditExecutedReceipt(receipt,{...opts,makerSetup:{...opts.makerSetup,owner:Keypair.generate().publicKey}}),/sequence/);
 assert.throws(()=>auditExecutedReceipt(receipt,{...opts,market:Keypair.generate().publicKey}),/sequence/);
 const summary=summarizeReceipts([{stage:"maker-setup",...proof},{stage:"execute",...proof,signature:"execution"},{stage:"payout",...proof,signature:"payout"}]);
 assert.equal(summary.allTransactionCount,3);assert.equal(summary.allComputeUnits,300);assert.equal(summary.settlementComputeUnits,200);
});

import {recordReceiptIdentity} from "./m87-setup-identity.mjs";
test("deterministic signatures may repeat only across isolated variants of the same fixture",()=>{
 const seen=new Map(),r={signature:"sig",stage:"initialize",opcode:18,packetBytes:600,accountKeys:5,instructionMetas:3,feeLamports:10000};
 const d={n:8,trial:0,variant:"serial",protocol:"hybrid"};
 recordReceiptIdentity(seen,r,d);
 recordReceiptIdentity(seen,r,{...d,variant:"bundled"});
 assert.throws(()=>recordReceiptIdentity(seen,r,d),/Reused/);
 assert.throws(()=>recordReceiptIdentity(seen,r,{...d,trial:1,variant:"seeded"}),/Reused/);
 assert.throws(()=>recordReceiptIdentity(seen,r,{...d,protocol:"manifest",variant:"seeded"}),/Reused/);
 assert.throws(()=>recordReceiptIdentity(seen,{...r,feeLamports:5000},{...d,variant:"seeded"}),/Reused/);
});
