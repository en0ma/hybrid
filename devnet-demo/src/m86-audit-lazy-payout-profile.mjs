// Instrumented diagnostics only. Never mix these totals with uninstrumented M86 acceptance.
import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
import {validateFullFillPair,MANIFEST_PIN} from "./m84-metrics.mjs";
const [root,run,head]=process.argv.slice(2);
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const rows=[];
for(const makers of [1,8]){
 const matches=files(join(root,"m86-lazy-payout-profile-"+makers+"-"+run)).filter(x=>x.endsWith("/m86-competitive-reentry.json"));
 fail(matches.length===1,"Missing unique profile artifact");
 const r=JSON.parse(readFileSync(matches[0],"utf8"));
 fail(r.complete===true&&!r.error&&r.instrumented===true&&r.hybridCommit===head&&r.manifestCommit===MANIFEST_PIN&&r.toolchain.runner===run&&r.mode==="integrated-lazy"&&r.selectedMakers.join(",")===String(makers)&&r.cases.length===1,"Wrong profile identity");
 const row=r.cases[0],h=row.hybrid;
 validateFullFillPair(row);
 const claims=h.receipts.filter(x=>x.stage==="payout"&&x.opcode===52);
 const profiles=h.cuProfiles??[];
 fail(claims.length===makers&&profiles.length===makers,"Missing claim measurements");
 const sections=["calibration","input","journal_pool","vault_auth","accounting","signer_seeds","token_cpi","post_vaults"];
 for(let i=0;i<makers;i++){
  const p=profiles[i],receipt=claims[i];
  fail(p.opcode===52&&p.signature===receipt.signature&&p.totalCU===receipt.computeUnits&&p.market===h.market,"Profile receipt mismatch");
  fail(p.intervals.map(x=>x.section).join(",")===sections.join(",")&&p.intervals.every(x=>Number.isSafeInteger(x.inclusiveCU)&&x.inclusiveCU>=0),"Incomplete profile intervals");
  fail(p.intervals.reduce((n,x)=>n+x.inclusiveCU,0)===p.instrumentedSpanCU&&p.instrumentedSpanCU+p.outsideSpanCU===p.totalCU&&p.nestedTokenCU.length===1&&p.nestedTokenCU[0]>0,"Invalid profile totals");
 }
 rows.push({makers,hybridElf:r.hybridBuild,claimProfiles:profiles.map((p,i)=>({claim:i+1,totalCU:p.totalCU,sections:p.intervals,nestedTokenCU:p.nestedTokenCU[0],outsideSpanCU:p.outsideSpanCU})),sectionTotals:Object.fromEntries(sections.map(section=>[section,profiles.reduce((n,p)=>n+p.intervals.find(x=>x.section===section).inclusiveCU,0)])),totalClaimCU:profiles.reduce((n,p)=>n+p.totalCU,0)});
}
console.log(JSON.stringify({scope:"INSTRUMENTED diagnostic only; inclusive marker costs are not subtracted; no competitive acceptance",head,run,rows},null,2));
