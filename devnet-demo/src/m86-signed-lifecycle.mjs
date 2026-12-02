// Keep the signed-market lifecycle diagnostic distinct from M84 primary data.
import {validateFullFillPair} from "./m84-metrics.mjs";
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const sum=(rows,key)=>rows.reduce((n,x)=>n+x[key],0);
function costs(receipts){
 fail(receipts.every(r=>["computeUnits","packetBytes","feeLamports"].every(k=>Number.isSafeInteger(r[k])&&r[k]>0)),
  "Missing metered lifecycle receipt");
 return {transactionCount:receipts.length,computeUnits:sum(receipts,"computeUnits"),
  packetBytes:sum(receipts,"packetBytes"),feeLamports:sum(receipts,"feeLamports")};
}
export function summarizeSignedFullFill(pair,primary){
 validateFullFillPair(pair);
 const h=pair.hybrid,m=pair.manifest,s=h.signedSetup;
 fail(pair.name==="signed-one-maker-full-fill-diagnostic"&&pair.makers===1&&
  pair.makerOwners?.join(",")===primary.makerOwners?.join(",")&&pair.taker===primary.taker&&
  new Set([pair.baseMint,pair.quoteMint,primary.baseMint,primary.quoteMint]).size===4,
  "Signed pair fixture scope mismatch");
 fail(s?.verified===true&&s.accounts.market===h.market&&s.accounts.baseMint===pair.baseMint&&s.accounts.quoteMint===pair.quoteMint&&
  s.receipts?.length===4&&s.footprint?.accounts?.length===9&&
  s.receipts.every((x,i)=>x.opcode===[18,18,47,39][i]&&h.receipts[i]?.stage==="initialize"&&
   Object.entries(x).every(([k,v])=>k==="stage"||h.receipts[i][k]===v)),
  "Signed setup is not the traded market receipt prefix");
 fail(m.receipts[0]?.stage==="initialize"&&m.receipts[0].opcode===0,"Missing signed Manifest market setup");
 const stages=["initialize","deposit","place","execute","payout"];
 fail(!h.pendingAttempt&&!m.pendingAttempt&&
  h.receipts.map(x=>x.stage).join(",")===[...Array(4).fill("initialize"),...stages].join(",")&&
  m.receipts.map(x=>x.stage).join(",")===["initialize",...stages].join(","),
  "Incomplete signed lifecycle receipt sequence");
 for(const v of [h,m]){
  fail(v.receipts.every((r,i)=>Number.isSafeInteger(r.slot)&&r.slot>0&&
   (i===0||r.slot>=v.receipts[i-1].slot)),"Invalid lifecycle slot order");
 }
 const all=[...h.receipts,...m.receipts,...primary.hybrid.receipts,...primary.manifest.receipts,
  ...(primary.eagerDiagnostic?.receipts??[]),...(primary.signedSetupDiagnostic?.receipts??[])];
 fail(new Set(all.map(x=>x.signature)).size===all.length,"Reused primary or diagnostic receipt");
 const markets=[h.market,m.market,primary.hybrid.market,primary.manifest.market,
  ...(primary.eagerDiagnostic?[primary.eagerDiagnostic.market]:[]),
  ...(primary.signedSetupDiagnostic?[primary.signedSetupDiagnostic.accounts.market]:[])];
 fail(markets.every(x=>typeof x==="string"&&x.length>0)&&new Set(markets).size===markets.length,"Reused market");
 const side=(v,n)=>({setup:costs(v.receipts.slice(0,n)),lifecycle:costs(v.receipts),
  settlement:costs(v.receipts.filter(x=>x.stage==="execute"||x.stage==="payout")),
  finalState:{bytes:v.footprint.bytes,lamports:v.footprint.lamports}});
 return {scope:"separate signed market lifecycle; shared fixture mints/wallets seeded; no competitive acceptance",
  hybrid:side(h,4),manifest:side(m,1)};
}
