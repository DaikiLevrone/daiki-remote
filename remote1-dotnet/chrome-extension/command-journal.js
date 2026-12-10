/* Durable command outcome metadata. Never stores raw page text, credentials, or answers. */
const COMMAND_JOURNAL_KEY="daikiCommandJournalV1",COMMAND_JOURNAL_TTL=7*86400000;
let journalTail=Promise.resolve();
function safeCommandResult(reply){
 const d=reply?.data, out={ok:reply?.ok===true};
 if(reply?.error)out.error=String(reply.error).slice(0,250);
 if(d&&typeof d==="object"){
  for(const k of ["clicked","submitted","verified","allVerified","elapsedMs","filled","failed","closed","reloaded","created","stable","completed","readyForReview","duplicateBlocked","sectionCount","id","tab_id","state","fieldCount","reason"]){
   if(["boolean","number"].includes(typeof d[k])||typeof d[k]==="string"&&["state","reason"].includes(k))out[k]=typeof d[k]==="string"?d[k].slice(0,100):d[k];
  }
  if(Array.isArray(d.results))out.results=d.results.slice(0,35).map((x,i)=>({index:Number.isInteger(x.index)?x.index:i,ok:x.ok===true,verified:x.verified===true}));
  if(d.receipt&&typeof d.receipt==="object")out.receipt={state:d.receipt.state,job_key:d.receipt.job_key,receipt_id:d.receipt.receipt_id};
 }
 return out;
}
async function readJournal(){const v=(await chrome.storage.local.get([COMMAND_JOURNAL_KEY]))[COMMAND_JOURNAL_KEY];return v&&typeof v==="object"?v:{};}
function journalWrite(message,state,reply=null,meta={}){
 if(!validRequestId(message.request_id)||message.op==="recover_command")return Promise.resolve();
 const work=journalTail.catch(()=>{}).then(async()=>{
  const all=await readJournal(),id=message.request_id,prior=all[id];
  all[id]={request_id:id,op:String(message.op).slice(0,40),tab_id:message.tabId??null,state,started_at:prior?.started_at||Date.now(),updated_at:Date.now(),...meta,...(reply?{outcome:safeCommandResult(reply)}:{})};
  const keep=Object.fromEntries(Object.entries(all).filter(([,v])=>Date.now()-v.updated_at<COMMAND_JOURNAL_TTL).sort((a,b)=>b[1].updated_at-a[1].updated_at).slice(0,1000));
  await chrome.storage.local.set({[COMMAND_JOURNAL_KEY]:keep});
 });
 journalTail=work;return work;
}
async function recoverCommand(id){
 if(!validRequestId(id))throw Error("invalid_request_id");
 await journalTail.catch(()=>{});
 const entry=(await readJournal())[id];
 if(entry)return {found:true,source:"persistent_command_journal",...entry,replayAllowed:false,verifyPortal:true};
 const old=(await readReceipts())[id];
 if(old)return {found:true,source:"legacy_receipt",request_id:id,...old,replayAllowed:false,fullOutcomeAvailable:false,verifyPortal:true};
 return {found:false,request_id:id,reason:"command_not_recorded_or_expired",replayAllowed:false,verifyPortal:true};
}
async function browserHealth(){
 const tabs=(await chrome.tabs.query({})).filter(t=>/^https?:\/\//.test(t.url||""));
 const entries=[];
 for(const t of tabs){
  let u;try{u=new URL(t.url);}catch{continue;}
  if(!/(^|\.)(linkedin\.com|computrabajo\.com|indeed\.com|bumeran\.com\.pe)$/.test(u.hostname))continue;
  const p=await effectiveHost(t).catch(()=>({granted:false}));
  entries.push({tab_id:t.id,origin:u.origin,status:t.status,discarded:!!t.discarded,frozen:!!t.frozen,permission:p.granted,active:t.active});
 }
 return {authorized:sessionAuthorized,connected:!!nativePort,openTabs:tabs.length,portals:entries,queue:commandQueue.length,activeLanes:runningJobs.size,maxParallel:MAX_PARALLEL,journalRetentionDays:7,rawPageDataStored:false};
}