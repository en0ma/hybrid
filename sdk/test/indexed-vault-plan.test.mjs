import test from "node:test";
import assert from "node:assert/strict";
import * as web3 from "@solana/web3.js";
import {planIndexedVaultProvisioning} from "../src/indexed-vault-plan.mjs";
const k=()=>web3.Keypair.generate().publicKey;
test("signed seeded vault plan is deterministic, distinct and payer-only",async()=>{
 const args={payer:k(),market:k(),baseMint:k(),quoteMint:k(),vaultAuthority:k(),tokenProgram:new web3.PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"),rentLamports:2039280};
 const a=await planIndexedVaultProvisioning(web3,args),b=await planIndexedVaultProvisioning(web3,args);
 assert.equal(a.baseVault.toBase58(),b.baseVault.toBase58());
 assert.notEqual(a.baseVault.toBase58(),a.quoteVault.toBase58());
 for(const v of a.vaults){
  assert.ok(v.seed.length<=32);
  assert.equal(v.instructions[1].data[0],18);
  assert.deepEqual(v.instructions[1].data.subarray(1),Buffer.from(args.vaultAuthority.toBytes()));
  const msg=new web3.TransactionMessage({payerKey:args.payer,recentBlockhash:k().toBase58(),instructions:v.instructions}).compileToV0Message();
  assert.equal(msg.header.numRequiredSignatures,1);
 }
 await assert.rejects(planIndexedVaultProvisioning(web3,{...args,quoteMint:args.baseMint}));
 await assert.rejects(planIndexedVaultProvisioning(web3,{...args,tokenProgram:k()}));
});
