// Public deterministic keys are strictly disposable offline benchmark
// fixtures. Never use them on any public cluster or for real-value assets.
import {createHash} from "node:crypto";
export const FIXTURE_SCHEME="m86-offline-v1";
export function fixtureKeyFactory(Keypair,{selection,trial,offline}){
 if(offline!==true||![1,8,2,4,5].includes(selection)||!Number.isSafeInteger(trial)||trial<0||trial>=20)
  throw Error("Require an isolated offline fixture and trial 0..19");
 let index=0;
 return ()=>{
  if(index>=1024)throw Error("Fixture key budget exhausted");
  const seed=createHash("sha256").update(FIXTURE_SCHEME+":"+selection+":"+trial+":"+index++).digest();
  return Keypair.fromSeed(seed);
 };
}
