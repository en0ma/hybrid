import test from "node:test";
import assert from "node:assert/strict";
import {Keypair,PublicKey,SystemInstruction,SystemProgram,ComputeBudgetProgram,TransactionMessage,VersionedTransaction} from "@solana/web3.js";
import {PROGRAM_ID,TOKEN_PROGRAM_ID} from "./abi.js";
import {planSignedActiveSetup,MARKET_BYTES,VAULT_BYTES} from "./m86-signed-setup.mjs";

function fixture(){
 const roles=["payer","market","baseMint","quoteMint","baseVault","quoteVault"];
 const signers=Object.fromEntries(roles.map(role=>[role,Keypair.generate()]));
 return {signers,args:{...Object.fromEntries(roles.map(role=>[role,signers[role].publicKey])),
  marketRent:1000000,vaultRent:2000000,genesis:Keypair.generate().publicKey}};
}
test("signed setup groups allocate and initialize both classic vaults and canonical market",()=>{
 const {args,signers}=fixture(),plan=planSignedActiveSetup(args);
 const H=new PublicKey(PROGRAM_ID),T=new PublicKey(TOKEN_PROGRAM_ID);
 const pda=(seed,index)=>PublicKey.findProgramAddressSync(
  [Buffer.from(seed),args.market.toBuffer(),...(index?[Buffer.alloc(4)]:[])],H)[0];
 assert.ok(plan.vaultAuthority.equals(pda("vault-authority")));
 for(const [role,seed,hasIndex] of [["custody","custody",false],["reserve","lazy-reserve",false],["askPage","ask-page",true],
  ["askOwnerPage","ask-owner-page",true],["bidPage","bid-page",true],["bidOwnerPage","bid-owner-page",true]]){
  assert.ok(plan.accounts[role].equals(pda(seed,hasIndex)));
 }
 assert.deepEqual(plan.groups.map(g=>g.stage),["create-base-vault","create-quote-vault","create-market","initialize-reserve"]);
 for(const [i,g] of plan.groups.slice(0,3).entries()){
  const role=["baseVault","quoteVault","market"][i],target=args[role],isMarket=i===2;
  assert.equal(g.instructions.length,2);
  assert.deepEqual(g.signers.map(k=>k.toBase58()),[args.payer,target].map(k=>k.toBase58()));
  const [allocate,init]=g.instructions;
  assert.ok(allocate.programId.equals(SystemProgram.programId));
  const decoded=SystemInstruction.decodeCreateAccount(allocate);
  assert.ok(decoded.fromPubkey.equals(args.payer)&&decoded.newAccountPubkey.equals(target));
  assert.equal(decoded.space,isMarket?MARKET_BYTES:VAULT_BYTES);
  assert.equal(decoded.lamports,isMarket?args.marketRent:args.vaultRent);
  assert.ok(decoded.programId.equals(isMarket?H:T));
  if(isMarket){
   assert.ok(init.programId.equals(H));
   assert.deepEqual([...init.data],[47,6,6]);
   assert.equal(init.keys.length,13);
   assert.ok(init.keys[0].pubkey.equals(args.market)&&init.keys[0].isSigner);
  }else{
   assert.ok(init.programId.equals(T));
   assert.deepEqual(init.data,Buffer.concat([Buffer.from([18]),plan.vaultAuthority.toBuffer()]));
   assert.equal(init.keys.length,2);
   assert.ok(init.keys[0].pubkey.equals(target)&&init.keys[0].isWritable&&!init.keys[0].isSigner);
   assert.ok(init.keys[1].pubkey.equals(args[i===0?"baseMint":"quoteMint"]));
  }
  // Exercise actual v0 signing and packet limits without a network.
  const message=new TransactionMessage({payerKey:args.payer,
   recentBlockhash:PublicKey.default.toBase58(),
   instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...g.instructions]}).compileToV0Message();
  const tx=new VersionedTransaction(message);
  tx.sign([signers.payer,signers[role]]);
  assert.equal(message.header.numRequiredSignatures,2);
  assert.ok(tx.signatures.every(sig=>sig.some(byte=>byte!==0)));
  assert.ok(tx.serialize().length<=1232);
 }
 const g=plan.groups[3],ix=g.instructions[0];
 assert.equal(g.instructions.length,1);
 assert.ok(ix.programId.equals(H));
 assert.deepEqual(ix.data,Buffer.concat([Buffer.from([39]),args.genesis.toBuffer()]));
 assert.deepEqual(ix.keys.map(k=>k.pubkey.toBase58()),
  [args.market,plan.accounts.custody,plan.accounts.reserve,args.payer,SystemProgram.programId].map(k=>k.toBase58()));
 assert.deepEqual(ix.keys.map(k=>k.isSigner),[true,false,false,true,false]);
 assert.deepEqual(ix.keys.map(k=>k.isWritable),[false,false,true,true,false]);
 const message=new TransactionMessage({payerKey:args.payer,recentBlockhash:PublicKey.default.toBase58(),
  instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),ix]}).compileToV0Message();
 const tx=new VersionedTransaction(message);
 tx.sign([signers.payer,signers.market]);
 assert.equal(message.header.numRequiredSignatures,2);
 assert.ok(!message.isAccountWritable(message.staticAccountKeys.findIndex(k=>k.equals(args.market))));
 assert.ok(!message.isAccountWritable(message.staticAccountKeys.findIndex(k=>k.equals(plan.accounts.custody))));
 assert.ok(tx.serialize().length<=1232);
});

test("signed setup rejects aliases, native mints, missing keys and invalid rents",()=>{
 const {args}=fixture();
 for(const patch of [{baseVault:args.quoteVault},{baseMint:args.quoteMint},{market:args.payer},
  {baseMint:new PublicKey("So11111111111111111111111111111111111111112")},
  {quoteVault:undefined},{marketRent:0},{vaultRent:1.5},{vaultRent:Number.MAX_SAFE_INTEGER+1},
  {quoteDecimals:256},{genesis:undefined},{genesis:PublicKey.default}]){
  assert.throws(()=>planSignedActiveSetup({...args,...patch}));
 }
});
