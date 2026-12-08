import {summarizeReceipts} from "./m84-metrics.mjs";
const validInt=n=>Number.isSafeInteger(n)&&n>=0;
export function validateBatchFullFillPair(pair,batchSize=3){
 if(![3,6].includes(batchSize))throw Error("Unsupported batch size");
 const {makers,hybrid,manifest,orderBaseAtoms,initialMakerBaseAtoms}=pair;
 const price=pair.priceAtoms??"1";
 if(!["1","2"].includes(price))throw Error("Unexpected paired price");
 if(![1,8].includes(makers)||orderBaseAtoms!=="100"||initialMakerBaseAtoms!=="1000000000")
  throw Error("Unexpected paired fixture");
 const fill=BigInt(makers)*BigInt(orderBaseAtoms),gross=fill*BigInt(price);
 for(const v of [hybrid,manifest]){
  if(v?.verified!==true||v.grossBaseAtoms!==String(fill)||v.grossQuoteAtoms!==String(gross)||
    v.payouts?.length!==makers||v.payouts.some(x=>x!==String(BigInt(orderBaseAtoms)*BigInt(price)))||
    v.inventoryUtilization?.numerator!==String(fill)||
    v.inventoryUtilization?.denominator!==String(BigInt(makers)*BigInt(initialMakerBaseAtoms))||
    !validInt(v.footprint?.bytes)||v.footprint.bytes===0||
    !validInt(v.footprint?.lamports)||v.footprint.lamports===0)
   throw Error("Unmatched gross fill, payout, inventory or footprint evidence");
  const payouts=v.receipts.filter(x=>x.stage==="payout");
  if(v===manifest){if(payouts.length!==makers)throw Error("Missing Manifest payout");}
  else{
   if(v.layout!==6||v.batchSize!==batchSize||payouts.length!==Math.ceil(makers/batchSize))throw Error("Missing batch payout");
   let next=0;
   for(const p of payouts){
    const n=Math.min(batchSize,makers-next),d=Buffer.from(p.batchDataHex??"","hex");
    if(p.opcode!==59||p.signerCount!==n||p.instructionMetas!==5+2*n||(d.length!==2+19*n&&d.length!==11+10*n)||d[0]!==59||d[1]!==n)throw Error("Invalid batch receipt shape");
    for(let i=0;i<n;i++){const compact=d.length===11+10*n,o=compact?2:2+19*i,r=compact?11+10*i:o+9;if(d[o]!==1||d.readBigUInt64LE(o+1)!==1n||d.readUInt16LE(r)!==next++||d.readBigUInt64LE(r+2)!==1n)throw Error("Invalid batch claim roster");}
   }
   const names=makers===1?"replay":"missing-signer,destination-alias,late-generation,late-frozen,oversized-count,replay";
   if(v.batchRejections?.map(r=>r.name).join(",")!==names||v.batchRejections.some(r=>r.opcode!==59||!validInt(r.computeUnits)||r.computeUnits===0||!/^[a-f0-9]{64}$/.test(r.rollbackSha256)||r.lateCpi!==(r.name==="late-frozen")||r.successfulCpisBeforeFailure!==(r.name==="late-frozen"?Math.min(batchSize,makers)-1:0)))throw Error("Missing batch rejection evidence");
  }
  const summary=summarizeReceipts(v.receipts);
  if(JSON.stringify(summary)!==JSON.stringify(v.metrics))throw Error("Receipt metric aggregate mismatch");
 }
 if(hybrid.protocolFeeQuoteAtoms!==String(gross/100n)||manifest.protocolFeeQuoteAtoms!=="0")
  throw Error("Unaccounted protocol fee difference");
 if(new Set([...hybrid.receipts,...manifest.receipts].map(x=>x.signature)).size!==hybrid.receipts.length+manifest.receipts.length)
  throw Error("Cross-protocol receipt reuse");
 return true;
}
