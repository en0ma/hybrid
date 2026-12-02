import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {validateFullFillPair,MANIFEST_PIN} from "./m84-metrics.mjs";
const [root,run,head]=process.argv.slice(2);
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const results=[];
for(const n of [1,8]){
 const pair=[];
 for(const mode of ["size","speed","speed-fast","speed-compact"]){
  const paths=files(join(root,"m86-hot-trade-"+mode+"-"+n+"-"+run)).filter(x=>x.endsWith("/m86-hot-trade.json"));
  fail(paths.length===1,"Missing unique evidence");
  const r=JSON.parse(readFileSync(paths[0],"utf8"));
  fail(r.complete===true&&!r.error&&r.kind==="m86-integrated-research-full-fill"&&r.mode===mode&&r.hybridCommit===head&&
   r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===0&&r.toolchain.runner===run&&r.selectedMakers.join(",")===String(n)&&r.cases.length===1,"Wrong evidence identity");
  const row=r.cases[0],h=row.hybrid,m=row.manifest;
  validateFullFillPair(row);
  fail(row.makers===n&&h.receipts.filter(x=>x.stage==="initialize").length===n+3&&
   h.receipts.filter(x=>x.stage==="deposit").length===n&&h.receipts.filter(x=>x.stage==="place").length===n&&
   h.receipts.filter(x=>x.stage==="execute").length===1&&h.receipts.filter(x=>x.stage==="payout").length===n&&
   h.rejections.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&
   h.rejections.every(x=>x.opcode===48&&x.computeUnits>0&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing lifecycle/rollback receipts");
  const all=[...h.receipts,...h.rejections,...m.receipts];fail(new Set(all.map(x=>x.signature)).size===all.length,"Reused receipt");
  const state=v=>v.footprint.accounts.map(a=>[a.address,a.owner,a.bytes,a.lamports,a.dataSha256]);
  const expectWallet=(v,fee)=>v.finalWallets.length===n+1&&v.finalWallets.every((a,i)=>
   a.base===String(i<n?1000000000n-100n:1000000000n+100n*BigInt(n))&&
   a.quote===String(i<n?1000000100n:1000000000n-100n*BigInt(n)-fee));
  fail(expectWallet(h,BigInt(n))&&expectWallet(m,0n)&&h.finalVaults.base==="0"&&h.finalVaults.quote===String(n)&&m.finalVaults.base==="0"&&m.finalVaults.quote==="0","Wrong external economics");
  pair.push({r,row,state:[state(h),state(m)]});
  results.push({makers:n,mode,hybridElf:r.hybridBuild,manifestElf:r.manifestBuild,hybrid:h.metrics,manifest:m.metrics,
   finalLamports:{hybrid:h.footprint.lamports,manifest:m.footprint.lamports},rejections:h.rejections,
   settlementRatio:h.metrics.settlementComputeUnits/m.metrics.settlementComputeUnits});
 }
 const a=pair[0];
 fail(new Set(pair.map(x=>x.r.hybridBuild.elfSha256)).size===pair.length,"Repeated candidate ELF");
 for(const b of pair.slice(1))fail(a.r.manifestBuild.elfSha256===b.r.manifestBuild.elfSha256&&
 eq(a.state,b.state)&&eq(a.row.makerOwners,b.row.makerOwners)&&a.row.taker===b.row.taker&&
 a.row.baseMint===b.row.baseMint&&a.row.quoteMint===b.row.quoteMint&&
 ["hybrid","manifest"].every(k=>eq(a.row[k].walletKeys,b.row[k].walletKeys)&&
 eq(a.row[k].receipts.map(x=>[x.stage,x.opcode,x.packetBytes-(k==="hybrid"&&b.r.mode==="speed-compact"?(x.stage==="execute"?66:x.stage==="payout"?33:0):0),x.feeLamports]),b.row[k].receipts.map(x=>[x.stage,x.opcode,x.packetBytes,x.feeLamports]))),"Size/speed fixture or state mismatch");
 const compact=pair.find(x=>x.r.mode==="speed-compact"),reference=pair.find(x=>x.r.mode==="speed-fast");
 fail(compact.row.hybrid.metrics.settlementPacketBytesTotal===reference.row.hybrid.metrics.settlementPacketBytesTotal-66-33*n,"Unexpected compact packet savings");

}
console.log(JSON.stringify({scope:"research only: signed integrated ASK full fill; not M86 acceptance",head,run,results},null,2));
