// Separate two-trial diagnostic, never mixed with M87 serial distribution.
import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {MANIFEST_PIN,validateFullFillPair} from "./m84-metrics.mjs";
import {stats} from "./m86-batch-trial-stats.mjs";
const [root,run,head]=process.argv.slice(2);
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const pos=x=>Number.isSafeInteger(x)&&x>0;
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const budget=JSON.parse(readFileSync(new URL("../../ci/bytecode-budgets.json",import.meta.url)))["hybrid_program.so"];
const rows=[];let builds,toolchain;
const signatures=new Set();
for(const n of [1,8])for(const trial of [0,1]){
 let base;
 for(const variant of ["serial","bundled"]){
  const bundled=variant==="bundled";
  const paths=files(join(root,"m87-setup-"+variant+"-"+n+"-t"+trial+"-"+run)).filter(x=>x.endsWith("/m86-competitive-reentry.json"));
  fail(paths.length===1,"Missing unique raw report");
  const r=JSON.parse(readFileSync(paths[0],"utf8"));
  fail(r.complete===true&&!r.error&&!r.instrumented&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.mode==="integrated-lazy"&&r.network==="offline-surfpool"&&r.fixtureScheme==="m86-offline-v1"&&r.fixtureTrial===trial&&r.toolchain.runner===run&&eq(r.selectedMakers,[n])&&r.cases.length===1&&r.kind===(bundled?"m87-bundled-setup":"m86-competitive-reentry"),"Incorrect evidence identity");
  const b=[r.hybridBuild,r.manifestBuild],tc=Object.fromEntries(["node","solana","rust","surfpool","surfpoolBinarySha256","arch"].map(k=>[k,r.toolchain[k]]));
  fail(b.every(x=>/^[a-f0-9]{64}$/.test(x.elfSha256)&&pos(x.elfBytes))&&b[0].elfBytes<=budget&&Object.values(tc).every(x=>typeof x==="string"&&x.length>0),"Invalid build");
  if(!builds){builds=b;toolchain=tc;}else fail(eq(builds,b)&&eq(toolchain,tc),"Mixed ELF/runtime");
  const row=r.cases[0],h=row.hybrid,m=row.manifest;
  validateFullFillPair(row);
  fail(row.makers===n&&row.makerOwners.length===n&&h.layout===6&&h.market!==m.market&&!h.pendingAttempt&&!m.pendingAttempt,"Incorrect lifecycle");
  const fixture=[row.makerOwners,row.taker,row.baseMint,row.quoteMint,h.market,m.market,h.walletKeys,m.walletKeys,h.finalWallets,m.finalWallets,h.finalVaults,m.finalVaults,h.footprint.bytes,m.footprint.bytes,h.footprint.lamports,m.footprint.lamports];
  if(!base)base=fixture;else fail(eq(base,fixture),"Changed fixture/economics");
  for(const [p,isHybrid] of [[h,true],[m,false]]){
   const prefix=isHybrid?[18,18,47]:[0],ops=isHybrid?[12,13,6]:[1,2,6];
   const sequence=[...prefix,...Array.from({length:n},()=>bundled?[ops[0]]:ops).flat(),isHybrid?50:4,...Array(n).fill(isHybrid?52:3)];
   fail(eq(p.receipts.map(x=>x.opcode),sequence),"Wrong signed instruction sequence");
   const setup=p.receipts.filter(x=>x.stage==="maker-setup");
   fail(setup.length===(bundled?n:0)&&setup.every((x,i)=>eq(x.opcodes,ops)&&x.maker===row.makerOwners[i]&&x.signerCount===1&&pos(x.totalInstructionMetas)),"Wrong maker bundle evidence");
   fail(p.receipts.filter(x=>x.stage==="execute").length===1&&p.receipts.filter(x=>x.stage==="payout").length===n,"Missing payout lifecycle");
   if(isHybrid){
    fail(p.rejections.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&p.rejections.every(x=>x.opcode===50&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing trade rollback");
    const q=p.setupRejection;
    fail(bundled?!!q&&eq(q.opcodes,ops)&&q.maker===row.makerOwners[0]&&q.signerCount===1&&eq(q.error,{InstructionError:[3,"InvalidSeeds"]})&&/^[a-f0-9]{64}$/.test(q.rollbackSha256):!q,"Missing late setup rollback");
   }
   for(const x of [...p.receipts,...(p.rejections??[]),...(p.setupRejection?[p.setupRejection]:[])]){
    fail(typeof x.signature==="string"&&x.signature.length>0&&!signatures.has(x.signature)&&pos(x.slot)&&pos(x.computeUnits)&&pos(x.packetBytes)&&x.packetBytes<=1232&&pos(x.feeLamports),"Invalid or reused receipt");signatures.add(x.signature);
   }
  }
  const cost=p=>({transactions:p.receipts.length,fees:p.receipts.reduce((a,x)=>a+x.feeLamports,0),bytes:p.receipts.reduce((a,x)=>a+x.packetBytes,0),maxPacket:Math.max(...p.receipts.map(x=>x.packetBytes)),lifecycleCU:p.metrics.allComputeUnits,settlementCU:p.metrics.settlementComputeUnits,rent:p.footprint.lamports,setupRejection:p.setupRejection??null});
  rows.push({makers:n,trial,variant,hybrid:cost(h),manifest:cost(m)});
 }
}
const summary=[];
for(const makers of [1,8])for(const variant of ["serial","bundled"]){
 const group=rows.filter(x=>x.makers===makers&&x.variant===variant);
 const costs=Object.fromEntries(["hybrid","manifest"].map(side=>[side,Object.fromEntries(["transactions","fees","bytes","maxPacket","lifecycleCU","settlementCU","rent"].map(k=>[k,stats(group.map(x=>x[side][k]))]))]));
 summary.push({makers,variant,costs});
}
console.log(JSON.stringify({scope:"Paired maker setup bundling, both protocols, two trials; not acceptance",head,run,builds,toolchain,rows,summary,releaseAccepted:false},null,2));
