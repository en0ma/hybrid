// Optimized transaction plans for NEW layout-6 markets and makers.
// No transaction is submitted or signed by this module.
import { createHash } from "node:crypto";
import { initIntegratedMarket, integratedMarketBytes } from "./integrated-market.mjs";

const CLASSIC_TOKEN = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
const TOKEN_ACCOUNT_BYTES = 165;

function rent(value, name) {
  if (!Number.isSafeInteger(value) || value <= 0) throw new RangeError(name);
  return value;
}

// Inject the caller's web3.js implementation; the instruction SDK remains
// dependency-free. Default to two payer-seeded vaults, not fresh vault
// keypairs. The signed market key and PDA token authority are unchanged.
export async function planIntegratedMarketSetup(web3, programId, accounts, {
  seats = 8, sqrtPriceX64 = 1n << 64n, vaultRentLamports, marketRentLamports,
} = {}) {
  const { PublicKey, SystemProgram } = web3;
  const key = value => {
    if (value == null) throw new TypeError("Missing public key");
    return new PublicKey(value);
  };
  const program = key(programId), payer = key(accounts.payer), market = key(accounts.market);
  const baseMint = key(accounts.baseMint), quoteMint = key(accounts.quoteMint);
  const tokenProgram = new PublicKey(CLASSIC_TOKEN);
  const system = SystemProgram.programId;
  const marketBytes = integratedMarketBytes(seats);
  const vaultRent = rent(vaultRentLamports, "vaultRentLamports");
  const marketRent = rent(marketRentLamports, "marketRentLamports");
  const [vaultAuthority] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault-authority"), market.toBuffer()], program);
  // Keep the domain tested by the M87 funded diagnostic. The seed is
  // a label, not a secret or a custody authorization.
  const digest = createHash("sha256").update(market.toBuffer()).digest("hex").slice(0, 20);
  const seeds = ["m87-base-" + digest, "m87-quote-" + digest];
  const [baseVault, quoteVault] = await Promise.all(seeds.map(
    seed => PublicKey.createWithSeed(payer, seed, tokenProgram)));
  const distinct = [program, payer, market, baseMint, quoteMint, tokenProgram, system,
    vaultAuthority, baseVault, quoteVault];
  if (new Set(distinct.map(k => k.toBase58())).size !== distinct.length)
    throw new Error("Aliased market setup account");
  if (!PublicKey.isOnCurve(payer.toBytes()) || !PublicKey.isOnCurve(market.toBytes()))
    throw new Error("Market and payer must be signing keys");
  const marketAccounts = { market, baseMint, quoteMint, baseVault, quoteVault,
    vaultAuthority, tokenProgram };
  const vaultGroup = (address, mint, seed) => ({
    kind: "create-vault", address, requiredSigners: [payer],
    instructions: [
      SystemProgram.createAccountWithSeed({ fromPubkey: payer, basePubkey: payer,
        seed, newAccountPubkey: address, lamports: vaultRent,
        space: TOKEN_ACCOUNT_BYTES, programId: tokenProgram }),
      { programId: tokenProgram, keys: [
        { pubkey: address, isSigner: false, isWritable: true },
        { pubkey: mint, isSigner: false, isWritable: false },
      ], data: Buffer.concat([Buffer.from([18]), vaultAuthority.toBuffer()]) },
    ],
  });
  return { accounts: marketAccounts, marketBytes, vaultBytes: TOKEN_ACCOUNT_BYTES, seeds,
    transactions: [
      vaultGroup(baseVault, baseMint, seeds[0]),
      vaultGroup(quoteVault, quoteMint, seeds[1]),
      { kind: "initialize-market", address: market, requiredSigners: [payer, market],
        instructions: [
          SystemProgram.createAccount({ fromPubkey: payer, newAccountPubkey: market,
            lamports: marketRent, space: marketBytes, programId: program }),
          initIntegratedMarket(program, marketAccounts, { seats, sqrtPriceX64 }),
        ] },
    ],
  };
}
