// Deterministic disposable fixtures may sign identical wires in independent
// variants. Never permit signature reuse inside a variant, between trials,
// between protocols, or for a different instruction/receipt shape.
export function recordReceiptIdentity(seen,r,{n,trial,variant,protocol}){
 const domain=JSON.stringify([n,trial,protocol]);
 const shape=JSON.stringify([r.stage??null,r.opcode,r.opcodes??null,r.packetBytes,r.accountKeys,r.instructionMetas,r.feeLamports,r.error??null]);
 const prior=seen.get(r.signature);
 if(prior){
  if(prior.domain!==domain||prior.shape!==shape||prior.variants.has(variant))throw Error("Reused receipt outside identical fixture variant");
  prior.variants.add(variant);
 }else seen.set(r.signature,{domain,shape,variants:new Set([variant])});
}
