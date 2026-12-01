import {summarizeReceipts} from "./m84-metrics.mjs";
const validInt=n=>Number.isSafeInteger(n)&&n>=0;
const errorEquals=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
function protocolState(s){
 return JSON.stringify({makers:s.makers,vaultBase:s.vaultBase,vaultQuote:s.vaultQuote,
  footprint:s.footprint.accounts});
}
export function validateIntegratedStressPair(row){
 if(row.name!=="adverse-price-collateral-stress"||row.makers!==2||row.makerOwners?.length!==2||
  new Set(row.makerOwners).size!==2||row.orderBaseAtoms!=="100"||row.initialMakerBaseAtoms!=="1000000000")
  throw Error("Invalid stress fixture");
 const signatures=[],markets=[],wallets=[];
 const specs={
  before:{base:"200",quote:"0",qty:"100",price:"2",free:"0",credit:"0"},
  cancelled:{base:"200",quote:"0",qty:"0",price:"0",free:"100",credit:"0"},
  repriced:{base:"200",quote:"0",qty:"100",price:"1",free:"0",credit:"0"},
  partial:{base:"150",quote:"50",qty:"50",price:"1",free:"0",credit:"50"},
  rejected:{base:"150",quote:"50",qty:"50",price:"1",free:"0",credit:"50"},
  final:{base:"150",quote:"0",qty:"50",price:"1",free:"0",credit:"0"}
 };
 const expectedError={InstructionError:[1,"InsufficientFunds"]};
 const checkWallets=(state,baseDebit,fill,paid)=>{
  const expected=[[1000000000n-baseDebit,1000000000n+paid],[1000000000n-baseDebit,1000000000n],
    [1000000000n+fill,1000000000n-fill]];
  return Array.isArray(state)&&state.length===3&&state.every((a,i)=>String(a.base)===String(expected[i][0])&&String(a.quote)===String(expected[i][1]));
 };
 for(const v of [row.hybrid,row.manifest]){
  if(v?.verified!==true||v.markets?.length!==2||v.walletKeys?.length!==3||
   v.inventoryUtilization?.numerator!=="400"||v.inventoryUtilization?.denominator!=="2000000000"||
   v.protocolFeeQuoteAtoms!=="0"||!checkWallets(v.initialWallets,0n,0n,0n)||
   !checkWallets(v.concurrentWallets,200n,0n,0n)||!checkWallets(v.finalWallets,200n,100n,100n))
   throw Error("Stress shared wallet mismatch");
  if(v.walletKeys.some((x,i)=>x.owner!==(i===2?row.taker:row.makerOwners[i])))throw Error("Stress wallet owner mismatch");
  wallets.push(...v.walletKeys.flatMap(x=>[x.base,x.quote]));
  for(const [i,market] of v.markets.entries()){
   if(market?.verified!==true||market.pendingAttempt||market.programId!==v.programId||
     typeof market.market!=="string"||market.grossBaseAtoms!=="50"||market.grossQuoteAtoms!=="50"||
     market.protocolFeeQuoteAtoms!=="0"||market.payouts?.join(",")!=="50,0")
    throw Error("Stress market outcome mismatch");
   const receipts=market.receipts,negative=market.rejectedWithdrawal;
   const integrated=v===row.hybrid,extra=integrated?2:0;
   if(integrated&&![4,6].includes(market.layout))throw Error("Unsupported integrated stress layout");
   if(receipts.map(r=>r.stage).join(",")!=="initialize,".repeat(extra)+"initialize,initialize,deposit,place,initialize,deposit,place,cancel,replace,execute,payout"||
    receipts.some((r,j)=>!validInt(r.slot)||r.slot===0||(j>0&&r.slot<receipts[j-1].slot))||
    !negative||!errorEquals(negative.expectedError,expectedError)||!errorEquals(negative.simulationError,expectedError)||
    negative.amountBaseAtoms!=="1"||negative.sendAttempts!==1||
    typeof negative.signature!=="string"||!validInt(negative.slot)||negative.slot<receipts[extra+9].slot||negative.slot>receipts[extra+10].slot||
    !["computeUnits","packetBytes","accountKeys","instructionMetas","feeLamports"].every(k=>validInt(negative[k])&&negative[k]>0)||
    negative.packetBytes>1232)throw Error("Missing finalized insufficient-funds withdrawal evidence");
   const states=market.states;
   for(const [name,spec] of Object.entries(specs)){
    const state=states?.[name],a=state?.makers?.[0],b=state?.makers?.[1];
    const minSlot=name==="before"?receipts[extra+6].slot:name==="cancelled"?receipts[extra+7].slot:name==="repriced"?receipts[extra+8].slot:
      name==="partial"?receipts[extra+9].slot:name==="rejected"?negative.slot:receipts[extra+10].slot;
    if(state?.vaultBase!==spec.base||state.vaultQuote!==spec.quote||state.makers?.length!==2||
     !validInt(state.footprint?.slot)||state.footprint.slot<minSlot||
     !validInt(state.footprint?.bytes)||state.footprint.bytes===0||!validInt(state.footprint?.lamports)||state.footprint.lamports===0||
     !Array.isArray(state.footprint.accounts)||state.footprint.accounts.length===0||
     a.owner!==row.makerOwners[0]||b.owner!==row.makerOwners[1]||a.freeBase!==spec.free||a.lockedBase!==spec.qty||
     a.freeQuote!==spec.credit||a.lockedQuote!=="0"||b.freeBase!=="0"||b.lockedBase!=="100"||b.freeQuote!=="0"||b.lockedQuote!=="0"||
     a.orders?.length!==(spec.qty==="0"?0:1)||b.orders?.length!==1||b.orders[0].base!=="100"||b.orders[0].price!=="3"||
     (spec.qty!=="0"&&(a.orders[0].base!==spec.qty||a.orders[0].price!==spec.price||!/^[0-9]+$/.test(a.orders[0].sequence))))
      throw Error("Stress maker state mismatch: "+name);
    if(integrated){
     if(a.ordinaryFreeQuote!==(market.layout===6?"0":spec.credit)||a.pendingQuote!==(market.layout===6?spec.credit:"0")||b.ordinaryFreeQuote!=="0"||b.pendingQuote!=="0")throw Error("Wrong physical stress credit segregation: "+name);
    }
    const previous=name==="before"?0n:BigInt(i)*50n;
    const filled=["partial","rejected","final"].includes(name)?50n:0n;
    const paid=name==="final"?50n:0n;
    if(!checkWallets(state.wallets,200n,previous+filled,previous+paid))
     throw Error("Stress phase wallet mismatch: "+name);
    if(name!=="before"&&b.orders[0].sequence!==states.before.makers[1].orders[0].sequence)
     throw Error("Stress unrelated maker order changed");
   }
   const newSequence=states.repriced.makers[0].orders[0].sequence;
   if(newSequence===states.before.makers[0].orders[0].sequence||
    ["partial","rejected","final"].some(n=>states[n].makers[0].orders[0].sequence!==newSequence)||
    protocolState(states.partial)!==protocolState(states.rejected)||
    !checkWallets(states.rejected.wallets,200n,BigInt(i+1)*50n,BigInt(i)*50n)||
    protocolState(market.otherBefore)!==protocolState(market.otherAfter))
     throw Error("Stress rollback or other-market isolation mismatch");
   if(states.before.footprint.slot>Math.min(...v.markets.map(x=>x.receipts.find(r=>r.stage==="cancel").slot)))
    throw Error("Stress markets not concurrently funded");
   if(JSON.stringify(summarizeReceipts(receipts))!==JSON.stringify(market.metrics))throw Error("Stress receipt aggregate mismatch");
   signatures.push(...receipts.map(r=>r.signature),negative.signature);markets.push(market.market);
  }
 }
 if(new Set(signatures).size!==signatures.length||new Set(markets).size!==4||new Set(wallets).size!==12)
  throw Error("Stress cross-market or protocol alias");
 return true;
}

