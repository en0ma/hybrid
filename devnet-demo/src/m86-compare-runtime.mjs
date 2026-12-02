import {readFileSync} from "node:fs";
import {join} from "node:path";
const [root,run,head]=process.argv.slice(2),modes=["control","pinocchio","speed","pinocchio-cached","pinocchio-hot","pinocchio-hot-speed"];
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const reports=modes.map(mode=>JSON.parse(readFileSync(join(root,"m86-runtime-"+mode+"-"+run,"m86-runtime-probe.json"),"utf8")));
const c=reports[0],names=["overdraw","substituted-maker","unsigned-maker","frozen-destination","quote-payout","base-payout"];
for(const [i,r] of reports.entries()){
 fail(r.complete&&r.mode===modes[i]&&r.run===run&&r.head===head&&eq(r.toolchain,c.toolchain)&&eq(r.initial,c.initial)&&eq(r.final,c.final),"Wrong fixture or build identity");
 fail(eq(r.receipts.map(x=>x.name),names)&&new Set(r.receipts.map(x=>x.signature)).size===names.length&&
  r.receipts.every((x,j)=>eq(x.after,c.receipts[j].after)&&eq(x.error,c.receipts[j].error)&&
   x.packetBytes===c.receipts[j].packetBytes&&x.feeLamports===c.receipts[j].feeLamports&&
   x.opcode===14&&Number.isSafeInteger(x.computeUnits)&&x.computeUnits>0),"Receipt or rollback mismatch");
}
fail(new Set(reports.map(r=>r.elfSha256)).size===modes.length,"Wrong ELF identity");
for(const r of reports){
 const speedy=["speed","pinocchio-hot-speed"].includes(r.mode);
 fail(r.configSha256===(speedy?reports[2].configSha256:c.configSha256)&&(!speedy||r.configSha256!==c.configSha256),"Wrong compiler config");
}
console.log(JSON.stringify({scope:c.scope,head,run,results:reports.map(r=>({mode:r.mode,elfBytes:r.elfBytes,elfSha256:r.elfSha256,configSha256:r.configSha256,lockSha256:r.lockSha256,
 cu:Object.fromEntries(r.receipts.map(x=>[x.name,x.computeUnits]))}))},null,2));
