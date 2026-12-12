// Independent trial-zero resource observations, never a release gate.
import {readFile} from "node:fs/promises";
import {pathToFileURL} from "node:url";
import {MANIFEST_PIN,validateFullFillPair,validateTwoMarketPair,validatePartialPair,validateStressPair,summarizeReceipts} from "./m84-metrics.mjs";
const cases={"one-maker-one-level-full-fill":validateFullFillPair,"eight-maker-fanout-full-fill":validateFullFillPair,"two-market-inventory":validateTwoMarketPair,"partial-fill-cancel-replace-retry":validatePartialPair,"adverse-price-collateral-stress":validateStressPair};
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const valid=n=>Number.isSafeInteger(n)&&n>=0;
function footprint(f){
 fail(valid(f?.slot)&&f.slot>0&&valid(f.bytes)&&f.bytes>0&&valid(f.lamports)&&f.lamports>0&&Array.isArray(f.accounts)&&f.accounts.length>0,"Invalid footprint");
 fail(new Set(f.accounts.map(a=>a.address)).size===f.accounts.length&&f.accounts.every(a=>typeof a.address==="string"&&valid(a.bytes)&&valid(a.lamports))&&f.accounts.reduce((n,a)=>n+a.bytes,0)===f.bytes&&f.accounts.reduce((n,a)=>n+a.lamports,0)===f.lamports,"Footprint mismatch");
 return f;
}
export function summarizeIndexedResources(report){
 const batched=report?.kind==="indexed-batched-resource-diagnostic";
 fail((batched||report?.kind==="indexed-full-fill-paired-diagnostic")&&report.complete===true&&report.manifestCommit===MANIFEST_PIN&&report.fixtureTrial===0&&report.cases?.length===1,"Invalid pinned diagnostic");
 const row=report.cases[0];fail(Object.hasOwn(cases,row.name),"Unknown workload");if(batched){fail(row.makers===8&&row.name==="eight-maker-fanout-full-fill","Unexpected batch workload");validateFullFillPair(row,{indexedBatch:true});}else cases[row.name](row);
 const signatures=new Set();
 function side(v,indexed){
  const totals={restingBytes:0,restingRent:0,finalBytes:0,finalRent:0,settlementCU:0,settlementFees:0,settlementWire:0,settlementMaxPacket:0,lifecycleCU:0,lifecycleFees:0,lifecycleWire:0,lifecycleMaxPacket:0,lifecycleTransactions:0,failedCU:0,failedFees:0,failedWire:0,lookupBytes:0,lookupRent:0,allAllocatedFinalBytes:0,allAllocatedFinalRent:0};
  for(const m of v.markets??[v]){
   const before=footprint(m.preTradeFootprint??m.states?.before?.footprint),after=footprint(m.footprint??m.states?.final?.footprint);
   const setup=m.vaultSetupReceipts??[];
   fail(indexed?setup.length===(batched?1:2)&&setup.every(r=>r.stage==="initialize"&&r.opcode===18):setup.length===0,"Signed vault evidence missing or unexpected");
   const lookup=m.lookupSetupReceipts??[];
   if(batched&&indexed){
    fail(lookup.length===1&&JSON.stringify(lookup[0].opcodes)===JSON.stringify([0,2])&&JSON.stringify(setup[0].opcodes)===JSON.stringify([18,18])&&valid(m.lookupFootprint?.bytes)&&m.lookupFootprint.bytes>0&&valid(m.lookupFootprint.lamports)&&m.lookupFootprint.lamports>0,"Missing signed ALT evidence");
    const grouped=m.receipts.filter(r=>r.stage==="maker-setup");
    fail(grouped.length===2&&grouped.every((r,i)=>JSON.stringify(r.opcodes)===JSON.stringify([12,13,6,12,13,6,12,13,6,12,13,6])&&r.signerKeys?.length===5&&row.makerOwners.slice(i*4,i*4+4).every(o=>r.signerKeys.includes(o))),"Missing grouped maker signatures");
    totals.lookupBytes+=m.lookupFootprint.bytes;totals.lookupRent+=m.lookupFootprint.lamports;
   }else{
    fail(lookup.length===0&&!m.lookupFootprint,"Unexpected ALT evidence");
    if(batched){const grouped=m.receipts.filter(r=>r.stage==="maker-setup");fail(grouped.length===8&&grouped.every((r,i)=>JSON.stringify(r.opcodes)===JSON.stringify([1,2,6])&&r.signerKeys?.length===1&&r.signerKeys[0]===row.makerOwners[i]),"Missing Manifest grouped maker proof");}
   }
   const metrics=summarizeReceipts(m.receipts);
   fail(JSON.stringify(metrics)===JSON.stringify(m.metrics),"Receipt aggregate mismatch");
   const all=[...setup,...lookup,...m.receipts];
   for(const r of [...all,...(m.rejectedWithdrawal?[m.rejectedWithdrawal]:[])]){
    fail(typeof r.signature==="string"&&!signatures.has(r.signature)&&valid(r.slot)&&r.slot>0&&valid(r.computeUnits)&&r.computeUnits>0&&valid(r.feeLamports)&&valid(r.packetBytes)&&r.packetBytes>0&&r.packetBytes<=1232,"Invalid or duplicate receipt");
    signatures.add(r.signature);
   }
   totals.restingBytes+=before.bytes;totals.restingRent+=before.lamports;totals.finalBytes+=after.bytes;totals.finalRent+=after.lamports;
   totals.settlementCU+=metrics.settlementComputeUnits;totals.settlementFees+=metrics.settlementFeeLamports;totals.settlementWire+=metrics.settlementPacketBytesTotal;totals.settlementMaxPacket=Math.max(totals.settlementMaxPacket,metrics.settlementPacketBytesMax);
   for(const r of all){totals.lifecycleCU+=r.computeUnits;totals.lifecycleFees+=r.feeLamports;totals.lifecycleWire+=r.packetBytes;totals.lifecycleMaxPacket=Math.max(totals.lifecycleMaxPacket,r.packetBytes);totals.lifecycleTransactions++;}
   if(m.rejectedWithdrawal){totals.failedCU+=m.rejectedWithdrawal.computeUnits;totals.failedFees+=m.rejectedWithdrawal.feeLamports;totals.failedWire+=m.rejectedWithdrawal.packetBytes;}
  }
  totals.allAllocatedFinalBytes=totals.finalBytes+totals.lookupBytes;totals.allAllocatedFinalRent=totals.finalRent+totals.lookupRent;
  return totals;
 }
 const h=side(row.hybrid,true),m=side(row.manifest,false);
 return {scope:batched?"trial zero; signed setup; Hybrid group4 and batch6+2 using finalized ALT; Manifest bundled per-maker setup and individual payouts; ALT cost included; seeded mints and user token accounts; not release acceptance":"trial zero; signed protocol setup and individual payout; seeded mints and user token accounts; no ALT; not release acceptance",workload:row.name,hybridCommit:report.hybridCommit,manifestCommit:report.manifestCommit,hybridBuild:report.hybridBuild,manifestBuild:report.manifestBuild,metrics:Object.fromEntries(Object.keys(h).map(k=>[k,{hybrid:h[k],manifest:m[k],outcome:h[k]<m[k]?"win":h[k]===m[k]?"tie":"loss"}])),acceptance:false};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href)console.log(JSON.stringify(summarizeIndexedResources(JSON.parse(await readFile(process.argv[2],"utf8"))),null,2));
