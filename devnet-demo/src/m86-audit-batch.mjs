import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {MANIFEST_PIN,validateFullFillPair} from "./m84-metrics.mjs";
import {validateBatchFullFillPair} from "./m86-batch-metrics.mjs";
const [root,run,head]=process.argv.slice(2),fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const results=[];
for(const n of [1,8]){
 let serial;
 for(const variant of ["serial","batch3","batch6"]){
  const batch=variant!=="serial",batchSize=variant==="batch6"?6:3;
  const paths=files(join(root,"m86-batch-"+variant+"-"+n+"-"+run)).filter(x=>x.endsWith("/m86-competitive-reentry.json"));
  fail(paths.length===1,"Missing unique signed evidence");
  const r=JSON.parse(readFileSync(paths[0],"utf8"));
  fail(r.complete===true&&!r.error&&!r.instrumented&&r.kind===(batch?"m86-batch-claim":"m86-competitive-reentry")&&r.mode==="integrated-lazy"&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===0&&r.toolchain.runner===run&&r.selectedMakers.join(",")===String(n)&&r.cases.length===1,"Wrong evidence identity");
  const row=r.cases[0],h=row.hybrid,m=row.manifest;
  if(batch)validateBatchFullFillPair(row,batchSize);else validateFullFillPair(row);
  fail(row.makers===n&&h.layout===6&&h.receipts.filter(x=>x.stage==="initialize").length===n+3&&h.receipts.filter(x=>x.stage==="deposit").length===n&&h.receipts.filter(x=>x.stage==="place").length===n&&h.receipts.filter(x=>x.stage==="execute"&&x.opcode===50).length===1&&h.receipts.filter(x=>x.stage==="payout").every(x=>x.opcode===(batch?59:52)),"Missing lifecycle");
  fail(h.rejections.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&h.rejections.every(x=>x.opcode===50&&x.computeUnits>0&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing trade rollback");
  const all=[...h.receipts,...h.rejections,...(h.batchRejections??[]),...m.receipts];fail(new Set(all.map(x=>x.signature)).size===all.length,"Reused receipt");
  const identity=[row.makerOwners,row.taker,row.baseMint,row.quoteMint,h.walletKeys,m.walletKeys,h.finalWallets,m.finalWallets,h.finalVaults,m.finalVaults,h.footprint.lamports,m.footprint.lamports,r.hybridBuild.elfSha256,r.manifestBuild.elfSha256];
  if(!serial)serial=identity;else fail(eq(serial,identity),"Serial/batch fixture/economic/ELF mismatch");
  results.push({makers:n,variant,batchSize:batch?batchSize:null,hybrid:h.metrics,manifest:m.metrics,hybridElf:r.hybridBuild,manifestElf:r.manifestBuild,finalLamports:{hybrid:h.footprint.lamports,manifest:m.footprint.lamports},batchRejections:h.batchRejections??[],withinElfBudget:r.hybridBuild.elfBytes<=458752});
 }
}
console.log(JSON.stringify({scope:"Additive signed compact batch claim diagnostic; individual settlement preserved; not M86 acceptance",head,run,results,unmeasured:["20 trials","mixed asset/epoch and live LP signed batches","independent review"]},null,2));
