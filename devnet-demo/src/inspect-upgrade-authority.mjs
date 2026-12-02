#!/usr/bin/env node
// Read-only policy observation. No private keys, signing, or deployment.
import {readFile} from "node:fs/promises";
import * as web3 from "@solana/web3.js";
import {createSolanaSettlementAdapter} from "../../sdk/src/settlement-solana.mjs";
import {inspectUpgradeAuthority} from "../../sdk/src/upgrade-authority.mjs";
async function main(){
 if(process.argv.length!==3)throw Error("Usage: node src/inspect-upgrade-authority.mjs <trusted-policy.json>");
 const url=new URL(process.env.SOLANA_RPC_URL??"");
 if(!["https:","http:"].includes(url.protocol)||url.username||url.password||url.hash||
   (url.protocol==="http:"&&url.hostname!=="127.0.0.1"))throw Error("Require HTTPS RPC or loopback HTTP");
 const policy=JSON.parse(await readFile(process.argv[2],"utf8"));
 const boundedFetch=(input,init)=>fetch(input,{...init,redirect:"error",signal:AbortSignal.timeout(10000)});
 const rpc=new web3.Connection(url.href,{commitment:"finalized",disableRetryOnRateLimit:true,fetch:boundedFetch});
 const observation=await inspectUpgradeAuthority(rpc,{adapter:createSolanaSettlementAdapter(web3),policy});
 console.log(JSON.stringify(observation,null,2));
}
// Deliberately do not log arbitrary RPC errors, which can embed endpoint credentials.
main().catch(()=>{console.error("Deployment observation failed; check trusted policy, RPC identity, finality, authority and ELF.");process.exitCode=1;});
