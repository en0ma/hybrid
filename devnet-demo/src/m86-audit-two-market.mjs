import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {validateTwoMarketPair,MANIFEST_PIN} from "./m84-metrics.mjs";
const [root,run,head,trialArg]=process.argv.slice(2),fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const trial=Number(trialArg??"0");
fail(Number.isSafeInteger(trial)&&trial>=0&&trial<20,"Invalid trial");
const suffix=trialArg===undefined?"":"-t"+trial;
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const results=[];let baseline,integratedElf;
for(const mode of ["narrow","integrated-eager","integrated-lazy"]){
 const paths=files(join(root,"m86-integrated-two-market-"+mode+"-2"+suffix+"-"+run)).filter(x=>x.endsWith("/m86-integrated-two-market.json"));
 fail(paths.length===1,"Missing unique two-market evidence");
 const r=JSON.parse(readFileSync(paths[0],"utf8"));
 fail(r.complete===true&&!r.error&&!r.instrumented&&r.kind==="m86-integrated-two-market"&&r.mode===mode&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===trial&&r.toolchain.runner===run&&r.selectedMakers.join(",")==="2"&&r.cases.length===1,"Wrong evidence identity");
 const row=r.cases[0];validateTwoMarketPair(row);
 const layout=mode==="narrow"?1:mode==="integrated-eager"?4:6;
 for(const p of [row.hybrid,row.manifest])fail(p.otherBefore?.length===3&&JSON.stringify(p.otherBefore)===JSON.stringify(p.otherAfter),"Missing other-market isolation proof");
 for(const h of row.hybrid.markets){
  fail(h.layout===layout&&h.receipts.filter(x=>x.stage==="initialize").length===4&&h.receipts.filter(x=>x.stage==="deposit").length===1&&h.receipts.filter(x=>x.stage==="place").length===1&&h.receipts.filter(x=>x.stage==="execute"&&x.opcode===(layout===6?50:48)).length===1&&h.receipts.filter(x=>x.stage==="payout"&&x.opcode===(layout===6?52:14)).length===1,"Missing signed lifecycle");
  fail(h.rejections.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&h.rejections.every(x=>x.computeUnits>0&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing rollback");
 }
 const all=[...row.hybrid.markets.flatMap(x=>[...x.receipts,...x.rejections]),...row.manifest.markets.flatMap(x=>x.receipts)];
 fail(new Set(all.map(x=>x.signature)).size===all.length,"Repeated receipt");
 const fixture=JSON.stringify([row.makerOwners,row.taker,row.baseMint,row.quoteMint,row.hybrid.walletKeys,row.manifest.walletKeys,r.manifestBuild.elfSha256]);
 if(!baseline)baseline=fixture;else fail(baseline===fixture,"Fixture mismatch across modes");
 if(mode==="integrated-eager")integratedElf=r.hybridBuild.elfSha256;
 if(mode==="integrated-lazy")fail(r.hybridBuild.elfSha256===integratedElf,"Eager/lazy ELF mismatch");
 const sum=p=>({settlementCU:p.markets.reduce((n,m)=>n+m.metrics.settlementComputeUnits,0),allCU:p.markets.reduce((n,m)=>n+m.metrics.allComputeUnits,0),payoutCU:p.markets.reduce((n,m)=>n+m.metrics.payoutComputeUnits,0),packetBytes:p.markets.reduce((n,m)=>n+m.metrics.settlementPacketBytesTotal,0),rentLamports:p.markets.reduce((n,m)=>n+m.footprint.lamports,0),settlementFees:p.markets.reduce((n,m)=>n+m.metrics.settlementFeeLamports,0),rejectedCU:p.markets.flatMap(m=>m.rejections??[]).reduce((n,m)=>n+m.computeUnits,0)});
 const hybrid=sum(row.hybrid),manifest=sum(row.manifest);
 const metric=p=>({settlementComputeUnits:p.markets.reduce((n,m)=>n+m.metrics.settlementComputeUnits,0),
 executeComputeUnits:p.markets.reduce((n,m)=>n+m.metrics.executeComputeUnits,0),
 payoutComputeUnits:p.markets.reduce((n,m)=>n+m.metrics.payoutComputeUnits,0),
 allComputeUnits:p.markets.reduce((n,m)=>n+m.metrics.allComputeUnits,0),
 settlementPacketBytesTotal:p.markets.reduce((n,m)=>n+m.metrics.settlementPacketBytesTotal,0),
 settlementPacketBytesMax:Math.max(...p.markets.map(m=>m.metrics.settlementPacketBytesMax)),
 settlementFeeLamports:p.markets.reduce((n,m)=>n+m.metrics.settlementFeeLamports,0)});
 const paired=fn=>({hybrid:fn(row.hybrid),manifest:fn(row.manifest)});
 const common={mode,layout,makers:2,trial,hybridElf:r.hybridBuild,manifestElf:r.manifestBuild,beatsManifest:hybrid.settlementCU<manifest.settlementCU,withinElfBudget:r.hybridBuild.elfBytes<=458752};
 results.push(trialArg===undefined?{...common,hybrid,manifest}:{...common,
  fixtureIdentity:{owners:row.makerOwners,taker:row.taker,mints:[row.baseMint,row.quoteMint]},receiptSignatures:all.map(x=>x.signature),
  hybrid:metric(row.hybrid),manifest:metric(row.manifest),
  footprintBytes:paired(p=>p.markets.reduce((n,m)=>n+m.footprint.bytes,0)),
  finalLamports:paired(p=>p.markets.reduce((n,m)=>n+m.footprint.lamports,0)),
  lifecycleFees:paired(p=>p.markets.flatMap(m=>[...m.receipts,...(m.rejections??[])]).reduce((n,x)=>n+x.feeLamports,0)),
  failureCU:hybrid.rejectedCU});
}
console.log(JSON.stringify({scope:"Original M84 two-market shared-inventory signed workload, trial zero; not acceptance",head,run,trial,results,unmeasured:["20 trials","partial and stress workloads","matched Manifest negative-trade cost","independent security review"]},null,2));
