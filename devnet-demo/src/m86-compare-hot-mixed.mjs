import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
const [root,run,head]=process.argv.slice(2),modes=["speed-fast","speed-compact"];
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const reports=modes.map(mode=>{const paths=files(join(root,"m86-hot-mixed-"+mode+"-"+run)).filter(x=>x.endsWith("/m86-hot-mixed.json"));fail(paths.length===1,"Missing unique report");return JSON.parse(readFileSync(paths[0],"utf8"));});
const a=reports[0],stage=["initialize","initialize","initialize",...Array.from({length:2},()=>["initialize","deposit","deposit"]).flat(),"place","place","place","execute","place","execute","cancel","cancel",...Array(6).fill("payout")];
const ops=[18,18,47,12,13,13,12,13,13,53,53,6,57,8,58,54,54,52,52,14,14,14,14];
const rejects=["range-wrong-owner","range-swapped","range-invalid","range-unfunded","range-duplicate","buy-bypass","buy-depth","buy-max-input","buy-min-output","buy-swapped","buy-wrong-mint","buy-frozen","sell-bypass","sell-depth","sell-max-input","sell-min-output","sell-swapped","sell-wrong-mint","sell-frozen","redeem-wrong-owner","redeem-replay","claim-replay"];
for(const [i,r] of reports.entries()){
 fail(r.complete===true&&!r.error&&!r.pendingAttempt&&r.head===head&&r.run===run&&r.mode===modes[i]&&r.kind==="m86-integrated-mixed-feature-regression"&&eq(r.toolchain,a.toolchain),"Wrong report");
 fail(eq(r.receipts.map(x=>x.stage),stage)&&eq(r.receipts.map(x=>x.opcode),ops)&&eq(r.rejections.map(x=>x.name),rejects),"Missing stage evidence");
 fail(r.rejections.every(x=>/^[0-9a-f]{64}$/.test(x.rollbackSha256))&&r.rejections.every(x=>x.late===(x.name==="buy-frozen"||x.name==="sell-frozen"))&&new Set([...r.receipts,...r.rejections].map(x=>x.signature)).size===ops.length+rejects.length,"Missing rollback or reused receipt");
 fail(eq(r.finalWallets,[{"base":"999999903","quote":"1000000099"},{"base":"1000000103","quote":"999999599"},{"base":"999999993","quote":"1000000301"}])&&eq(r.finalVaults,{base:"1",quote:"1"})&&eq(r.passiveOut,["94","103"]),"Wrong final economics");
 fail(r.receipts.filter(x=>[57,58].includes(x.opcode)).every(x=>x.aggregateCpis===2),"Missing aggregate CPI proof");
 fail(eq(r.rejections.map(x=>[x.name,x.error,x.rollbackSha256]),a.rejections.map(x=>[x.name,x.error,x.rollbackSha256])),"Negative state or error differs");
 fail(["market","actors","walletKeys","mints","vaults"].every(k=>eq(r[k],a[k]))&&eq(r.footprint.accounts,a.footprint.accounts),"Different final state or identity");
 fail(r.receipts.every((x,j)=>Number.isSafeInteger(x.computeUnits)&&x.computeUnits>0&&x.feeLamports===a.receipts[j].feeLamports&&x.packetBytes===a.receipts[j].packetBytes-(i===1?(x.stage==="execute"?66:x.stage==="payout"?33:0):0)),"Wrong packet/fee evidence");
}
fail(a.build.elfSha256!==reports[1].build.elfSha256,"Repeated ELF");
console.log(JSON.stringify({scope:"Atomic mixed BUY/SELL feature regression only; not Manifest comparison",head,run,results:reports.map(r=>({mode:r.mode,build:r.build,executeCU:r.receipts.filter(x=>x.stage==="execute").map(x=>x.computeUnits),payoutCU:r.receipts.filter(x=>x.stage==="payout").map(x=>x.computeUnits),settlementCU:r.receipts.filter(x=>["execute","payout"].includes(x.stage)).reduce((n,x)=>n+x.computeUnits,0),allCU:r.receipts.reduce((n,x)=>n+x.computeUnits,0),rejections:r.rejections,footprint:r.footprint}))},null,2));
