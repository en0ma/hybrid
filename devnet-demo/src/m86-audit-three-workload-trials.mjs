// Full-fill scope only. Every individual trial goes through the existing
// signed receipt/rollback/economic auditor before statistical aggregation.
import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";
const [root,run,head,nArg]=process.argv.slice(2);
const n=Number(nArg);
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
fail(n===2||n===20,"Require complete smoke or full trial set");
const audit=fileURLToPath(new URL("./m86-compare-competitive-reentry.mjs",import.meta.url));
const twoAudit=fileURLToPath(new URL("./m86-audit-two-market.mjs",import.meta.url));
const runAudit=(script,t)=>JSON.parse(execFileSync(process.execPath,[script,root,run,head,String(t)],{encoding:"utf8",maxBuffer:16*1024*1024}));
const trials=Array.from({length:n},(_,t)=>{
 const single=runAudit(audit,t),two=runAudit(twoAudit,t);
 fail(two.head===head&&two.run===run&&two.trial===t&&two.results.length===3,"Wrong two-market trial");
 const results=[...single.results,...two.results];
 for(const mode of ["narrow","integrated-eager","integrated-lazy"]){
  const lanes=results.filter(x=>x.mode===mode);
  fail(lanes.length===3&&new Set(lanes.map(x=>x.hybridElf.elfSha256)).size===1&&new Set(lanes.map(x=>x.manifestElf.elfSha256)).size===1,"Workload ELF mismatch");
 }
 return {...single,results};
});
const sorted=x=>[...x].sort((a,b)=>a-b);
const stats=x=>{
 fail(x.length===n&&x.every(v=>Number.isSafeInteger(v)&&v>=0),"Invalid metric");
 const a=sorted(x);
 return {min:a[0],median:(a[Math.floor((n-1)/2)]+a[Math.floor(n/2)])/2,p95:a[Math.ceil(.95*n)-1],max:a[n-1]};
};
const rows=[];
for(const makers of [1,8,2]){
 for(const mode of ["narrow","integrated-eager","integrated-lazy"]){
  const cases=trials.map((t,i)=>{
   fail(t.head===head&&t.run===run&&t.trial===i&&t.results.length===9,"Wrong trial identity");
   const c=t.results.filter(x=>x.makers===makers&&x.mode===mode);
   fail(c.length===1,"Missing unique configuration");
   return c[0];
  });
  fail(new Set(cases.map(c=>c.hybridElf.elfSha256)).size===1&&new Set(cases.map(c=>c.manifestElf.elfSha256)).size===1,"ELF changed between trials");
  const identities=cases.flatMap(c=>[...c.fixtureIdentity.owners,c.fixtureIdentity.taker,...c.fixtureIdentity.mints]);
  fail(new Set(identities).size===identities.length,"Actor or mint reused between trials");
  const signatures=cases.flatMap(c=>c.receiptSignatures);
  fail(new Set(signatures).size===signatures.length,"Receipt reused between trials");
  const metrics={};
  for(const key of ["settlementComputeUnits","executeComputeUnits","payoutComputeUnits","allComputeUnits","settlementPacketBytesTotal","settlementPacketBytesMax","settlementFeeLamports"]){
   metrics[key]={hybrid:stats(cases.map(c=>c.hybrid[key])),manifest:stats(cases.map(c=>c.manifest[key]))};
  }
  for(const key of ["footprintBytes","finalLamports","lifecycleFees"]){
   metrics[key]={hybrid:stats(cases.map(c=>c[key].hybrid)),manifest:stats(cases.map(c=>c[key].manifest))};
  }
  const c=metrics.settlementComputeUnits;
  const nonRegression=Object.fromEntries(["allComputeUnits","settlementPacketBytesTotal","settlementPacketBytesMax","settlementFeeLamports","footprintBytes","finalLamports","lifecycleFees"].map(key=>[key,metrics[key].hybrid.median<=metrics[key].manifest.median&&metrics[key].hybrid.p95<=metrics[key].manifest.p95]));
  rows.push({workload:makers===2?"two-market-inventory":makers===1?"one-maker-full-fill":"eight-maker-full-fill",makers:makers===2?1:makers,mode,trials:n,hybridElf:cases[0].hybridElf,manifestElf:cases[0].manifestElf,metrics,
   medianAdvantage:1-c.hybrid.median/c.manifest.median,pairedWins:cases.filter(c=>c.beatsManifest).length,
   medianBeats:c.hybrid.median<c.manifest.median,p95NoWorse:c.hybrid.p95<=c.manifest.p95,tenPercentTarget:c.hybrid.median<=.9*c.manifest.median,
   nonRegression,withinElfBudget:cases.every(c=>c.withinElfBudget),hybridFailedTradeCU:stats(cases.map(c=>c.failureCU)),
   perTrial:cases.map(c=>({trial:c.trial,hybridCU:c.hybrid.settlementComputeUnits,manifestCU:c.manifest.settlementComputeUnits}))});
 }
}
console.log(JSON.stringify({scope:"Three-workload diagnostic: deterministic pseudorandom offline actor/mint keys; fixed quantities and prices; not five-workload M86 acceptance",head,run,trialsPerConfiguration:n,percentileMethod:"median midpoint; p95 nearest rank",rows,unmeasured:["partial-fill and adverse-price workload contracts","matched Manifest rejected-attempt costs","full security and feature acceptance",...(n===2?["20-trial sample"]:[])]},null,2));
