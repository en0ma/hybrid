// Separate two-trial diagnostic, never mixed with M87 serial distribution.
import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {MANIFEST_PIN,validateFullFillPair} from "./m84-metrics.mjs";
import {stats} from "./m86-batch-trial-stats.mjs";
import {PublicKey} from "@solana/web3.js";
import {createHash} from "node:crypto";
import {recordReceiptIdentity} from "./m87-setup-identity.mjs";
const [root,run,head]=process.argv.slice(2);
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const pos=x=>Number.isSafeInteger(x)&&x>0;
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const budget=JSON.parse(readFileSync(new URL("../../ci/bytecode-budgets.json",import.meta.url)))["hybrid_program.so"];
const rows=[];let builds,toolchain;
const signatures=new Map();
for(const n of [1,8])for(const trial of [0,1]){
 let base;
 for(const variant of ["serial","bundled","seeded"]){
  const bundled=variant!=="serial",seeded=variant==="seeded";
  const paths=files(join(root,"m87-setup-"+variant+"-"+n+"-t"+trial+"-"+run)).filter(x=>x.endsWith("/m86-competitive-reentry.json"));
  fail(paths.length===1,"Missing unique raw report");
  const r=JSON.parse(readFileSync(paths[0],"utf8"));
  fail(r.complete===true&&!r.error&&!r.instrumented&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.mode==="integrated-lazy"&&r.network==="offline-surfpool"&&r.fixtureScheme==="m86-offline-v1"&&r.fixtureTrial===trial&&r.toolchain.runner===run&&eq(r.selectedMakers,[n])&&r.cases.length===1&&r.kind===(seeded?"m87-seeded-vaults":bundled?"m87-bundled-setup":"m86-competitive-reentry"),"Incorrect evidence identity");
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
    const vaults=p.receipts.slice(0,2),setup=p.seededVaultSetup;
    fail(vaults.every((x,i)=>x.stage==="initialize"&&x.opcode===18&&x.signerCount===(seeded?1:2)&&x.vaultAddress===p.footprint.accounts[i+1].address&&typeof x.feePayer==="string")&&vaults[0].feePayer===vaults[1].feePayer,"Invalid vault setup receipt");
    if(seeded){
     const token=new PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
     const digest=createHash("sha256").update(new PublicKey(p.market).toBuffer()).digest("hex").slice(0,20);
     fail(setup?.base===vaults[0].feePayer&&eq(setup.seeds,["m87-base-"+digest,"m87-quote-"+digest])&&eq(setup.addresses,vaults.map(x=>x.vaultAddress)),"Wrong seeded vault domain");
     for(let i=0;i<2;i++)fail((await PublicKey.createWithSeed(new PublicKey(setup.base),setup.seeds[i],token)).toBase58()===setup.addresses[i],"Invalid seeded vault address");
    }else fail(!setup,"Unexpected seeded setup");
    fail(p.rejections.map(x=>x.name).join(",")==="price-limit,swapped-vaults,wrong-mint,frozen-outgoing"&&p.rejections.every(x=>x.opcode===50&&/^[a-f0-9]{64}$/.test(x.rollbackSha256)),"Missing trade rollback");
    const q=p.setupRejection;
    fail(bundled?!!q&&eq(q.opcodes,ops)&&q.maker===row.makerOwners[0]&&q.signerCount===1&&eq(q.error,{InstructionError:[3,"InvalidSeeds"]})&&/^[a-f0-9]{64}$/.test(q.rollbackSha256):!q,"Missing late setup rollback");
   }
   for(const x of [...p.receipts,...(p.rejections??[]),...(p.setupRejection?[p.setupRejection]:[])]){
    fail(typeof x.signature==="string"&&x.signature.length>0&&pos(x.slot)&&pos(x.computeUnits)&&pos(x.packetBytes)&&x.packetBytes<=1232&&pos(x.feeLamports),"Invalid receipt");
    recordReceiptIdentity(signatures,x,{n,trial,variant,protocol:isHybrid?"hybrid":"manifest"});
   }
  }
  const cost=p=>({transactions:p.receipts.length,fees:p.receipts.reduce((a,x)=>a+x.feeLamports,0),bytes:p.receipts.reduce((a,x)=>a+x.packetBytes,0),maxPacket:Math.max(...p.receipts.map(x=>x.packetBytes)),lifecycleCU:p.metrics.allComputeUnits,settlementCU:p.metrics.settlementComputeUnits,rent:p.footprint.lamports,setupRejection:p.setupRejection??null});
  rows.push({makers:n,trial,variant,hybrid:cost(h),manifest:cost(m)});
 }
}
const summary=[];
for(const makers of [1,8])for(const variant of ["serial","bundled","seeded"]){
 const group=rows.filter(x=>x.makers===makers&&x.variant===variant);
 const costs=Object.fromEntries(["hybrid","manifest"].map(side=>[side,Object.fromEntries(["transactions","fees","bytes","maxPacket","lifecycleCU","settlementCU","rent"].map(k=>[k,stats(group.map(x=>x[side][k]))]))]));
 summary.push({makers,variant,costs});
}
console.log(JSON.stringify({scope:"Paired maker bundling and seeded Hybrid vault setup, two trials; not acceptance",head,run,builds,toolchain,rows,summary,releaseAccepted:false},null,2));
