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
  const indexedCU=sum(row.hybrid),manifestCU=sum(row.manifest);
  const manifestCeiling=Math.floor(manifestCU*9/10);
  const manifestPass=indexedCU<=manifestCeiling;
  const m86Pass=spec.baseline===null?null:indexedCU<=spec.baseline;
  return {scope:"trial-zero regression screen; not acceptance",workload:row.name,
    hybridCommit:report.hybridCommit,manifestCommit:report.manifestCommit,
    indexedCU,manifestCU,manifestCeiling,m86Ceiling:spec.baseline,
    manifestPass,m86Pass,screenPass:manifestPass&&m86Pass===true,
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
