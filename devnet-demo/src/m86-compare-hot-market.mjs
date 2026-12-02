import {readFileSync} from "node:fs";
import {join} from "node:path";
const [root,run,head]=process.argv.slice(2),modes=["integrated","integrated-speed","integrated-signed","integrated-signed-speed"];
const fail=(ok,msg)=>{if(!ok)throw Error(msg);},eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const reports=modes.map(mode=>JSON.parse(readFileSync(join(root,"m86-hot-market-"+mode+"-"+run,"m86-runtime-probe.json"),"utf8")));
const names=["overdraw","substituted-maker","unsigned-maker","frozen-destination","stale-generation","wrong-seat","invalid-index","quote-payout","base-payout"];
for(const [i,r] of reports.entries()){
 const c=reports[i<2?0:2];
 fail(r.complete&&r.mode===modes[i]&&r.run===run&&r.head===head&&eq(r.toolchain,c.toolchain)&&eq(r.initial,c.initial)&&eq(r.final,c.final),"Wrong fixture or build identity");
 if(i>=2){
 const setupNames=r.setup.map(x=>x.name);
 fail(r.setup.length===10&&setupNames[0].startsWith("vault-")&&setupNames[1].startsWith("vault-")&&
 eq(setupNames.slice(2),["market-init","replayed-init","claim-maker","duplicate-owner","occupied-seat","claim-other","deposit-0","deposit-1"])&&
 eq(r.setup.map(x=>[x.name,x.opcode,x.error,x.packetBytes,x.feeLamports]),c.setup.map(x=>[x.name,x.opcode,x.error,x.packetBytes,x.feeLamports]))&&
 new Set([...r.setup,...r.receipts].map(x=>x.signature)).size===r.setup.length+r.receipts.length,"Setup receipt mismatch");
 }else fail(r.setup.length===0,"Unexpected setup");
 fail(eq(r.receipts.map(x=>x.name),names)&&new Set(r.receipts.map(x=>x.signature)).size===names.length&&
  r.receipts.every((x,j)=>eq(x.after,c.receipts[j].after)&&eq(x.error,c.receipts[j].error)&&
  x.packetBytes===c.receipts[j].packetBytes&&x.feeLamports===c.receipts[j].feeLamports&&x.opcode===14&&Number.isSafeInteger(x.computeUnits)&&x.computeUnits>0),"Receipt or rollback mismatch");
}
fail(reports[0].elfSha256!==reports[1].elfSha256&&reports[0].configSha256!==reports[1].configSha256&&reports[0].elfSha256===reports[2].elfSha256&&reports[1].elfSha256===reports[3].elfSha256,"Wrong ELF or compiler configuration");
console.log(JSON.stringify({scope:"separate seeded liability and signed setup experiments",head,run,results:reports.map(r=>({mode:r.mode,elfBytes:r.elfBytes,
 elfSha256:r.elfSha256,setupCU:Object.fromEntries(r.setup.map(x=>[x.name,x.computeUnits])),cu:Object.fromEntries(r.receipts.map(x=>[x.name,x.computeUnits])),
 packetBytes:Object.fromEntries(r.receipts.map(x=>[x.name,x.packetBytes]))}))},null,2));
