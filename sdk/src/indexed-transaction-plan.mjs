// Explicit opt-in indexed transaction planning. No signing, RPC or submission.
import {indexedRegisterSeat,indexedTransferCollateral,indexedPlaceOrder} from "./indexed-instructions.mjs";

const key = k => {
  if (typeof k?.toBase58 !== "function") throw new TypeError("Expected Solana public key");
  return k.toBase58();
};
const fail=(ok,message)=>{if(!ok)throw new Error(message);};

/** Build a complete ordered register/deposit/place bundle for one new maker. */
export function planIndexedMakerSetup(programId, accounts, args) {
  const {index,generation,growthCap,asset,amount,side,baseQty,priceX64,sqrtPriceX64}=args;
  fail((side==="ask"&&asset===0)||(side==="bid"&&asset===1),"Collateral side mismatch");
  fail(BigInt(amount)>0n&&BigInt(baseQty)>0n&&BigInt(generation)===1n,"Invalid new maker setup");
  return {maker:accounts.maker,sponsor:accounts.sponsor,instructions:[
    indexedRegisterSeat(programId,accounts,{index,growthCap}),
    indexedTransferCollateral(programId,accounts,{index,generation,direction:"deposit",asset,amount}),
    indexedPlaceOrder(programId,accounts,{index,generation,growthCap,side,baseQty,priceX64,sqrtPriceX64}),
  ]};
}

/** Group at most four already-built independent maker bundles with a common sponsor.
 * Caller must use the explicit expected signer roster when compiling the packet.
 */
export function groupIndexedMakerSetups(bundles) {
  fail(Array.isArray(bundles)&&bundles.length>=1&&bundles.length<=4,"One to four maker setups required");
  const sponsor=bundles[0].sponsor;
  const owners=bundles.map(b=>key(b.maker));
  fail(new Set(owners).size===owners.length,"Duplicate maker");
  for(const b of bundles){
    fail(key(b.sponsor)===key(sponsor)&&Array.isArray(b.instructions)&&b.instructions.length===3,"Invalid maker bundle");
    fail(b.instructions[0].data[0]===12&&b.instructions[1].data[0]===13&&[6,8].includes(b.instructions[2].data[0]),"Invalid maker bundle sequence");
    fail(b.instructions.every(ix=>key(ix.keys[1].pubkey)===key(b.maker)&&ix.keys[1].isSigner),"Maker signature missing");
  }
  const first=bundles[0].instructions[0];
  fail(bundles.every(b=>b.instructions.every(ix=>key(ix.programId)===key(first.programId)&&key(ix.keys[0].pubkey)===key(first.keys[0].pubkey))),"Mixed market or program");
  return {instructions:bundles.flatMap(b=>b.instructions),requiredSigners:[...new Map([sponsor,...bundles.map(b=>b.maker)].map(k=>[key(k),k])).values()]};
}

/** Compile a v0 packet with exact expected signer identities and the Solana wire limit.
 * Lookup tables must have been authenticated and finalized by the caller.
 * Returns an unsigned transaction; every required signer must still sign.
 */
export function compileIndexedTransaction(web3,{payer,recentBlockhash,instructions,requiredSigners,lookupTables=[]}) {
  fail(Array.isArray(instructions)&&instructions.length>0&&Array.isArray(requiredSigners)&&Array.isArray(lookupTables),"Invalid transaction inputs");
  const expected=new Set([key(payer),...requiredSigners.map(key)]);
  const message=new web3.TransactionMessage({payerKey:payer,recentBlockhash,instructions}).compileToV0Message(lookupTables);
  const actual=message.staticAccountKeys.slice(0,message.header.numRequiredSignatures).map(key);
  fail(actual.length===expected.size&&actual.every(k=>expected.has(k)),"Unexpected signer identities");
  const transaction=new web3.VersionedTransaction(message);
  const wireBytes=transaction.serialize().length;
  fail(wireBytes<=1232,"Indexed packet exceeds Solana limit");
  return {transaction,wireBytes,requiredSigners:message.staticAccountKeys.slice(0,message.header.numRequiredSignatures)};
}
