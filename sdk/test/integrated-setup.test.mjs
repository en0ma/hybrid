import test from "node:test";
import assert from "node:assert/strict";
import * as web3 from "@solana/web3.js";
import { planIntegratedMarketSetup, planIntegratedMakerSetup, integratedMarketBytes,
  claimIntegratedSeat, transferIntegratedCollateral, placeIntegratedOrder } from "../src/instructions.mjs";
const { Keypair, PublicKey, SystemProgram, TransactionMessage, VersionedTransaction, ComputeBudgetProgram } = web3;
const key = () => Keypair.generate().publicKey;
const q = 1n << 64n;
const wire = (payer, instructions) => new TransactionMessage({
  payerKey: payer, recentBlockhash: PublicKey.default.toBase58(), instructions,
}).compileToV0Message();

test("default market setup creates payer-seeded classic vaults and retains signed market", async () => {
  const program = key(), payer = key(), market = key(), baseMint = key(), quoteMint = key();
  const plan = await planIntegratedMarketSetup(web3, program, { payer, market, baseMint, quoteMint },
    { seats: 8, vaultRentLamports: 2000000, marketRentLamports: 34000000 });
  assert.equal(plan.marketBytes, integratedMarketBytes(8));
  const {baseVault, quoteVault, vaultAuthority, tokenProgram} = plan.accounts;
  assert.ok(!baseVault.equals(quoteVault));
  for (const [i, v] of [baseVault, quoteVault].entries()) {
    assert.ok(v.equals(await PublicKey.createWithSeed(payer, plan.seeds[i], tokenProgram)));
    const group = plan.transactions[i];
    assert.equal(group.instructions[0].data.readUInt32LE(0), 3);
    assert.equal(group.instructions[1].data[0], 18);
    assert.deepEqual(group.instructions[1].data.subarray(1), vaultAuthority.toBuffer());
    assert.equal(wire(payer,group.instructions).header.numRequiredSignatures,1);
    assert.deepEqual(group.requiredSigners,[payer]);
  }
  const init = plan.transactions[2];
  assert.equal(wire(payer,init.instructions).header.numRequiredSignatures,2);
  assert.deepEqual([...init.instructions[1].data.subarray(0,3)],[47,6,8]);
  assert.deepEqual(init.requiredSigners,[payer,market]);
  const other = await planIntegratedMarketSetup(web3, program,
    {payer,market:key(),baseMint,quoteMint},{vaultRentLamports:1,marketRentLamports:1});
  assert.ok(!other.accounts.baseVault.equals(baseVault));
  await assert.rejects(planIntegratedMarketSetup(web3, program,
    {payer,market,baseMint,quoteMint:baseMint},{vaultRentLamports:1,marketRentLamports:1}), /Aliased/);
  await assert.rejects(planIntegratedMarketSetup(web3, program,
    {payer,market,baseMint,quoteMint},{vaultRentLamports:0,marketRentLamports:1}), /vaultRent/);
});

test("default maker setup uses exact existing instructions in a single signed transaction", () => {
  const program=key(), accounts=Object.fromEntries(["market","maker","baseVault","quoteVault","baseMint","quoteMint","wallet","vaultAuthority","tokenProgram"].map(x=>[x,key()]));
  for (const [side,asset] of [["ask",0],["bid",1]]) {
    const args={side,index:7,depositAmount:200n,baseQty:100n,priceX64:q,sqrtPriceX64:q};
    const plan=planIntegratedMakerSetup(program,accounts,args);
    const expected=[
      claimIntegratedSeat(program,accounts,{index:7}),
      transferIntegratedCollateral(program,{...accounts,mint:asset?accounts.quoteMint:accounts.baseMint},{direction:"deposit",asset,index:7,generation:1n,amount:200n}),
      placeIntegratedOrder(program,accounts,{...args,generation:1n}),
    ];
    assert.deepEqual(plan.instructions,expected);
    assert.deepEqual(plan.requiredSigners,[accounts.maker]);
    const message=wire(accounts.maker,[ComputeBudgetProgram.setComputeUnitLimit({units:400000}),...plan.instructions]);
    assert.equal(message.header.numRequiredSignatures,1);
    assert.ok(new VersionedTransaction(message).serialize().length<=1232);
  }
  assert.throws(()=>planIntegratedMakerSetup(program,accounts,{side:"ask",index:0,depositAmount:1n,baseQty:2n,priceX64:q,sqrtPriceX64:q}),/collateral/);
  assert.throws(()=>planIntegratedMakerSetup(program,{...accounts,baseMint:accounts.baseVault},{side:"ask",index:0,depositAmount:2n,baseQty:2n,priceX64:q,sqrtPriceX64:q}),/Aliased/);
});
