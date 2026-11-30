// Raw inclusive interval measurements: logging and nested CPI costs are
// included. Calibration is reported, not subtracted from the official CU.
const MARKERS={
 52:["entry","calibration","input","journal_pool","vault_auth","accounting","signer_seeds","token_cpi","post_vaults"],
 14:["entry","calibration","input","custody","maker","destination","authority","asset","arithmetic","spl","maker_store","custody_store"],
 48:["entry","calibration","input","market_head","book_decode","math","makers","custody","reserve","tokens","floors","compaction","incoming_spl","outgoing_spl","book_store","maker_store","custody_reserve_store"],
};
export function parseCuProfile(logs,{opcode,totalCU}){
 const expected=MARKERS[opcode],kind=opcode===52?"claim":opcode===14?"withdraw":"direct";
 if(!expected||!Array.isArray(logs)||!Number.isSafeInteger(totalCU)||totalCU<=0)throw Error("Invalid CU profile inputs");
 const checkpoints=[];
 for(let i=0;i<logs.length;i++){
  const marker=logs[i].match(/^Program log: M86CU (withdraw|direct|claim) ([a-z_]+)$/);
  if(!marker)continue;
  if(marker[1]!==kind||marker[2]!==expected[checkpoints.length])throw Error("Wrong CU marker sequence");
  const match=logs[i+1]?.match(/^Program consumption: ([0-9]+) units remaining$/);
  if(!match)throw Error("Missing CU checkpoint");
  const remaining=Number(match[1]);
  if(!Number.isSafeInteger(remaining)||remaining<0||remaining>1400000||
    (checkpoints.length&&remaining>checkpoints.at(-1).remaining))throw Error("Invalid CU checkpoint");
  checkpoints.push({name:marker[2],remaining});
 }
 if(checkpoints.length!==expected.length)throw Error("Incomplete or truncated CU profile");
 const intervals=checkpoints.slice(1).map((point,i)=>({section:point.name,inclusiveCU:checkpoints[i].remaining-point.remaining}));
 const instrumentedSpanCU=checkpoints[0].remaining-checkpoints.at(-1).remaining;
 if(instrumentedSpanCU>totalCU)throw Error("CU checkpoint span exceeds receipt");
 const nestedTokenCU=logs.flatMap(line=>{
  const m=line.match(/^Program TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA consumed ([0-9]+) of [0-9]+ compute units$/);
  return m?[Number(m[1])]:[];
 });
 if(nestedTokenCU.length!==([14,52].includes(opcode)?1:2)||nestedTokenCU.some(n=>!Number.isSafeInteger(n)||n<=0)||nestedTokenCU.reduce((a,b)=>a+b,0)>instrumentedSpanCU)
  throw Error("Missing or invalid SPL CPI profile");
 return {totalCU,checkpoints,intervals,markerCalibrationCU:intervals[0].inclusiveCU,
  instrumentedSpanCU,outsideSpanCU:totalCU-instrumentedSpanCU,nestedTokenCU};
}
