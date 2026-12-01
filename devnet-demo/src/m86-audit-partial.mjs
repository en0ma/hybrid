import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {MANIFEST_PIN} from "./m84-metrics.mjs";
import {validateIntegratedPartialPair} from "./m86-partial-metrics.mjs";
const [root,run,head,trialArg]=process.argv.slice(2),fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const trial=Number(trialArg??"0");
fail(Number.isSafeInteger(trial)&&trial>=0&&trial<20,"Invalid fixture trial");
const suffix=trialArg===undefined?"":"-t"+trial;
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const results=[];let identity;
for(const mode of ["integrated-eager","integrated-lazy"]){
 const paths=files(join(root,"m86-integrated-partial-"+mode+"-4"+suffix+"-"+run)).filter(x=>x.endsWith("/m86-integrated-partial.json"));
 fail(paths.length===1,"Missing unique evidence");
 const r=JSON.parse(readFileSync(paths[0],"utf8"));
 fail(r.complete===true&&!r.error&&!r.instrumented&&r.kind==="m86-integrated-partial"&&r.mode===mode&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===trial&&(trialArg===undefined||r.fixtureScheme==="m86-offline-v1")&&r.toolchain.runner===run&&r.selectedMakers.join(",")==="4"&&r.cases.length===1,"Wrong evidence identity");
 const row=r.cases[0],h=row.hybrid,m=row.manifest;validateIntegratedPartialPair(row);
 const layout=mode==="integrated-eager"?4:6;
 fail(h.layout===layout&&h.receipts.map(x=>x.opcode).join(",")===[18,18,47,12,13,6,12,13,6,layout===6?50:48,7,6,layout===6?52:14].join(","),"Wrong Hybrid instruction evidence");
 const fixture=JSON.stringify([row.makerOwners,row.taker,row.baseMint,row.quoteMint,h.walletKeys,m.walletKeys,r.hybridBuild.elfSha256,r.manifestBuild.elfSha256]);
 if(identity===undefined)identity=fixture;else fail(identity===fixture,"Fixture or ELF mismatch");
 const mutationCU=p=>p.receipts.filter(x=>["cancel","replace"].includes(x.stage)).reduce((n,x)=>n+x.computeUnits,0);
 const allReceipts=p=>p.receipts;
 const metrics=p=>({settlementCU:p.metrics.settlementComputeUnits,lifecycleCU:p.metrics.allComputeUnits,incurredCU:p.metrics.allComputeUnits,settlementPacketBytes:p.metrics.settlementPacketBytesTotal,settlementPacketMax:p.metrics.settlementPacketBytesMax,settlementFees:p.metrics.settlementFeeLamports,lifecyclePacketBytes:p.receipts.reduce((n,x)=>n+x.packetBytes,0),lifecycleFees:p.receipts.reduce((n,x)=>n+x.feeLamports,0),rentLamports:p.footprint.lamports,footprintBytes:p.footprint.bytes});
 const distribution={fixtureIdentity:[...row.makerOwners,row.taker,row.baseMint,row.quoteMint],receiptSignatures:[...allReceipts(h),...allReceipts(m)].map(x=>x.signature),hybrid:metrics(h),manifest:metrics(m)};
 results.push({mode,layout,distribution,hybrid:h.metrics,manifest:m.metrics,hybridMutationCU:mutationCU(h),manifestMutationCU:mutationCU(m),hybridFootprint:h.footprint,manifestFootprint:m.footprint,hybridElf:r.hybridBuild,manifestElf:r.manifestBuild,beatsManifest:h.metrics.settlementComputeUnits<m.metrics.settlementComputeUnits,withinElfBudget:r.hybridBuild.elfBytes<=458752});
}
console.log(JSON.stringify({scope:"Original M84 partial fill/cancel/replace/one-send retry workload; integrated only; one audited trial",head,run,trial,results,unmeasured:["20 trials","adverse-price stress","independent review"]},null,2));
