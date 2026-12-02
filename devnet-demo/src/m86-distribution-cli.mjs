// Usage: node src/m86-distribution-cli.mjs <head> <directory-of-100-json-reports> <CI-run-id>
// Read-only local aggregation; never consumes a precomputed summary as input.
import {readdir,readFile} from "node:fs/promises";
import {join} from "node:path";
import {aggregateOfflineTrials} from "./m86-distribution.mjs";
async function main(){
 if(process.argv.length!==5)throw Error("Expected exact head, raw report directory and CI run ID");
 const [, ,hybridCommit,dir,runId]=process.argv;
 const entries=(await readdir(dir,{withFileTypes:true})).filter(x=>x.isFile()&&x.name.endsWith(".json")).sort((a,b)=>a.name.localeCompare(b.name));
 if(entries.length!==100)throw Error("Expected exactly 100 JSON reports");
 const reports=await Promise.all(entries.map(async e=>{
  const match=/^(1|8|2|4|5)-(0|[1-9]|1[0-9])\.json$/.exec(e.name);
  if(!match)throw Error("Unexpected case/trial artifact filename");
  const report=JSON.parse(await readFile(join(dir,e.name),"utf8"));
  if(report.selectedMakers?.[0]!==Number(match[1])||report.fixtureTrial!==Number(match[2]))
   throw Error("Artifact filename does not match report case/trial");
  return report;
 }));
 const summary=aggregateOfflineTrials(reports,{hybridCommit,runId});
 console.log(JSON.stringify(summary,null,2));
 if(!summary.measuredGatesPass)process.exitCode=2;
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
