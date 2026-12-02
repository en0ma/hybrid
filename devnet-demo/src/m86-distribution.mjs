// Offline evidence aggregation only; not an authorization or a deployment.
import {summarizePairedReport,MANIFEST_PIN} from "./m84-metrics.mjs";
const CASES=[1,8,2,4,5],TRIALS=20;
const require=(ok,msg)=>{if(!ok)throw Error(msg);};
const positive=n=>Number.isSafeInteger(n)&&n>0;
const natural=n=>Number.isSafeInteger(n)&&n>=0;
const sum=(xs,k)=>{const n=xs.reduce((a,x)=>{require(natural(x[k]),"Invalid receipt "+k);return a+x[k];},0);
 require(natural(n),"Unsafe metric total");return n;};
export function distribution(values){
 require(Array.isArray(values)&&values.length===TRIALS&&values.every(x=>Number.isFinite(x)&&x>=0),"Require twenty finite nonnegative observations");
 const a=[...values].sort((x,y)=>x-y);
 return {min:a[0],median:(a[9]+a[10])/2,p95:a[18],max:a[19],
  medianOrderStatisticInterval:[a[5],a[14]]};
}
const METRICS=["settlementCU","successfulLifecycleCU","incurredCU","incurredPacketBytes","incurredFeeLamports","finalLamports","failedCU"];
export function compareTrialMetrics(pairs){
 require(Array.isArray(pairs)&&pairs.length===TRIALS,"Require twenty paired observations");
 for(const p of pairs)for(const side of [p.hybrid,p.manifest]){
  require(METRICS.every(k=>natural(side?.[k]))&&positive(side.settlementCU)&&positive(side.successfulLifecycleCU)&&
    positive(side.incurredPacketBytes)&&positive(side.incurredFeeLamports)&&positive(side.finalLamports),"Invalid paired metric");
 }
 const metrics=Object.fromEntries(METRICS.map(k=>[k,{
  hybrid:distribution(pairs.map(p=>p.hybrid[k])),manifest:distribution(pairs.map(p=>p.manifest[k])),
  everyTrialNoWorse:pairs.every(p=>p.hybrid[k]<=p.manifest[k])
 }]));
 const ratios=distribution(pairs.map(p=>p.hybrid.settlementCU/p.manifest.settlementCU));
 const s=metrics.settlementCU;
 const gates={strictMedianWin:s.hybrid.median<s.manifest.median,
  targetTenPercent:s.hybrid.median<=0.9*s.manifest.median,
  p95NoWorse:s.hybrid.p95<=s.manifest.p95,
  lifecycleAndResourceParity:METRICS.filter(k=>k!=="settlementCU").every(k=>metrics[k].everyTrialNoWorse)};
 return {metrics,pairedSettlementRatios:ratios,gates,
  measuredGatesPass:gates.strictMedianWin&&gates.p95NoWorse&&gates.lifecycleAndResourceParity};
}
export function aggregateOfflineTrials(reports,{hybridCommit,runId}){
 require(/^[0-9a-f]{40}$/.test(hybridCommit??""),"Require expected exact Hybrid head");
 require(typeof runId==="string"&&/^[1-9][0-9]*$/.test(runId),"Require expected CI run ID");
 require(Array.isArray(reports)&&reports.length===CASES.length*TRIALS,"Require all 100 raw paired reports");
 const groups=new Map(CASES.map(c=>[c,new Map()])),sigs=new Set(),actors=new Set(),markets=new Set();
 let pinned;
 for(const report of reports){
  const c=report?.selectedMakers?.[0],trial=report?.fixtureTrial;
  require(groups.has(c)&&Number.isSafeInteger(trial)&&trial>=0&&trial<TRIALS,"Unknown case or trial");
  require(!groups.get(c).has(trial),"Duplicate case/trial");
  const s=summarizePairedReport(report,{hybridCommit,manifestCommit:MANIFEST_PIN,makers:c,fixtureTrial:trial,requireEagerDiagnostic:true});
  const t=report.toolchain;
  require(t.runner===runId,"Wrong CI run identity");
  const identity=[report.hybridBuild.elfSha256,report.manifestBuild.elfSha256,report.hybridBuild.elfBytes,
    report.manifestBuild.elfBytes,t.surfpoolBinarySha256,t.node,t.solana,t.rust,t.surfpool,t.arch];
  require(identity.every(v=>typeof v==="string"?v.length>0:positive(v)),"Missing pinned runtime identity");
  const fingerprint=JSON.stringify(identity);
  if(pinned===undefined)pinned=fingerprint;
  require(pinned===fingerprint,"Mixed build or toolchain identities");
  const row=report.cases[0];
  for(const a of [row.baseMint,row.quoteMint,row.taker,...row.makerOwners]){
   require(typeof a==="string"&&a.length>0&&!actors.has(a),"Missing or reused fixture identity");actors.add(a);
  }
  const side=(raw,summary)=>{
   const receipts=[];
   for(const market of raw.markets??[raw]){
    require(typeof market.market==="string"&&market.market&&!markets.has(market.market),"Missing or reused market");markets.add(market.market);
    for(const receipt of [...market.receipts,...(market.rejectedWithdrawal?[market.rejectedWithdrawal]:[])]){
     require(typeof receipt.signature==="string"&&receipt.signature&&!sigs.has(receipt.signature),"Missing or reused transaction signature");
     require(positive(receipt.slot)&&positive(receipt.computeUnits)&&positive(receipt.packetBytes)&&receipt.packetBytes<=1232,"Invalid receipt observation");
     sigs.add(receipt.signature);receipts.push(receipt);
    }
   }
   require(sum(receipts,"computeUnits")===summary.incurredCU,"Incurred CU mismatch");
   return {settlementCU:summary.settlementCU,successfulLifecycleCU:summary.successfulLifecycleCU,incurredCU:summary.incurredCU,
    incurredPacketBytes:sum(receipts,"packetBytes"),incurredFeeLamports:sum(receipts,"feeLamports"),
    finalLamports:summary.finalLamports,failedCU:summary.failedCU};
  };
  groups.get(c).set(trial,{trial,hybrid:side(row.hybrid,s.hybrid),manifest:side(row.manifest,s.manifest)});
 }
 const workloads=CASES.map(c=>{
  const observations=Array.from({length:TRIALS},(_,i)=>groups.get(c).get(i));
  require(observations.every(Boolean),"Missing trial");
  return {case:c,observations,...compareTrialMetrics(observations)};
 });
 return {schemaVersion:1,kind:"m86-offline-distribution-diagnostic",hybridCommit,manifestCommit:MANIFEST_PIN,
  fixtureScheme:"m86-offline-v1",runId,trialCount:TRIALS,buildAndRuntimeIdentity:JSON.parse(pinned),
  intervalMethod:"6th through 15th order statistics (approximately 95.9% sign interval for independent continuous observations; discrete ties conservative; fixed fixture suite is descriptive)",
  parityPolicy:"all twenty trials must satisfy lifecycle and resource parity; target ten percent reported separately",
  workloads,measuredGatesPass:workloads.every(x=>x.measuredGatesPass),
  releaseAccepted:false,blockers:["Hybrid market/book/custody setup remains seeded, not equivalent signed setup",
   "Final independent security review and release approval are separate gates"]};
}
