// Usage: node src/m86-distribution-cli.mjs <head> <directory-of-100-json-reports>
// Read-only local aggregation; never consumes a precomputed summary as input.
import {readdir,readFile} from "node:fs/promises";
import {join} from "node:path";
import {aggregateOfflineTrials} from "./m86-distribution.mjs";
async function main(){
 if(process.argv.length!==4)throw Error("Expected exact head and raw report directory");
 const [, ,hybridCommit,dir]=process.argv;
 const entries=(await readdir(dir,{withFileTypes:true})).filter(x=>x.isFile()&&x.name.endsWith(".json")).sort((a,b)=>a.name.localeCompare(b.name));
 if(entries.length!==100)throw Error("Expected exactly 100 JSON reports");
 const reports=await Promise.all(entries.map(async e=>JSON.parse(await readFile(join(dir,e.name),"utf8"))));
 const summary=aggregateOfflineTrials(reports,{hybridCommit});
 console.log(JSON.stringify(summary,null,2));
 if(!summary.measuredGatesPass)process.exitCode=2;
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
