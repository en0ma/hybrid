// Opt-in instruction-only seeded-address SPL vault provisioning.
const key=k=>{if(typeof k?.toBase58!=="function")throw new TypeError("Expected public key");return k.toBase58();};
export async function planIndexedVaultProvisioning(web3,{payer,market,baseMint,quoteMint,vaultAuthority,tokenProgram,rentLamports}){
 const keys=[payer,market,baseMint,quoteMint,vaultAuthority,tokenProgram].map(key);
 if(new Set(keys).size!==keys.length||!Number.isSafeInteger(rentLamports)||rentLamports<=0)throw Error("Invalid vault setup inputs");
 if(key(tokenProgram)!=="TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA")throw Error("Classic SPL Token required");
 // Include the market's full 32-byte identity in a deterministic hash.
 const {createHash}=await import("node:crypto");
 const domain=createHash("sha256").update(market.toBytes()).digest("hex").slice(0,24);
 const vaults=[];
 for(const [side,mint] of [["b",baseMint],["q",quoteMint]]){
  const seed="m87-"+side+"-"+domain;
  const address=await web3.PublicKey.createWithSeed(payer,seed,tokenProgram);
  const create=web3.SystemProgram.createAccountWithSeed({fromPubkey:payer,basePubkey:payer,seed,newAccountPubkey:address,lamports:rentLamports,space:165,programId:tokenProgram});
  const init={programId:tokenProgram,keys:[{pubkey:address,isWritable:true,isSigner:false},{pubkey:mint,isWritable:false,isSigner:false}],data:Buffer.concat([Buffer.from([18]),Buffer.from(vaultAuthority.toBytes())])};
  vaults.push({address,mint,seed,instructions:[create,init]});
 }
 if(new Set([...keys,...vaults.map(v=>key(v.address))]).size!==keys.length+2)throw Error("Aliased vault setup");
 return {baseVault:vaults[0].address,quoteVault:vaults[1].address,vaults,requiredSigners:[payer]};
}
