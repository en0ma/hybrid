import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {validateFullFillPair,MANIFEST_PIN} from "./m84-metrics.mjs";
const [root,run,head,trialArg]=process.argv.slice(2);
const trial=Number(trialArg??"0");
if(!Number.isSafeInteger(trial)||trial<0||trial>=20)throw Error("Invalid trial");
const suffix=trialArg===undefined?"":"-t"+trial;
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const historical={1:{hybrid:9273,manifest:11852},8:{hybrid:38555,manifest:41358}};
const results=[];
for(const n of [1,8]){
 let baseline,integratedElf;
 for(const mode of ["narrow","integrated-eager","integrated-lazy"]){
  const paths=files(join(root,"m86-competitive-reentry-"+mode+"-"+n+suffix+"-"+run)).filter(x=>x.endsWith("/m86-competitive-reentry.json"));
  fail(paths.length===1,"Missing unique evidence");
  const r=JSON.parse(readFileSync(paths[0],"utf8"));
  fail(r.complete===true&&!r.error&&!r.instrumented&&r.kind==="m86-competitive-reentry"&&r.mode===mode&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===trial&&r.toolchain.runner===run&&r.selectedMakers.join(",")===String(n)&&r.cases.length===1,"Wrong evidence identity");
  const row=r.cases[0],h=row.hybrid,m=row.manifest;validateFullFillPair(row);
  const layout=mode==="narrow"?1:mode==="integrated-eager"?4:6;
  fail(row.makers===n&&h.layout===layout&&h.receipts.filter(x=>x.stage==="initialize").length===n+3&&h.receipts.filter(x=>x.stage==="deposit").length===n&&h.receipts.filter(x=>x.stage==="place").length===n&&h.receipts.filter(x=>x.stage==="execute"&&x.opcode===(layout===6?50:48)).length===1&&h.receipts.filter(x=>x.stage==="payout"&&x.opcode===(layout===6?52:14)).length===n,"Missing lifecycle");
  fail(h.rejections.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&h.rejections.every(x=>x.opcode===(layout===6?50:48)&&x.computeUnits>0&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing rollback receipts");
  const all=[...h.receipts,...h.rejections,...m.receipts];fail(new Set(all.map(x=>x.signature)).size===all.length,"Reused receipt");
  const expectWallet=(v,fee)=>v.finalWallets.length===n+1&&v.finalWallets.every((a,i)=>a.base===String(i<n?999999900n:1000000000n+100n*BigInt(n))&&a.quote===String(i<n?1000000100n:1000000000n-100n*BigInt(n)-fee));
  fail(expectWallet(h,BigInt(n))&&expectWallet(m,0n)&&h.finalVaults.base==="0"&&h.finalVaults.quote===String(n)&&m.finalVaults.base==="0"&&m.finalVaults.quote==="0","Wrong external economics");
  if(!baseline)baseline={r,row};else{
   fail(r.manifestBuild.elfSha256===baseline.r.manifestBuild.elfSha256&&eq(row.makerOwners,baseline.row.makerOwners)&&row.taker===baseline.row.taker&&row.baseMint===baseline.row.baseMint&&row.quoteMint===baseline.row.quoteMint&&["hybrid","manifest"].every(k=>eq(row[k].walletKeys,baseline.row[k].walletKeys)&&eq(row[k].finalWallets,baseline.row[k].finalWallets)),"Fixture/economic mismatch");
   fail(r.hybridBuild.elfSha256!==baseline.r.hybridBuild.elfSha256,"Full feature ELF missing");
   if(mode==="integrated-eager")integratedElf=r.hybridBuild.elfSha256;
   else fail(r.hybridBuild.elfSha256===integratedElf,"Eager/lazy full-feature ELF mismatch");
  }
  const hc=h.metrics.settlementComputeUnits,mc=m.metrics.settlementComputeUnits;
  results.push({makers:n,mode,layout,trial,...(trialArg===undefined?{}:{fixtureIdentity:{owners:row.makerOwners,taker:row.taker,mints:[row.baseMint,row.quoteMint]},receiptSignatures:all.map(x=>x.signature),footprintBytes:{hybrid:h.footprint.bytes,manifest:m.footprint.bytes},lifecycleFees:{hybrid:[...h.receipts,...h.rejections].reduce((a,x)=>a+x.feeLamports,0),manifest:m.receipts.reduce((a,x)=>a+x.feeLamports,0)},failureCU:h.rejections.reduce((a,x)=>a+x.computeUnits,0)}),historical:historical[n],hybridElf:r.hybridBuild,manifestElf:r.manifestBuild,hybrid:h.metrics,manifest:m.metrics,finalLamports:{hybrid:h.footprint.lamports,manifest:m.footprint.lamports},settlementRatio:hc/mc,beatsManifest:hc<mc,withinElfBudget:r.hybridBuild.elfBytes<=458752});
 }
}
console.log(JSON.stringify({scope:"Same signed ASK full-fill workload; one trial, not M86 acceptance",head,run,trial,results,unmeasured:["eight-seat capacity beyond this signed full-fill workload","other three M86 workloads","20 randomized trials per workload","full feature and security acceptance"]},null,2));
