import test from "node:test";
import assert from "node:assert/strict";
import {decodeIndexedLiabilities} from "../src/indexed-state.mjs";

const market=Buffer.alloc(32,1);
function fixture(layout=8,paid=false){
  const persist=layout===7&&!paid;
  const b=Buffer.alloc(404+72+(persist?16:0)+64+80);
  b.write("HYBHOTP2"); b[8]=2; b.writeUInt16LE(2,12);
  for(const [i,offset] of [16,48,80,112,144,224,320].entries())
    b.fill(i+1,offset,offset+32);
  b.writeBigUInt64LE(2n,288); b[296]=layout;
  b.writeBigUInt64LE(2n,304); b.writeBigUInt64LE(1n,360);
  b.writeUInt32LE(2,368);
  if(persist)b.writeUInt32LE(2,376);
  b.writeUInt32LE(1,380); b.writeUInt32LE(2,384);
  if(!paid){b.writeBigUInt64LE(11n,200);b.writeBigUInt64LE(10n,272);}
  let o=404;
  b.fill(9,o,o+32);b.writeBigUInt64LE(1n,o+32);o+=72;
  if(persist){b.writeBigUInt64LE(10n,o);o+=16;}
  b.writeBigUInt64LE(1n,o);b.writeBigUInt64LE(1n,o+24);
  b.writeBigUInt64LE(1n,o+40);if(paid)b.writeBigUInt64LE(2n,o+48);
  o+=64;
  b.fill(9,o,o+32);
  for(const [offset,value] of [[32,1n],[40,1n],[48,10n],[56,10n],[64,11n]])
    b.writeBigUInt64LE(value,o+offset);
  return b;
}
test("layout 7 and 8 reconcile identical sparse roster liabilities",()=>{
  for(const layout of [7,8])for(const paid of [false,true]){
    const x=decodeIndexedLiabilities(fixture(layout,paid),market);
    assert.equal(x.layout,layout);
    assert.deepEqual(x.pending,[[0n,0n],[paid?0n:10n,0n]]);
    assert.deepEqual(x.credits,[0n,paid?0n:11n]);
    assert.deepEqual(x.debits,[paid?0n:10n,0n]);
    assert.equal(x.epochs[0].members[0].index,1);
    assert.equal(x.epochs[0].members[0].paid,paid);
  }
});
test("indexed liability decoder rejects corrupt journal, masks and bindings",()=>{
  for(const mutate of [
    b=>b.writeBigUInt64LE(12n,200),
    b=>b.writeBigUInt64LE(9n,272),
    b=>b.writeBigUInt64LE(1n,404+72+48),
    b=>b.writeBigUInt64LE(2n,404+72+64+32),
    b=>b.fill(8,404+72+64,404+72+64+32),
    b=>b.writeUInt32LE(1,376),
    b=>b.writeUInt32LE(0,380),
    b=>b.writeBigUInt64LE(0n,304),
  ]){
    const b=fixture();mutate(b);
    assert.throws(()=>decodeIndexedLiabilities(b,market));
  }
  assert.throws(()=>decodeIndexedLiabilities(fixture(),Buffer.alloc(32,2)));
  assert.throws(()=>decodeIndexedLiabilities(fixture().subarray(0,-1),market));
  const persisted=fixture(7);persisted.writeBigUInt64LE(9n,404+72);
  assert.throws(()=>decodeIndexedLiabilities(persisted,market));
});
