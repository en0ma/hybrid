const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
export function stats(values){
 fail(values.length>0&&values.every(x=>Number.isSafeInteger(x)&&x>=0),"Invalid metric");
 const a=[...values].sort((x,y)=>x-y),n=a.length;
 return {min:a[0],median:(a[Math.floor((n-1)/2)]+a[Math.floor(n/2)])/2,p95:a[Math.ceil(.95*n)-1],max:a[n-1]};
}
const keys=["settlementCU","lifecycleCU","settlementPacketBytes","settlementPacketMax","settlementFees","lifecyclePacketBytes","lifecycleFees","rentLamports","footprintBytes"];
export function summarizeBatchTrials(trials,n){
 fail((n===2||n===20)&&trials.length===n&&trials.every((t,i)=>t.trial===i&&t.results.length===6),"Incomplete trials");
 const first=trials[0],base=first.results[0];
 fail(trials.every(t=>eq(t.toolchain,first.toolchain)&&t.results.every(r=>eq(r.hybridElf,base.hybridElf)&&eq(r.manifestElf,base.manifestElf))),"Mixed ELF or toolchain");
 const rows=[];
 for(const makers of [1,8])for(const variant of ["serial","batch3","batch6"]){
  const cases=trials.map(t=>{const r=t.results.filter(x=>x.makers===makers&&x.variant===variant);fail(r.length===1,"Missing unique lane");return r[0];});
  for(const field of ["fixtureIdentity","receiptSignatures"]){
   const values=cases.flatMap(r=>{const a=r[field];fail(Array.isArray(a)&&a.length>0&&a.every(x=>typeof x==="string"&&x.length>0),"Missing "+field);return a;});
   fail(new Set(values).size===values.length,"Reused "+field);
  }
  const metrics=Object.fromEntries(keys.map(k=>[k,{hybrid:stats(cases.map(r=>r.costs.hybrid[k])),manifest:stats(cases.map(r=>r.costs.manifest[k]))}]));
  const s=metrics.settlementCU;fail(s.manifest.min>0,"Missing Manifest CU");
  rows.push({makers,variant,metrics,medianAdvantage:1-s.hybrid.median/s.manifest.median,medianBeats:s.hybrid.median<s.manifest.median,tenPercentTarget:s.hybrid.median<=.9*s.manifest.median,p95NoWorse:s.hybrid.p95<=s.manifest.p95,pairedWins:cases.filter(r=>r.costs.hybrid.settlementCU<r.costs.manifest.settlementCU).length,nonRegression:Object.fromEntries(keys.filter(k=>k!=="settlementCU").map(k=>[k,metrics[k].hybrid.median<=metrics[k].manifest.median&&metrics[k].hybrid.p95<=metrics[k].manifest.p95])),withinElfBudget:cases.every(r=>r.withinElfBudget===true),tradeRejectionCU:stats(cases.map(r=>r.tradeRejectionCU)),batchRejectionCU:stats(cases.map(r=>r.batchRejectionCU)),perTrial:cases.map((r,i)=>({trial:i,...r.costs,tradeRejectionCU:r.tradeRejectionCU,batchRejectionCU:r.batchRejectionCU,batchRejections:r.batchRejections}))});
 }
 return {toolchain:first.toolchain,hybridElf:base.hybridElf,manifestElf:base.manifestElf,rows};
}
