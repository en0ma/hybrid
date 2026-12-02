import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import {summarizeBatchTrials} from "./m86-batch-trial-stats.mjs";
const [root,run,head,nArg]=process.argv.slice(2),n=Number(nArg);
if(n!==2&&n!==20)throw Error("Expected two or twenty trials");
const script=fileURLToPath(new URL("./m86-audit-batch.mjs",import.meta.url));
const trials=Array.from({length:n},(_,i)=>JSON.parse(execFileSync(process.execPath,[script,root,run,head,String(i)],{encoding:"utf8",maxBuffer:32*1024*1024})));
if(trials.some((t,i)=>t.head!==head||t.run!==run||t.trial!==i))throw Error("Wrong trial identity");
console.log(JSON.stringify({scope:"Combined initialization and additive signed batch full-fill distribution; not M86 acceptance",head,run,trialsPerConfiguration:n,percentileMethod:"median midpoint; p95 nearest rank",...summarizeBatchTrials(trials,n),unmeasured:["partial/stress/two-market batched distributions","mixed asset/epoch/live LP signed batches","independent review",...(n===2?["20-trial sample"]:[])]},null,2));
