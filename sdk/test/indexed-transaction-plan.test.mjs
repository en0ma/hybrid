import test from "node:test";
import assert from "node:assert/strict";
import * as web3 from "@solana/web3.js";
import {planIndexedMakerSetup,groupIndexedMakerSetups,compileIndexedTransaction} from "../src/indexed-transaction-plan.mjs";
const key=()=>web3.Keypair.generate().publicKey;
const program=key(),market=key(),sponsor=key(),payer=sponsor;
const shared={market,sponsor,systemProgram:web3.SystemProgram.programId,baseMint:key(),quoteMint:key(),baseVault:key(),quoteVault:key(),vaultAuthority:key(),tokenProgram:key()};
const args={index:0,generation:1n,growthCap:1000000n,asset:0,amount:100n,side:"ask",baseQty:100n,priceX64:1n<<64n,sqrtPriceX64:1n<<64n};
const a={...shared,maker:key(),external:key()},b={...shared,maker:key(),external:key()};
const first=planIndexedMakerSetup(program,a,args),second=planIndexedMakerSetup(program,b,{...args,index:1});
test("grouped maker bundles preserve exact signer identities and packet limit",()=>{
  const grouped=groupIndexedMakerSetups([first,second]);
  assert.deepEqual(grouped.instructions.map(ix=>ix.data[0]),[12,13,6,12,13,6]);
  const opts={payer,recentBlockhash:key().toBase58(),instructions:grouped.instructions,requiredSigners:grouped.requiredSigners};
  const result=compileIndexedTransaction(web3,opts);
  assert.equal(result.requiredSigners.length,3);
  assert.equal(result.wireBytes,result.transaction.serialize().length);
  assert.ok(result.wireBytes<=1232);
  assert.throws(()=>compileIndexedTransaction(web3,{...opts,requiredSigners:[a.maker,key()]}),/signer identities/);
  assert.throws(()=>groupIndexedMakerSetups([first,first]),/Duplicate maker/);
  assert.throws(()=>groupIndexedMakerSetups([first,planIndexedMakerSetup(program,{...b,market:key()},args)]),/Mixed market/);
  assert.throws(()=>planIndexedMakerSetup(program,a,{...args,asset:1}),/Collateral side/);
});
test("oversize packets fail closed rather than dropping maker signatures",()=>{
  const ix={programId:program,keys:[{pubkey:a.maker,isSigner:true,isWritable:false}],data:Buffer.alloc(1232)};
  assert.throws(()=>compileIndexedTransaction(web3,{payer,recentBlockhash:key().toBase58(),instructions:[ix],requiredSigners:[a.maker]}));
});
