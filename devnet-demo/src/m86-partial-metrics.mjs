import {summarizeReceipts} from "./m84-metrics.mjs";
const validInt=n=>Number.isSafeInteger(n)&&n>=0;
export function validateIntegratedPartialPair(row){
 if(row.name!=="partial-fill-cancel-replace-retry"||row.makers!==2||row.makerOwners?.length!==2||
  new Set(row.makerOwners).size!==2||row.orderBaseAtoms!=="100"||
  row.initialMakerBaseAtoms!=="1000000000")throw Error("Unexpected partial fixture");
 const specs={
  before:{base:"200",quote:"0",quantities:["100","100"],prices:["1","2"],free:["0","0"],credit:"0",fill:"0",paid:"0"},
  partial:{base:"150",quote:"50",quantities:["50","100"],prices:["1","2"],free:["0","0"],credit:"50",fill:"50",paid:"0"},
  cancelled:{base:"150",quote:"50",quantities:["0","100"],prices:["0","2"],free:["50","0"],credit:"50",fill:"50",paid:"0"},
  replaced:{base:"150",quote:"50",quantities:["50","100"],prices:["3","2"],free:["0","0"],credit:"50",fill:"50",paid:"0"},
  final:{base:"150",quote:"0",quantities:["50","100"],prices:["3","2"],free:["0","0"],credit:"0",fill:"50",paid:"50"}
 };
 const signatures=[];
 for(const v of [row.hybrid,row.manifest]){
  if(v?.verified!==true||v.pendingAttempt||v.grossBaseAtoms!=="50"||v.grossQuoteAtoms!=="50"||
   v.protocolFeeQuoteAtoms!=="0"||v.payouts?.join(",")!=="50,0"||
   v.inventoryUtilization?.numerator!=="200"||v.inventoryUtilization?.denominator!=="2000000000")
   throw Error("Partial outcome mismatch");
  const stages=v.receipts.map(r=>r.stage).join(",");
  const integrated=v===row.hybrid,extra=integrated?2:0;
  if(integrated&&![4,6].includes(v.layout))throw Error("Unsupported integrated layout");
  if(stages!=="initialize,".repeat(extra)+"initialize,initialize,deposit,place,initialize,deposit,place,execute,cancel,replace,payout")
   throw Error("Missing ordered mutation receipts");
  if(v.receipts.some((r,i)=>!validInt(r.slot)||r.slot===0||(i>0&&r.slot<v.receipts[i-1].slot)))
   throw Error("Invalid mutation receipt ordering");
  const receipt=v.receipts.find(r=>r.stage==="replace");
  if(v.timeout?.kind!=="injected-lost-submission-acknowledgement"||v.timeout.signature!==receipt.signature||
    v.timeout.finalizedSlot!==receipt.slot||v.timeout.sendAttempts!==1||v.timeout.canRetry!==false||
    v.timeout.reconciled!==true||v.timeout.acknowledgementLost!==true)throw Error("Missing one-send signature reconciliation");
  for(const [name,spec] of Object.entries(specs)){
   const state=v.states?.[name],makers=state?.makers;
   const phaseReceipt=v.receipts[extra+(name==="before"?6:name==="partial"?7:name==="cancelled"?8:name==="replaced"?9:10)];
   if(state?.vaultBase!==spec.base||state.vaultQuote!==spec.quote||makers?.length!==2||
     !validInt(state.footprint?.slot)||state.footprint.slot<phaseReceipt.slot||
     state.wallets?.length!==3||!validInt(state.footprint?.bytes)||state.footprint.bytes===0||
     !validInt(state.footprint?.lamports)||state.footprint.lamports===0)
    throw Error("Partial state mismatch: "+name);
   for(let i=0;i<2;i++){
    const a=makers[i],order=a.orders?.[0],qty=spec.quantities[i];
    if(a.owner!==row.makerOwners[i]||a.freeBase!==spec.free[i]||a.lockedBase!==qty||
     a.freeQuote!==(i===0?spec.credit:"0")||a.lockedQuote!=="0"||
     a.orders?.length!==(qty==="0"?0:1)||
     (qty!=="0"&&(order.base!==qty||order.price!==spec.prices[i]||!/^[0-9]+$/.test(order.sequence))))
     throw Error("Partial maker mismatch: "+name);
    if(integrated){
     const expectedCredit=i===0?spec.credit:"0";
     if(a.ordinaryFreeQuote!==(v.layout===6?"0":expectedCredit)||a.pendingQuote!==(v.layout===6?expectedCredit:"0"))throw Error("Wrong physical credit segregation: "+name);
    }
    const wallet=state.wallets[i];
    if(String(wallet.base)!=="999999900"||String(wallet.quote)!==String(1000000000n+(i===0?BigInt(spec.paid):0n)))
     throw Error("Partial maker wallet mismatch: "+name);
   }
   if(String(state.wallets[2].base)!==String(1000000000n+BigInt(spec.fill))||
     String(state.wallets[2].quote)!==String(1000000000n-BigInt(spec.fill)))
    throw Error("Partial taker wallet mismatch: "+name);
   if(name!=="before"&&makers[1].orders[0].sequence!==v.states.before.makers[1].orders[0].sequence)
    throw Error("Unrelated maker order changed");
  }
  if(v.states.partial.makers[0].orders[0].sequence!==v.states.before.makers[0].orders[0].sequence||
   v.states.replaced.makers[0].orders[0].sequence===v.states.before.makers[0].orders[0].sequence||
   v.states.final.makers[0].orders[0].sequence!==v.states.replaced.makers[0].orders[0].sequence)
   throw Error("Replacement order sequence mismatch");
  if(JSON.stringify(summarizeReceipts(v.receipts))!==JSON.stringify(v.metrics))throw Error("Partial receipt aggregate mismatch");
  signatures.push(...v.receipts.map(r=>r.signature));
 }
 if(row.hybrid.market===row.manifest.market||new Set(signatures).size!==signatures.length)throw Error("Partial pair alias");
 return true;
}

