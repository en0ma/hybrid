import test from "node:test";
import assert from "node:assert/strict";
import { decodeMarketHeader,decodeOrderPage,decodeOwnerPage,
 decodeCompactOrderPage,decodeCompactOwnerPage,decodeCompactBook } from "../src/state.mjs";
const q=1n<<64n;
function put128(b,i,v){b.writeBigUInt64LE(v&((1n<<64n)-1n),i);b.writeBigUInt64LE(v>>64n,i+8)}
function market(){
 const b=Buffer.alloc(128);
 b.write("HYBRID01",0,"ascii");b[8]=1;b.writeUInt16LE(1,10);
 b.writeUInt32LE(1,12);b.writeUInt32LE(1,20);
 b.writeBigUInt64LE(4n,32);put128(b,48,q);put128(b,64,100n);
 b.writeBigUInt64LE(1n,80);b.writeBigUInt64LE(1n,88);return b;
}
function page(side,amount=10n){
 const b=Buffer.alloc(1552);b.writeUInt16LE(1,0);
 put128(b,16,q);put128(b,32,q);
 b.writeBigUInt64LE(amount,48);b.writeBigUInt64LE(2n,56);
 return b;
}
test("market header layout matches 128-byte v1 state",()=>{
 const m=decodeMarketHeader(market());
 assert.equal(m.collateralizedActive,true);
 assert.equal(m.bidCount,1);
 assert.equal(m.askCount,1);
 assert.equal(m.sqrtPriceX64,q);
 assert.equal(m.liquidity,100n);
 assert.throws(()=>decodeMarketHeader(Buffer.alloc(128)),/magic/);
 assert.throws(()=>decodeMarketHeader(Buffer.alloc(120)),/128/);
});
test("decode ordered ask and bid page with owner sidecar",()=>{
 for(const side of ["ask","bid"]){
  const p=decodeOrderPage(page(side),side);
  assert.equal(p.entries[0].baseQty,10n);
  assert.deepEqual(p.links,{pageIndex:0,prevPage:null,nextPage:null});
  const owners=Buffer.alloc(1040);owners.writeUInt16LE(1,0);owners.fill(7,16,48);
  const combined=decodeOwnerPage(owners,p);
  assert.equal(combined[0].owner[0],7);
  assert.equal(combined[0].sequence,2n);
 }
});
test("reject malformed orders, owner misalignment and trailing data",()=>{
 const invalid=page("ask");invalid.writeUInt16LE(33,0);
 assert.throws(()=>decodeOrderPage(invalid,"ask"),/length/);
 const trailing=page("ask");trailing[16+48]=1;
 assert.throws(()=>decodeOrderPage(trailing,"ask"),/trailing/);
 const p=decodeOrderPage(page("ask"),"ask");
 assert.throws(()=>decodeOwnerPage(Buffer.alloc(1040),p),/mismatch/);
 const emptyOwner=Buffer.alloc(1040);emptyOwner.writeUInt16LE(1,0);
 assert.throws(()=>decodeOwnerPage(emptyOwner,p),/Empty owner/);
 const badOrder=page("ask");badOrder.writeBigUInt64LE(0n,56);
 assert.throws(()=>decodeOrderPage(badOrder,"ask"),/Invalid order/);
});
test("enforce canonical ask/bid price-time ordering",()=>{
 for(const side of ["ask","bid"]){
  const p=page(side);p.writeUInt16LE(2,0);
  put128(p,16+48,q);put128(p,32+48,q);
  p.writeBigUInt64LE(11n,48+48);
  p.writeBigUInt64LE(1n,56+48);
  assert.throws(()=>decodeOrderPage(p,side),/Out-of-order/);
 }
});

