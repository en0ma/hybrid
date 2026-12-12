// Exact signed-wire proof for explicit planned v0 transactions.
const fail=(ok,msg)=>{if(!ok)throw Error(msg);};
const valid=n=>Number.isSafeInteger(n)&&n>=0;
const pk=k=>k.toBase58();
export function auditPlannedReceipt(receipt,{signature,wire,programId,market,bs58,transaction,tables,expectedSigners,opcodes}){
 fail(receipt?.version===0&&receipt.meta?.err===null&&valid(receipt.slot)&&receipt.slot>0&&valid(receipt.meta.computeUnitsConsumed)&&receipt.meta.computeUnitsConsumed>0&&valid(receipt.meta.fee),"Invalid planned receipt");
 const {message,signatures}=receipt.transaction;
 fail(Array.isArray(signatures)&&signatures[0]===signature&&signatures.length===expectedSigners.length&&signatures.length<=6&&wire.length<=1232,"Wrong signed packet");
 const signed=Buffer.concat([Buffer.from([signatures.length]),...signatures.map(s=>{const b=Buffer.from(bs58.decode(s));fail(b.length===64,"Wrong signature width");return b;}),Buffer.from(message.serialize())]);
 fail(signed.equals(wire)&&signed.equals(Buffer.from(transaction.serialize())),"Finalized planned wire mismatch");
 const signers=message.staticAccountKeys.slice(0,message.header.numRequiredSignatures).map(pk);
 fail(signers.length===expectedSigners.length&&new Set(signers).size===signers.length&&expectedSigners.every(k=>signers.includes(pk(k))),"Wrong signer identity");
 const loaded={writable:[],readonly:[]};
 for(const lookup of message.addressTableLookups){
  const t=tables.find(t=>t.key.equals(lookup.accountKey));
  fail(t,"Unexpected lookup table");
  for(const [field,indices] of [["writable",lookup.writableIndexes],["readonly",lookup.readonlyIndexes]])for(const i of indices){
   fail(t.state.addresses[i],"Invalid table index");loaded[field].push(t.state.addresses[i]);
  }
 }
 for(const field of ["writable","readonly"]){
  const actual=receipt.meta.loadedAddresses?.[field]??[];
  fail(actual.length===loaded[field].length&&actual.every((a,i)=>a.equals(loaded[field][i])),"Finalized lookup mismatch");
 }
 const keys=[...message.staticAccountKeys,...loaded.writable,...loaded.readonly];
 const target=message.compiledInstructions.filter(ix=>keys[ix.programIdIndex]?.equals(programId));
 fail(target.length===opcodes.length&&target.every((ix,i)=>ix.data[0]===opcodes[i])&&target.some(ix=>ix.accountKeyIndexes.some(i=>keys[i]?.equals(market))),"Wrong program, market or opcode sequence");
 const proof={signature,slot:receipt.slot,computeUnits:receipt.meta.computeUnitsConsumed,packetBytes:wire.length,accountKeys:keys.length,instructionMetas:target.reduce((n,ix)=>n+ix.accountKeyIndexes.length,0),feeLamports:receipt.meta.fee,opcode:target[0].data[0],opcodes,signerKeys:signers};
 if(opcodes.length===1&&opcodes[0]===59){
  const ix=target[0],count=ix.data[1],b=Buffer.from(ix.data);
  fail(count>=1&&count<=6&&b.length===2+19*count&&ix.accountKeyIndexes.length===9+2*count,"Invalid batch evidence");
  proof.claimIndices=Array.from({length:count},(_,i)=>b.readUInt16LE(3+19*i));
  proof.claimOwners=Array.from({length:count},(_,i)=>pk(keys[ix.accountKeyIndexes[9+2*i]]));
  fail(proof.claimOwners.every(o=>signers.includes(o))&&new Set(proof.claimOwners).size===count,"Unsigned or repeated claimant");
 }
 return proof;
}
