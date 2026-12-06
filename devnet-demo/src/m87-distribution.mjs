// Issue #87: evidence validation and competitive reporting, never release approval.
import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {pathToFileURL} from "node:url";
import {MANIFEST_PIN,validateFullFillPair,validateTwoMarketPair} from "./m84-metrics.mjs";
import {validateIntegratedPartialPair} from "./m86-partial-metrics.mjs";
import {validateIntegratedStressPair} from "./m86-stress-metrics.mjs";
import {stats} from "./m86-batch-trial-stats.mjs";
const require=(ok,msg)=>{if(!ok)throw Error(msg);};
const natural=x=>Number.isSafeInteger(x)&&x>=0;
const positive=x=>natural(x)&&x>0;
const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const cases=[1,8,2,4,5];
const kinds={1:"m86-competitive-reentry",8:"m86-competitive-reentry",2:"m86-integrated-two-market",4:"m86-integrated-partial",5:"m86-integrated-stress"};
const keys=["settlementCU","lifecycleCU","incurredCU","lifecyclePacketBytes","maxPacketBytes","lifecycleFees","rentLamports","footprintBytes","failedCU"];
const sum=(xs,k)=>{const value=xs.reduce((n,x)=>{require(natural(x[k]),"Invalid "+k);return n+x[k];},0);require(natural(value),"Metric overflow");return value;};
export function compareObservations(pairs,n){
 require((n===2||n===20)&&pairs.length===n&&pairs.every((x,i)=>x.trial===i),"Incomplete distribution");
 for(const pair of pairs)for(const side of [pair.hybrid,pair.manifest]){
  require(keys.every(k=>natural(side?.[k]))&&keys.filter(k=>k!=="failedCU").every(k=>positive(side[k])),"Invalid observation");
 }
 const metrics=Object.fromEntries(keys.map(k=>[k,{hybrid:stats(pairs.map(p=>p.hybrid[k])),manifest:stats(pairs.map(p=>p.manifest[k])),everyTrialNoWorse:pairs.every(p=>p.hybrid[k]<=p.manifest[k])}]));
 const s=metrics.settlementCU;
 const gates={strictMedianWin:s.hybrid.median<s.manifest.median,targetTenPercent:s.hybrid.median<=.9*s.manifest.median,p95NoWorse:s.hybrid.p95<=s.manifest.p95,
  lifecycleAndResourceParity:keys.filter(k=>k!=="settlementCU").every(k=>metrics[k].everyTrialNoWorse)};
 const ratios=pairs.map(p=>p.hybrid.settlementCU/p.manifest.settlementCU).sort((a,b)=>a-b);
 return {metrics,gates,pairedSettlementRatios:{min:ratios[0],median:(ratios[n/2-1]+ratios[n/2])/2,p95:ratios[Math.ceil(.95*n)-1],max:ratios[n-1],medianOrderStatisticInterval:n===20?[ratios[5],ratios[14]]:null},
  measuredGatesPass:gates.strictMedianWin&&gates.targetTenPercent&&gates.p95NoWorse&&gates.lifecycleAndResourceParity};
}
function unique(seen,value,label){require(typeof value==="string"&&value.length>0&&!seen.has(value),"Missing or reused "+label);seen.add(value);}
function checkReceipt(r,seen){
 unique(seen,r.signature,"signature");
 require(positive(r.slot)&&positive(r.computeUnits)&&positive(r.packetBytes)&&r.packetBytes<=1232&&positive(r.feeLamports),"Invalid finalized receipt metrics");
}
function protocolMetrics(raw,hybrid,c,seen,markets){
 const list=raw.markets??[raw],receipts=[],negative=[],extra=[];
 require(raw.verified===true&&!raw.pendingAttempt&&list.length===([2,5].includes(c)?2:1),"Incomplete protocol");
 for(const m of list){
  unique(markets,m.market,"market");
  require(m.verified===true&&!m.pendingAttempt&&Array.isArray(m.receipts)&&m.receipts.length>0,"Incomplete market");
  if(hybrid){
   require(m.layout===6,"Not default layout 6");
   const expected=c===4?[18,18,47,12,13,6,12,13,6,50,7,6,52]:c===5?[18,18,47,12,13,6,12,13,6,7,6,50,52]:null;
   if(expected)require(same(m.receipts.map(x=>x.opcode),expected),"Unexpected mutation opcode sequence");
   else{
    const makers=c===2?1:c;
    require(m.receipts.filter(x=>x.stage==="initialize").length===makers+3&&m.receipts.filter(x=>x.stage==="deposit").length===makers&&m.receipts.filter(x=>x.stage==="place").length===makers&&m.receipts.filter(x=>x.stage==="execute"&&x.opcode===50).length===1&&m.receipts.filter(x=>x.stage==="payout"&&x.opcode===52).length===makers,"Missing signed layout-6 lifecycle");
    require(m.rejections?.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&m.rejections.every(x=>x.opcode===50&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing signed trade rollback");
   }
   if(c===5)require(m.rejectedWithdrawal?.opcode===14,"Wrong negative withdrawal opcode");
  }
  require(positive(m.footprint?.bytes)&&positive(m.footprint?.lamports),"Missing allocated footprint");
  receipts.push(...m.receipts);
  if(c===5){require(m.rejectedWithdrawal,"Missing matched stress rejection");negative.push(m.rejectedWithdrawal);}
  else require(!m.rejectedWithdrawal,"Unexpected matched rejection");
  extra.push(...(m.rejections??[]),...(m.batchRejections??[]));
 }
 for(const r of [...receipts,...negative,...extra])checkReceipt(r,seen);
 const incurred=[...receipts,...negative],settlement=receipts.filter(r=>["execute","payout"].includes(r.stage));
 return {settlementCU:sum(settlement,"computeUnits"),lifecycleCU:sum(receipts,"computeUnits"),incurredCU:sum(incurred,"computeUnits"),
  lifecyclePacketBytes:sum(incurred,"packetBytes"),maxPacketBytes:Math.max(...incurred.map(r=>r.packetBytes)),lifecycleFees:sum(incurred,"feeLamports"),
  rentLamports:sum(list.map(m=>m.footprint),"lamports"),footprintBytes:sum(list.map(m=>m.footprint),"bytes"),failedCU:sum(negative,"computeUnits"),
  setupCU:sum(receipts.filter(r=>r.stage==="initialize"),"computeUnits"),mutationCU:sum(receipts.filter(r=>["deposit","place","cancel","replace"].includes(r.stage)),"computeUnits"),
  unmatchedSecurityRejections:{count:extra.length,computeUnits:sum(extra,"computeUnits"),packetBytes:sum(extra,"packetBytes"),feeLamports:sum(extra,"feeLamports")}};
}
export function aggregate(reports,{head,run,n,budget}){
 require(/^[a-f0-9]{40}$/.test(head)&&/^[1-9][0-9]*$/.test(run)&&(n===2||n===20)&&positive(budget)&&reports.length===cases.length*n,"Invalid expected identity or sample");
 const groups=new Map(cases.map(c=>[c,new Map()])),seen=new Set(),actors=new Set(),markets=new Set();
 let pinned;
 for(const r of reports){
  const c=r.selectedMakers?.[0],t=r.fixtureTrial;
  require(groups.has(c)&&r.selectedMakers.length===1&&natural(t)&&t<n&&!groups.get(c).has(t),"Missing or duplicate case/trial");
  require(r.complete===true&&!r.error&&!r.instrumented&&r.kind===kinds[c]&&r.mode==="integrated-lazy"&&r.network==="offline-surfpool"&&r.fixtureScheme==="m86-offline-v1"&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.toolchain?.runner===run&&r.cases?.length===1,"Wrong evidence identity");
  const build=[r.hybridBuild,r.manifestBuild];require(build.every(x=>/^[a-f0-9]{64}$/.test(x?.elfSha256)&&positive(x.elfBytes)),"Invalid ELF");
  require(r.hybridBuild.elfBytes<=budget,"Default ELF budget exceeded");
  const tc=Object.fromEntries(["node","solana","rust","surfpool","surfpoolBinarySha256","arch"].map(k=>[k,r.toolchain[k]]));
  require(Object.values(tc).every(x=>typeof x==="string"&&x.length>0)&&/^[a-f0-9]{64}$/.test(tc.surfpoolBinarySha256),"Missing runtime identity");
  const identity={build:build.map(x=>({elfSha256:x.elfSha256,elfBytes:x.elfBytes})),toolchain:tc};
  if(!pinned)pinned=identity;else require(same(pinned,identity),"Mixed builds or runtime");
  const row=r.cases[0];
  require(row.makers===(c===2?1:[4,5].includes(c)?2:c)&&row.makerOwners?.length===row.makers,"Wrong actor count");
  for(const a of [...row.makerOwners,row.taker,row.baseMint,row.quoteMint])unique(actors,a,"fixture actor or mint");
  if(c===4)validateIntegratedPartialPair(row);else if(c===5)validateIntegratedStressPair(row);else if(c===2){
   validateTwoMarketPair(row);
   for(const p of [row.hybrid,row.manifest])require(p.otherBefore?.length===3&&same(p.otherBefore,p.otherAfter),"Missing other-market isolation");
  }else validateFullFillPair(row);
  groups.get(c).set(t,{trial:t,hybrid:protocolMetrics(row.hybrid,true,c,seen,markets),manifest:protocolMetrics(row.manifest,false,c,seen,markets)});
 }
 const workloads=cases.map(c=>{const observations=Array.from({length:n},(_,i)=>groups.get(c).get(i));require(observations.every(Boolean),"Missing trial");return {case:c,observations,...compareObservations(observations,n)};});
 return {scope:"Default layout-6 individual payout diagnostic; no research flags; not release acceptance",head,run,n,budget,...pinned,workloads,
  measuredGatesPass:workloads.every(w=>w.measuredGatesPass),releaseAccepted:false,
  limitations:[...(n===2?["Two-trial smoke only"]:[]),"Separate signed batch evidence required","Differentiated lazy/passive/mixed and cross-layout acceptance outstanding","Unmatched security rejections reported separately; matched stress failures included in incurred totals","Independent review and production authorization outstanding"]};
}
function main(){
 const [root,run,head,nArg]=process.argv.slice(2),n=Number(nArg);
 const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
 const reports=cases.flatMap(c=>Array.from({length:n},(_,t)=>{
  const paths=files(join(root,"m87-"+c+"-t"+t+"-"+run)).filter(x=>x.endsWith("/"+kinds[c]+".json"));
  require(paths.length===1,"Missing unique raw artifact");
  const r=JSON.parse(readFileSync(paths[0],"utf8"));
  require(r.selectedMakers?.[0]===c&&r.fixtureTrial===t,"Artifact identity mismatch");return r;
 }));
 const budget=JSON.parse(readFileSync(new URL("../../ci/bytecode-budgets.json",import.meta.url),"utf8"))["hybrid_program.so"];
 console.log(JSON.stringify(aggregate(reports,{head,run,n,budget}),null,2));
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href)main();
