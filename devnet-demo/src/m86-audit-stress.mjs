import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {MANIFEST_PIN} from "./m84-metrics.mjs";
import {validateIntegratedStressPair} from "./m86-stress-metrics.mjs";
const [root,run,head,trialArg]=process.argv.slice(2),fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const trial=Number(trialArg??"0");
fail(Number.isSafeInteger(trial)&&trial>=0&&trial<20,"Invalid fixture trial");
const suffix=trialArg===undefined?"":"-t"+trial;
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const results=[];let identity;
for(const mode of ["integrated-eager","integrated-lazy"]){
 const paths=files(join(root,"m86-integrated-stress-"+mode+"-5"+suffix+"-"+run)).filter(x=>x.endsWith("/m86-integrated-stress.json"));
 fail(paths.length===1,"Missing unique evidence");
 const r=JSON.parse(readFileSync(paths[0],"utf8"));
 fail(r.complete===true&&!r.error&&!r.instrumented&&r.kind==="m86-integrated-stress"&&r.mode===mode&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===trial&&(trialArg===undefined||r.fixtureScheme==="m86-offline-v1")&&r.toolchain.runner===run&&r.selectedMakers.join(",")==="5"&&r.cases.length===1,"Wrong evidence identity");
 const row=r.cases[0],h=row.hybrid,m=row.manifest;validateIntegratedStressPair(row);
 const layout=mode==="integrated-eager"?4:6;
 for(const market of h.markets)fail(market.layout===layout&&market.receipts.map(x=>x.opcode).join(",")===[18,18,47,12,13,6,12,13,6,7,6,layout===6?50:48,layout===6?52:14].join(",")&&market.rejectedWithdrawal.opcode===14,"Wrong Hybrid instruction evidence");
 const fixture=JSON.stringify([row.makerOwners,row.taker,row.baseMint,row.quoteMint,h.walletKeys,m.walletKeys,r.hybridBuild.elfSha256,r.manifestBuild.elfSha256]);
 if(identity===undefined)identity=fixture;else fail(identity===fixture,"Fixture or ELF mismatch");
 const sum=p=>({settlementCU:p.markets.reduce((n,x)=>n+x.metrics.settlementComputeUnits,0),allCU:p.markets.reduce((n,x)=>n+x.metrics.allComputeUnits,0),mutationCU:p.markets.flatMap(x=>x.receipts).filter(x=>["cancel","replace"].includes(x.stage)).reduce((n,x)=>n+x.computeUnits,0),rejectedCU:p.markets.reduce((n,x)=>n+x.rejectedWithdrawal.computeUnits,0),incurredCU:p.markets.reduce((n,x)=>n+x.metrics.allComputeUnits+x.rejectedWithdrawal.computeUnits,0),packetBytes:p.markets.reduce((n,x)=>n+x.metrics.settlementPacketBytesTotal,0),rentLamports:p.markets.reduce((n,x)=>n+x.footprint.lamports,0),lifecycleFees:p.markets.reduce((n,x)=>n+x.receipts.reduce((a,r)=>a+r.feeLamports,0)+x.rejectedWithdrawal.feeLamports,0)});
 const hybrid=sum(h),manifest=sum(m);
 const allReceipts=p=>p.markets.flatMap(x=>[...x.receipts,x.rejectedWithdrawal]);
 const metrics=p=>{const a=sum(p);return {settlementCU:a.settlementCU,lifecycleCU:a.allCU,incurredCU:a.incurredCU,settlementPacketBytes:a.packetBytes,settlementPacketMax:Math.max(...p.markets.map(x=>x.metrics.settlementPacketBytesMax)),settlementFees:p.markets.reduce((n,x)=>n+x.metrics.settlementFeeLamports,0),lifecyclePacketBytes:allReceipts(p).reduce((n,x)=>n+x.packetBytes,0),lifecycleFees:a.lifecycleFees,rentLamports:a.rentLamports,footprintBytes:p.markets.reduce((n,x)=>n+x.footprint.bytes,0),rejectedCU:a.rejectedCU};};
 const distribution={fixtureIdentity:[...row.makerOwners,row.taker,row.baseMint,row.quoteMint],receiptSignatures:[...allReceipts(h),...allReceipts(m)].map(x=>x.signature),hybrid:metrics(h),manifest:metrics(m)};
 results.push({mode,layout,distribution,hybrid,manifest,hybridElf:r.hybridBuild,manifestElf:r.manifestBuild,beatsManifest:hybrid.settlementCU<manifest.settlementCU,withinElfBudget:r.hybridBuild.elfBytes<=458752});
}
console.log(JSON.stringify({scope:"Original M84 adverse-price shared collateral stress, integrated only; one audited trial",head,run,trial,results,unmeasured:["20 trials","independent review"]},null,2));
