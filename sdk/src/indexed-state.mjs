// Structural decoder for opt-in indexed layouts 7 and 8.
// This does not authenticate RPC ownership, reconcile liabilities or authorize signing.
const HEADER = 404;
const MAX_BYTES = 6100;
const WIDTHS = [72,48,16,64,80,80,80,80,80];
const zero = bytes => bytes.every(b=>b===0);
const invalid = () => { throw new Error("Invalid indexed market structure"); };
const popcount = n => { let count=0; while(n){ n=(n&(n-1))>>>0; count++; } return count; };
const u128 = (b,o) => b.readBigUInt64LE(o) | (b.readBigUInt64LE(o+8)<<64n);
export function decodeIndexedMarket(bytes, expectedMarket) {
  if (!(bytes instanceof Uint8Array) || !(expectedMarket instanceof Uint8Array) ||
      expectedMarket.length!==32) invalid();
  const b=Buffer.from(bytes);
  const market=Buffer.from(expectedMarket);
  if (b.length<HEADER || b.length>MAX_BYTES || b.toString("ascii",0,8)!=="HYBHOTP2" ||
      b[8]!==2 || ![7,8].includes(b[296]) || zero(market) ||
      !b.subarray(16,48).equals(market) || zero(b.subarray(320,352)) ||
      b.subarray(320,352).equals(market) || !zero(b.subarray(14,16)) ||
      !zero(b.subarray(297,304)) || !zero(b.subarray(312,320)) ||
      b.subarray(48,80).equals(b.subarray(80,112)) ||
      b.subarray(112,144).equals(b.subarray(144,176)) ||
      [48,80,112,144,224].some(o=>zero(b.subarray(o,o+32))) ||
      !b.readBigUInt64LE(288) || !b.readBigUInt64LE(304) || !u128(b,352)) invalid();
  const capacity=b.readUInt16LE(12), layout=b[296];
  if(capacity<1 || capacity>8) invalid();
  const masks=[], starts=[], slots=[];
  let end=HEADER;
  for(let section=0;section<9;section++){
    const count=section===1?capacity*4:section===3?4:capacity;
    const mask=b.readUInt32LE(368+section*4);
    const limit=count===32?0xffffffff:2**count-1;
    if((mask & ~limit)!==0) invalid();
    slots.push(count); masks.push(mask); starts.push(end);
    end+=popcount(mask)*WIDTHS[section];
  }
  if(end!==b.length || (layout===8 && masks[2]!==0)) invalid();
  for(let slot=0;slot<4;slot++){
    if(!(masks[3] & (1<<slot)) && masks[4+slot]) invalid();
  }
  function row(section,index){
    if(!Number.isInteger(section)||section<0||section>=9||
       !Number.isInteger(index)||index<0||index>=slots[section]) invalid();
    const bit=2**index;
    if(!(masks[section]&bit)) return null;
    const offset=starts[section]+popcount((masks[section]&(bit-1))>>>0)*WIDTHS[section];
    const value=b.subarray(offset,offset+WIDTHS[section]);
    if(zero(value)) invalid();
    return Buffer.from(value);
  }
  return Object.freeze({layout,capacity,market:Buffer.from(market),
    sponsor:Buffer.from(b.subarray(320,352)),sqrtPriceX64:u128(b,352),
    baseMint:Buffer.from(b.subarray(48,80)),quoteMint:Buffer.from(b.subarray(80,112)),
    baseVault:Buffer.from(b.subarray(112,144)),quoteVault:Buffer.from(b.subarray(144,176)),
    vaultAuthority:Buffer.from(b.subarray(224,256)),nextSequence:b.readBigUInt64LE(288),
    nextEpoch:b.readBigUInt64LE(304),masks:Object.freeze(masks.slice()),row});
}

// Read-only journal reconciliation; does not replace runtime order, pool,
// ownership, custody or token-account validation.
export function decodeIndexedLiabilities(bytes, expectedMarket) {
  const state=decodeIndexedMarket(bytes,expectedMarket);
  const b=Buffer.from(bytes);
  const u64=(row,offset)=>row.readBigUInt64LE(offset);
  const add=(a,b)=>{const n=a+b;if(n>0xffffffffffffffffn) invalid();return n;};
  const pending=Array.from({length:state.capacity},()=>[0n,0n]);
  const credits=[0n,0n],debits=[0n,0n],epochs=[],ids=new Set();
  for(let slot=0;slot<4;slot++){
    const epoch=state.row(3,slot);
    if(!epoch)continue;
    const id=u64(epoch,0),side=epoch[8],claimed=u64(epoch,48);
    const roster=BigInt(state.masks[4+slot]);
    if(!id||id>=state.nextEpoch||ids.has(id)||side>1||!roster||
       (claimed&~roster)!==0n||!zero(epoch.subarray(9,16))||u64(epoch,56)!==0n) invalid();
    ids.add(id);
    const priceX64=u128(epoch,16),sqrtPriceX64=u128(epoch,32);
    if(!priceX64||!sqrtPriceX64) invalid();
    const members=[];
    for(let index=0;index<state.capacity;index++){
      const row=state.row(4+slot,index);
      if(!row)continue;
      const seat=state.row(0,index),owner=Buffer.from(row.subarray(0,32));
      const generation=u64(row,32),sequence=u64(row,40),weight=u64(row,48),
        spent=u64(row,56),payout=u64(row,64),fee=u64(row,72);
      if(!seat||zero(owner)||!owner.equals(seat.subarray(0,32))||!generation||
         generation!==u64(seat,32)||!sequence||sequence>=state.nextSequence||
         !weight||!spent||!payout||(side===0?spent>weight:payout+fee>weight)) invalid();
      const paid=(claimed&(1n<<BigInt(index)))!==0n;
      if(!paid){
        pending[index][side]=add(pending[index][side],spent);
        debits[side]=add(debits[side],spent);
        credits[1-side]=add(credits[1-side],payout);
      }
      members.push({index,owner,generation,sequence,weight,spent,payout,fee,paid});
    }
    epochs.push({slot,id,side,claimed,roster,priceX64,sqrtPriceX64,members});
  }
  for(let side=0;side<2;side++){
    if(credits[side]!==u64(b,192+8*side)||debits[side]!==u64(b,272+8*side)) invalid();
  }
  if(state.layout===7)for(let index=0;index<state.capacity;index++){
    const row=state.row(2,index);
    if(pending[index].some((value,side)=>value!==(row?u64(row,8*side):0n))) invalid();
  }
  return {...state,epochs,pending,credits,debits};
}
