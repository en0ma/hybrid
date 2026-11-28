import test from "node:test";
import assert from "node:assert/strict";
import {summarizeReceipts} from "./m84-metrics.mjs";
import {summarizeSignedFullFill} from "./m86-signed-lifecycle.mjs";
function fixture(){
 const receipt=(signature,stage,opcode)=>({signature,stage,opcode,slot:100,computeUnits:100,packetBytes:200,
  accountKeys:5,instructionMetas:4,feeLamports:5000});
 const setup=[18,18,47,39].map((op,i)=>receipt("setup"+i,"setup-"+i,op));
 const side=(market,receipts,fee)=>({market,receipts,metrics:summarizeReceipts(receipts),
  verified:true,grossBaseAtoms:"100",grossQuoteAtoms:"100",payouts:["100"],
  inventoryUtilization:{numerator:"100",denominator:"1000000000"},
  protocolFeeQuoteAtoms:fee,footprint:{bytes:100,lamports:1000}});
 const h=side("h",[...setup.map(x=>({...x,stage:"initialize"})),receipt("hm","initialize",12),
  receipt("hd","deposit",13),receipt("ho","place",6),receipt("he","execute",41),receipt("hp","payout",40)],"1");
 h.signedSetup={verified:true,accounts:{market:"h",baseMint:"b",quoteMint:"q"},
  receipts:setup,footprint:{accounts:Array(9).fill({})}};
 const m=side("m",[receipt("ms","initialize",0),receipt("mm","initialize",1),
  receipt("md","deposit",2),receipt("mo","place",6),receipt("me","execute",6),receipt("mp","payout",3)],"0");
 const pair={name:"signed-one-maker-full-fill-diagnostic",makers:1,baseMint:"b",quoteMint:"q",
  makerOwners:["maker"],taker:"taker",orderBaseAtoms:"100",initialMakerBaseAtoms:"1000000000",hybrid:h,manifest:m};
 const primary={baseMint:"pb",quoteMint:"pq",makerOwners:["maker"],taker:"taker",
  hybrid:{market:"ph",receipts:[receipt("ph","execute",41)]},
  manifest:{market:"pm",receipts:[receipt("pm","execute",6)]}};
 return {pair,primary};
}
test("signed setup is counted once in actual lifecycle but never in settlement",()=>{
 const {pair,primary}=fixture(),out=summarizeSignedFullFill(pair,primary);
 assert.equal(out.hybrid.setup.computeUnits,400);
 assert.equal(out.hybrid.lifecycle.computeUnits,900);
 assert.equal(out.hybrid.settlement.computeUnits,200);
 assert.equal(out.manifest.setup.computeUnits,100);
 assert.equal(out.hybrid.lifecycle.feeLamports,45000);
});
test("reject unrelated setup, changed receipt or reuse of primary fixture",()=>{
 const {pair,primary}=fixture();
 assert.throws(()=>summarizeSignedFullFill({...pair,baseMint:primary.baseMint},primary));
 assert.throws(()=>summarizeSignedFullFill(pair,{...primary,hybrid:{...primary.hybrid,market:pair.hybrid.market}}));
 pair.hybrid.signedSetup.accounts.market="other";
 assert.throws(()=>summarizeSignedFullFill(pair,primary));
 pair.hybrid.signedSetup.accounts.market="h";
 pair.hybrid.signedSetup.receipts[0].computeUnits++;
 assert.throws(()=>summarizeSignedFullFill(pair,primary));
});

test("reject missing deposit, pending attempts and reversed finalized slots",()=>{
 const {pair,primary}=fixture();
 pair.hybrid.pendingAttempt={};
 assert.throws(()=>summarizeSignedFullFill(pair,primary),/sequence/);
 delete pair.hybrid.pendingAttempt;
 pair.hybrid.receipts[5].slot=99;
 assert.throws(()=>summarizeSignedFullFill(pair,primary),/slot order/);
 pair.hybrid.receipts[5].slot=100;
 pair.hybrid.receipts.splice(5,1);
 pair.hybrid.metrics=summarizeReceipts(pair.hybrid.receipts);
 assert.throws(()=>summarizeSignedFullFill(pair,primary),/sequence/);
});
