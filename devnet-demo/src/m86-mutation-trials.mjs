// Fail-closed distribution aggregation, not an acceptance override.
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
export const stats=values=>{
 fail(values.length>0&&values.every(v=>Number.isSafeInteger(v)&&v>=0),"Invalid metric");
 const a=[...values].sort((x,y)=>x-y),n=a.length;
 return {min:a[0],median:(a[Math.floor((n-1)/2)]+a[Math.floor(n/2)])/2,p95:a[Math.ceil(.95*n)-1],max:a[n-1]};
};
export function summarizeMutationTrials(trials,n,workload,mode){
 fail((n===2||n===20)&&trials.length===n,"Incomplete trial set");
 fail(trials.every((t,i)=>t.trial===i&&t.mode===mode&&t.distribution),"Wrong trial or mode");
 fail(new Set(trials.map(t=>t.hybridElf.elfSha256)).size===1&&new Set(trials.map(t=>t.manifestElf.elfSha256)).size===1,"ELF changed");
 for(const field of ["fixtureIdentity","receiptSignatures"]){
  const values=trials.flatMap(t=>{const a=t.distribution[field];fail(Array.isArray(a)&&a.length>0&&a.every(x=>typeof x==="string"&&x.length>0),"Missing identity");return a;});
  fail(new Set(values).size===values.length,"Reused "+field);
 }
 const keys=["settlementCU","lifecycleCU","incurredCU","settlementPacketBytes","settlementPacketMax","settlementFees","lifecyclePacketBytes","lifecycleFees","rentLamports","footprintBytes",...(workload==="stress"?["rejectedCU"]:[])];
 const metrics=Object.fromEntries(keys.map(key=>[key,{hybrid:stats(trials.map(t=>t.distribution.hybrid[key])),manifest:stats(trials.map(t=>t.distribution.manifest[key]))}]));
 const s=metrics.settlementCU;
 fail(s.manifest.min>0,"Missing Manifest settlement");
 const nonRegression=Object.fromEntries(keys.filter(k=>k!=="settlementCU").map(k=>[k,metrics[k].hybrid.median<=metrics[k].manifest.median&&metrics[k].hybrid.p95<=metrics[k].manifest.p95]));
 return {workload,mode,trials:n,metrics,medianAdvantage:1-s.hybrid.median/s.manifest.median,medianBeats:s.hybrid.median<s.manifest.median,tenPercentTarget:s.hybrid.median<=.9*s.manifest.median,p95NoWorse:s.hybrid.p95<=s.manifest.p95,pairedWins:trials.filter(t=>t.distribution.hybrid.settlementCU<t.distribution.manifest.settlementCU).length,nonRegression,withinElfBudget:trials.every(t=>t.withinElfBudget===true),perTrial:trials.map(t=>({trial:t.trial,...t.distribution}))};
}
