import {readFileSync,readdirSync} from "node:fs";
import {join} from "node:path";
const [root,run,head]=process.argv.slice(2),modes=["speed-fast","speed-compact"];
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const files=d=>readdirSync(d,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(d,e.name)):[join(d,e.name)]);
const reports=modes.map(mode=>{const paths=files(join(root,"m86-hot-bid-"+mode+"-"+run)).filter(x=>x.endsWith("/m86-hot-bid.json"));fail(paths.length===1,"Missing unique report");return JSON.parse(readFileSync(paths[0],"utf8"));});
const a=reports[0],stage=["initialize","initialize","initialize","initialize","deposit","place","initialize","deposit","place","deposit","place","execute","cancel","execute","cancel","payout","payout","payout"];
const ops=[18,18,47,12,13,8,12,13,8,13,6,49,9,49,7,14,14,14];
const rejects=["crossed-ask","locked-quote","minimum-quote","swapped-vaults","wrong-mint","frozen-outgoing","stale-cancel"];
for(const [i,r] of reports.entries()){
 fail(r.complete===true&&!r.error&&!r.pendingAttempt&&r.head===head&&r.run===run&&r.mode===modes[i]&&r.kind==="m86-integrated-bid-feature-regression"&&eq(r.toolchain,a.toolchain),"Wrong report");
 fail(eq(r.receipts.map(x=>x.stage),stage)&&eq(r.receipts.map(x=>x.opcode),ops)&&eq(r.rejections.map(x=>x.name),rejects),"Missing stage evidence");
 fail(r.rejections.every(x=>/^[0-9a-f]{64}$/.test(x.rollbackSha256))&&r.rejections[5].late===true&&new Set([...r.receipts,...r.rejections].map(x=>x.signature)).size===25,"Missing rollback or reused receipt");
 fail(eq(r.finalWallets,[{base:"1000000050",quote:"999999950"},{base:"1000000198",quote:"999999800"},{base:"999999750",quote:"1000000250"}])&&eq(r.finalVaults,{base:"2",quote:"0"}),"Wrong final economics");
 fail(["market","actors","walletKeys","mints","vaults"].every(k=>eq(r[k],a[k]))&&eq(r.footprint.accounts,a.footprint.accounts),"Different final state or identity");
 fail(r.receipts.every((x,j)=>Number.isSafeInteger(x.computeUnits)&&x.computeUnits>0&&x.feeLamports===a.receipts[j].feeLamports&&x.packetBytes===a.receipts[j].packetBytes-(i===1?(x.stage==="execute"?66:x.stage==="payout"?33:0):0)),"Wrong packet/fee evidence");
}
fail(a.build.elfSha256!==reports[1].build.elfSha256,"Repeated ELF");
console.log(JSON.stringify({scope:"BID feature regression only; not Manifest comparison",head,run,results:reports.map(r=>({mode:r.mode,build:r.build,executeCU:r.receipts.filter(x=>x.stage==="execute").map(x=>x.computeUnits),payoutCU:r.receipts.filter(x=>x.stage==="payout").map(x=>x.computeUnits),settlementCU:r.receipts.filter(x=>["execute","payout"].includes(x.stage)).reduce((n,x)=>n+x.computeUnits,0),allCU:r.receipts.reduce((n,x)=>n+x.computeUnits,0),rejections:r.rejections,footprint:r.footprint}))},null,2));
