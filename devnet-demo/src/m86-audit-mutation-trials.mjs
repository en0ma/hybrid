import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import {summarizeMutationTrials} from "./m86-mutation-trials.mjs";
const [root,run,head,nArg]=process.argv.slice(2),n=Number(nArg),fail=(ok,msg)=>{if(!ok)throw Error(msg);};
fail(n===2||n===20,"Incomplete sample");
const rows=[];
for(const workload of ["partial","stress"]){
 const script=fileURLToPath(new URL("./m86-audit-"+workload+".mjs",import.meta.url));
 const trials=Array.from({length:n},(_,i)=>{
  const r=JSON.parse(execFileSync(process.execPath,[script,root,run,head,String(i)],{encoding:"utf8",maxBuffer:16*1024*1024}));
  fail(r.head===head&&r.run===run&&r.trial===i&&r.results.length===2,"Wrong audited identity");
  return r;
 });
 for(const mode of ["integrated-eager","integrated-lazy"]){
  const cases=trials.map(t=>{const a=t.results.filter(x=>x.mode===mode);fail(a.length===1,"Missing unique mode");return {...a[0],trial:t.trial};});
  rows.push(summarizeMutationTrials(cases,n,workload,mode));
 }
}
console.log(JSON.stringify({scope:"Randomized partial and adverse-price stress diagnostic; not five-workload acceptance",head,run,trialsPerConfiguration:n,percentileMethod:"median midpoint; p95 nearest rank",rows,unmeasured:["three other original workloads","full feature and independent security acceptance",...(n===2?["20-trial sample"]:[])]},null,2));
