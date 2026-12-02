import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {validateDirectDiagnostic,MANIFEST_PIN} from "./m84-metrics.mjs";
const [root,run,head]=process.argv.slice(2);
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const files=dir=>readdirSync(dir,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(dir,e.name)):[join(dir,e.name)]);
const reports={};
for(const mode of ["control","combined","combined-speed"]){
 const paths=files(join(root,"m86-full-speed-"+mode+"-"+run)).filter(p=>p.endsWith("/m84-empirical.json"));
 fail(paths.length===1,"Expected one evidence report for "+mode);
 const r=JSON.parse(readFileSync(paths[0],"utf8"));
 fail(r.complete===true&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.fixtureTrial===0&&
  r.selectedMakers?.join(",")==="1"&&r.toolchain.runner===run&&
  r.instrumented!==true,"Wrong run identity "+mode);
 validateDirectDiagnostic(r.cases[0]);
 reports[mode]=r;
}
const c=reports.control,base=c.cases[0],bv=base.directDiagnostic;
const eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
for(const mode of ["combined","combined-speed"]){
 const r=reports[mode],row=r.cases[0],v=row.directDiagnostic;
 fail(r.manifestBuild.elfSha256===c.manifestBuild.elfSha256&&
  r.hybridBuild.elfSha256!==c.hybridBuild.elfSha256&&
  ["node","solana","rust","surfpool","surfpoolBinarySha256","arch"].every(k=>r.toolchain[k]===c.toolchain[k]),"Build/toolchain mismatch");
 fail(eq(row.makerOwners,base.makerOwners)&&row.taker===base.taker&&row.baseMint===base.baseMint&&row.quoteMint===base.quoteMint&&
  row.hybrid.market===base.hybrid.market&&row.manifest.market===base.manifest.market&&
  v.market===bv.market&&v.baseMint===bv.baseMint&&v.quoteMint===bv.quoteMint&&eq(v.walletKeys,bv.walletKeys),"Fixture identity differs");
 const state=f=>f.accounts.map(a=>({address:a.address,owner:a.owner,bytes:a.bytes,lamports:a.lamports}));
 fail(eq(state(v.preTradeFootprint),state(bv.preTradeFootprint))&&eq(state(v.footprint),state(bv.footprint))&&
  eq(v.preSettlementWallets,bv.preSettlementWallets)&&eq(v.finalWallets,bv.finalWallets)&&
  eq(v.finalVaults,bv.finalVaults)&&v.protocolFeeQuoteAtoms===bv.protocolFeeQuoteAtoms,"State/economics differ");
 if(r.genesis===c.genesis)fail(eq(v.footprint.accounts.map(a=>a.dataSha256),bv.footprint.accounts.map(a=>a.dataSha256)),"Final state bytes differ");
 fail(eq(v.receipts.map(x=>[x.stage,x.opcode,x.packetBytes,x.feeLamports]),bv.receipts.map(x=>[x.stage,x.opcode,x.packetBytes,x.feeLamports])),"Receipt roster/cost differs");
}
const metrics=Object.fromEntries(Object.entries(reports).map(([mode,r])=>[mode,{
 elf:r.hybridBuild,genesis:r.genesis,direct:r.cases[0].directDiagnostic.metrics,
 manifest:r.cases[0].manifest.metrics,profiles:r.cases[0].directDiagnostic.cuProfiles??null
}]));
console.log(JSON.stringify({scope:"isolated research only; no competitive acceptance",head,run,market:bv.market,metrics,
 combinedSettlementSavingsCU:metrics.control.direct.settlementComputeUnits-metrics.combined.direct.settlementComputeUnits,
 speedIncrementSavingsCU:metrics.combined.direct.settlementComputeUnits-metrics["combined-speed"].direct.settlementComputeUnits,
 bytecodeBudget:458752,overBudget:Object.fromEntries(Object.entries(metrics).map(([mode,v])=>[mode,v.elf.elfBytes>458752]))},null,2));
