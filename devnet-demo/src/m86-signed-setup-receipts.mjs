// Signed M86 setup receipt verification, independent of the seeded M84 run.
// Caller must obtain receipts from finalized RPC and retain exact submitted wire.
import {ComputeBudgetProgram,TransactionMessage} from "@solana/web3.js";
import bs58 from "bs58";
import {planSignedActiveSetup} from "./m86-signed-setup.mjs";
import {auditExecutedReceipt} from "./m84-metrics.mjs";

export function auditSignedSetup(args,evidence){
 const plan=planSignedActiveSetup(args);
 if(!Array.isArray(evidence)||evidence.length!==plan.groups.length)
  throw Error("Require all four signed setup receipts");
 const seen=new Set();
 let lastSlot=0;
 const receipts=plan.groups.map((group,i)=>{
  const {stage,receipt,wire,signature}=evidence[i]??{};
  if(stage!==group.stage||typeof signature!=="string"||seen.has(signature))
   throw Error("Missing, duplicate or unordered setup receipt");
  const actual=receipt?.transaction?.message;
  if(!actual||typeof actual.recentBlockhash!=="string")
   throw Error("Missing setup message");
  // Recompile the entire expected message from trusted setup inputs, not
  // from an instruction list supplied by the evidence. Reject extra work,
  // mutated rent, mint, signer, compute budget, program or account order.
  const expected=new TransactionMessage({payerKey:args.payer,
   recentBlockhash:actual.recentBlockhash,
   instructions:[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...group.instructions]}).compileToV0Message();
  if(!Buffer.from(expected.serialize()).equals(Buffer.from(actual.serialize())))
   throw Error("Setup receipt message differs from canonical plan");
  if(actual.header.numRequiredSignatures!==group.signers.length||
   receipt.transaction.signatures?.length!==group.signers.length||
   !group.signers.every(key=>actual.staticAccountKeys.slice(0,group.signers.length).some(k=>k.equals(key))))
   throw Error("Wrong setup signers");
  const target=group.instructions.at(-1);
  const account=i===0?args.baseVault:i===1?args.quoteVault:args.market;
  // Existing exact-wire auditor accepts any target program/account pair.
  // For vaults the target is SPL Token + the vault, not Hybrid + market.
  const proof=auditExecutedReceipt(receipt,{signature,wire,programId:target.programId,market:account,bs58});
  if(proof.slot<lastSlot)throw Error("Setup receipts out of slot order");
  lastSlot=proof.slot;seen.add(signature);
  return {stage,programId:target.programId.toBase58(),target:account.toBase58(),...proof};
 });
 const sum=key=>receipts.reduce((n,r)=>n+r[key],0);
 const metrics={transactionCount:receipts.length,computeUnits:sum("computeUnits"),
  packetBytesTotal:sum("packetBytes"),packetBytesMax:Math.max(...receipts.map(r=>r.packetBytes)),
  feeLamports:sum("feeLamports")};
 if(!Object.values(metrics).every(Number.isSafeInteger))throw Error("Setup metrics overflow");
 return {receipts,metrics};
}
