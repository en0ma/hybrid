// Trial-zero regression screen only. Not the 20-trial acceptance gate.
import {readFile} from "node:fs/promises";
import {pathToFileURL} from "node:url";
import {MANIFEST_PIN,validateFullFillPair,validateTwoMarketPair,validatePartialPair,validateStressPair,summarizeReceipts} from "./m84-metrics.mjs";
// Historical M86 measurements are provisional ceilings, not matched samples.
// Full-fill figures are two-trial medians; partial/stress are trial-zero.
const cases={
  "one-maker-one-level-full-fill":{baseline:11170,validate:validateFullFillPair},
  "eight-maker-fanout-full-fill":{baseline:46642,validate:validateFullFillPair},
  "two-market-inventory":{baseline:null,validate:validateTwoMarketPair},
  "partial-fill-cancel-replace-retry":{baseline:12297,validate:validatePartialPair},
  "adverse-price-collateral-stress":{baseline:24596,validate:validateStressPair}
};
export function screenIndexedPair(report){
  if(report?.kind!=="indexed-full-fill-paired-diagnostic"||report.complete!==true||
     report.manifestCommit!==MANIFEST_PIN||report.fixtureTrial!==0||
     report.cases?.length!==1)throw Error("Expected one complete pinned indexed trial-zero diagnostic");
  const row=report.cases[0],spec=cases[row.name];
  if(!spec)throw Error("Unknown indexed workload");
  spec.validate(row);
  function sum(side){
    const markets=side.markets??[side];
    return markets.reduce((n,m)=>{
      const metrics=summarizeReceipts(m.receipts);
      if(metrics.settlementComputeUnits!==m.metrics?.settlementComputeUnits)
        throw Error("Receipt summary mismatch");
      return n+metrics.settlementComputeUnits;
    },0);
  }
  // Report independent objectives so one losing compute benchmark does
  // not conceal a storage or fee improvement. Each is diagnostic only
  // until its own matched scope, regression checks and review are complete.
  function resources(side){
    const markets=side.markets??[side];
    const totals={restingBytes:0,restingLamports:0,finalBytes:0,finalLamports:0,
      settlementFees:0,settlementWireBytes:0,settlementMaxPacket:0};
    for(const market of markets){
      const before=market.preTradeFootprint??market.states?.before?.footprint;
      const after=market.footprint??market.states?.final?.footprint;
      for(const f of [before,after]){
        if(!Number.isSafeInteger(f?.bytes)||f.bytes<=0||
           !Number.isSafeInteger(f?.lamports)||f.lamports<=0||
           !Array.isArray(f.accounts)||new Set(f.accounts.map(a=>a.address)).size!==f.accounts.length||
           f.accounts.reduce((n,a)=>n+a.bytes,0)!==f.bytes||
           f.accounts.reduce((n,a)=>n+a.lamports,0)!==f.lamports)
          throw Error("Invalid paired footprint");
      }
      const m=summarizeReceipts(market.receipts);
      totals.restingBytes+=before.bytes;totals.restingLamports+=before.lamports;
      totals.finalBytes+=after.bytes;totals.finalLamports+=after.lamports;
      totals.settlementFees+=m.settlementFeeLamports;
      totals.settlementWireBytes+=m.settlementPacketBytesTotal;
      totals.settlementMaxPacket=Math.max(totals.settlementMaxPacket,m.settlementPacketBytesMax);
    }
    return totals;
  }
  const h=resources(row.hybrid),m=resources(row.manifest);
  const independentMetrics=Object.fromEntries(Object.keys(h).map(key=>[key,{
    indexed:h[key],manifest:m[key],outcome:h[key]<m[key]?"win":h[key]===m[key]?"tie":"loss"
  }]));
  const indexedCU=sum(row.hybrid),manifestCU=sum(row.manifest);
  const manifestCeiling=Math.floor(manifestCU*9/10);
  const manifestPass=indexedCU<=manifestCeiling;
  const m86Pass=spec.baseline===null?null:indexedCU<=spec.baseline;
  return {scope:"trial-zero regression screen; not acceptance",workload:row.name,
    hybridCommit:report.hybridCommit,manifestCommit:report.manifestCommit,
    indexedCU,manifestCU,manifestCeiling,m86Ceiling:spec.baseline,
    independentMetrics,manifestPass,m86Pass,screenPass:manifestPass&&m86Pass===true,
    acceptance:false,blockers:[
      ...(manifestPass?[]:["Manifest settlement CU target missed"]),
      ...(m86Pass===null?["Comparable M86 two-market baseline not yet pinned"]:m86Pass?[]:["M86 settlement CU regression"]),
      "20 independent paired trials and p95 non-regression required",
      "Fully measured signed lifecycle, fee, rent, packet and security acceptance required"
    ]};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  const verdict=screenIndexedPair(JSON.parse(await readFile(process.argv[2],"utf8")));
  console.log(JSON.stringify(verdict,null,2));
  if(!verdict.screenPass)process.exitCode=1;
}
