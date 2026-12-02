// Pure instruction planning for the signed M86 setup diagnostic.
// No RPC, signing, funding, deployment or submission occurs here.
import {PublicKey,SystemProgram,TransactionInstruction} from "@solana/web3.js";
import {PROGRAM_ID,TOKEN_PROGRAM_ID} from "./abi.js";
import {initActiveMarket} from "../../sdk/src/instructions.mjs";

const PROGRAM=new PublicKey(PROGRAM_ID),TOKEN=new PublicKey(TOKEN_PROGRAM_ID);
const NATIVE=new PublicKey("So11111111111111111111111111111111111111112");
export const MARKET_BYTES=128,VAULT_BYTES=165,RESERVE_BYTES=144;
const index=Buffer.alloc(4);
function rent(value,name){
 if(!Number.isSafeInteger(value)||value<=0)throw new RangeError("Invalid "+name+" rent");
 return value;
}
function distinct(keys){
 if(new Set(keys.map(key=>key.toBase58())).size!==keys.length)throw Error("Aliased setup account");
}
function create(payer,target,space,lamports,programId){
 return SystemProgram.createAccount({fromPubkey:payer,newAccountPubkey:target,space,lamports,programId});
}
function initializeVault(vault,mint,authority){
 // Classic SPL Token InitializeAccount3 (18 | owner pubkey). No rent
 // sysvar meta, no mint or authority signature. Allocation and token
 // initialization MUST be in the same transaction to avoid a race.
 return new TransactionInstruction({
  programId:TOKEN,
  keys:[{pubkey:vault,isWritable:true,isSigner:false},{pubkey:mint,isWritable:false,isSigner:false}],
  data:Buffer.concat([Buffer.from([18]),authority.toBuffer()]),
 });
}
export function planSignedActiveSetup({
 payer,market,baseMint,quoteMint,baseVault,quoteVault,marketRent,vaultRent,
 baseDecimals=6,quoteDecimals=6,genesis,
}){
 if(!(genesis instanceof PublicKey)||genesis.equals(PublicKey.default))throw Error("Invalid reserve genesis domain");
 const keys=[payer,market,baseMint,quoteMint,baseVault,quoteVault];
 if(!keys.every(key=>key instanceof PublicKey))throw TypeError("Expected setup public keys");
 if(baseMint.equals(NATIVE)||quoteMint.equals(NATIVE))throw Error("Native mint unsupported");
 const derive=(name,...parts)=>PublicKey.findProgramAddressSync(
  [Buffer.from(name),market.toBuffer(),...parts],PROGRAM)[0];
 const custody=derive("custody"),vaultAuthority=derive("vault-authority"),reserve=derive("lazy-reserve");
 const askPage=derive("ask-page",index),askOwnerPage=derive("ask-owner-page",index);
 const bidPage=derive("bid-page",index),bidOwnerPage=derive("bid-owner-page",index);
 distinct([...keys,custody,vaultAuthority,reserve,askPage,askOwnerPage,bidPage,bidOwnerPage,
  PROGRAM,TOKEN,SystemProgram.programId]);
 const marketLamports=rent(marketRent,"market"),vaultLamports=rent(vaultRent,"vault");
 const accounts={market,custody,reserve,payer,baseMint,quoteMint,baseVault,quoteVault,
  systemProgram:SystemProgram.programId,tokenProgram:TOKEN,askPage,askOwnerPage,bidPage,bidOwnerPage};
 const groups=[
  {stage:"create-base-vault",signers:[payer,baseVault],instructions:[
   create(payer,baseVault,VAULT_BYTES,vaultLamports,TOKEN),initializeVault(baseVault,baseMint,vaultAuthority)]},
  {stage:"create-quote-vault",signers:[payer,quoteVault],instructions:[
   create(payer,quoteVault,VAULT_BYTES,vaultLamports,TOKEN),initializeVault(quoteVault,quoteMint,vaultAuthority)]},
  {stage:"create-market",signers:[payer,market],instructions:[
   create(payer,market,MARKET_BYTES,marketLamports,PROGRAM),
   new TransactionInstruction(initActiveMarket(PROGRAM,accounts,{baseDecimals,quoteDecimals}))]},
  // Separate instruction/transaction: opcode 39 rejects a writable market
  // or custody account, and v0 privileges are merged across instructions.
  {stage:"initialize-reserve",signers:[payer,market],instructions:[
   new TransactionInstruction({programId:PROGRAM,keys:[
    {pubkey:market,isSigner:true,isWritable:false},
    {pubkey:custody,isSigner:false,isWritable:false},
    {pubkey:reserve,isSigner:false,isWritable:true},
    {pubkey:payer,isSigner:true,isWritable:true},
    {pubkey:SystemProgram.programId,isSigner:false,isWritable:false},
   ],data:Buffer.concat([Buffer.from([39]),genesis.toBuffer()])})]},
 ];
 return {accounts,vaultAuthority,groups};
}