test("reject inconsistent cached sqrt-price even when order quantities are valid",()=>{
 const b=page("ask");
 put128(b,32,q+1n);
 assert.throws(()=>decodeOrderPage(b,"ask"),/Noncanonical/);
});
test("reject duplicate order IDs even when prices are correctly sorted",()=>{
 const b=page("ask");b.writeUInt16LE(2,0);
 put128(b,16+48,q+2n);put128(b,32+48,q+1n);
 b.writeBigUInt64LE(20n,48+48);
 b.writeBigUInt64LE(2n,56+48);
 assert.throws(()=>decodeOrderPage(b,"ask"),/Duplicate order sequence/);
});

test("compact book decoder matches legacy at every live count and capacity",()=>{
 for(const side of ["ask","bid"])for(const capacity of [0,1,2,4,8,16,32]){
  for(let count=0;count<=capacity;count++){
   const b=Buffer.alloc(1552),o=Buffer.alloc(1040);
   b.writeUInt16LE(count);o.writeUInt16LE(count);
   for(const data of [b,o]){data.writeUInt32LE(0xffffffff,6);data.writeUInt32LE(0xffffffff,10);}
   for(let j=0;j<count;j++){
    const start=16+j*48;
    put128(b,start,q);put128(b,start+16,q);
    b.writeBigUInt64LE(BigInt(j+1),start+32);b.writeBigUInt64LE(BigInt(j+1),start+40);
    o.fill(j+1,16+j*32,16+(j+1)*32);
   }
   const p=decodeOrderPage(b,side),owners=decodeOwnerPage(o,p);
   const compactB=b.subarray(0,16+48*capacity),compactO=o.subarray(0,16+32*capacity);
   assert.deepEqual(decodeCompactOrderPage(compactB,side),{...p,capacity});
   assert.deepEqual(decodeCompactBook(compactB,compactO,side),{...p,capacity,entries:owners});
   if(capacity<32){
    assert.throws(()=>decodeOrderPage(compactB,side),/1552/);
    assert.throws(()=>decodeOwnerPage(compactO,p),/1040/);
   }
  }
 }
});
test("compact decoder rejects malformed size, count, owner pairing, and nonzero tails",()=>{
 const b=page("ask"),o=Buffer.alloc(1040);
 o.writeUInt16LE(1);o.fill(7,16,48);
 const compactB=Buffer.from(b.subarray(0,112)),compactO=Buffer.from(o.subarray(0,80));
 const p=decodeCompactOrderPage(compactB,"ask");
 assert.equal(p.capacity,2);
 assert.throws(()=>decodeCompactOrderPage(Buffer.alloc(16+3*48),"ask"),/capacity/);
 assert.throws(()=>decodeCompactOrderPage(Buffer.alloc(15),"ask"),/capacity/);
 assert.throws(()=>decodeCompactOrderPage(compactB.subarray(0,-1),"ask"),/capacity/);
 assert.throws(()=>decodeCompactOwnerPage(compactO.subarray(0,48),p),/capacity mismatch/);
 assert.throws(()=>decodeCompactOwnerPage(compactO,decodeOrderPage(b,"ask")),/capacity mismatch/);
 compactB.writeUInt16LE(3);
 assert.throws(()=>decodeCompactOrderPage(compactB,"ask"),/length/);
 compactB.writeUInt16LE(1);compactB[64]=1;
 assert.throws(()=>decodeCompactOrderPage(compactB,"ask"),/trailing/);
 compactB[64]=0;compactO[48]=1;
 assert.throws(()=>decodeCompactBook(compactB,compactO,"ask"),/trailing/);
 compactO[48]=0;compactO.writeUInt16LE(3);
 assert.throws(()=>decodeCompactBook(compactB,compactO,"ask"),/length/);
 compactO.writeUInt16LE(1);compactO.fill(0,16,48);
 assert.throws(()=>decodeCompactBook(compactB,compactO,"ask"),/Empty owner/);
 compactO.fill(7,16,48);compactO.writeUInt32LE(1,2);
 assert.throws(()=>decodeCompactBook(compactB,compactO,"ask"),/link mismatch/);
});
