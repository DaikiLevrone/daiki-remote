/* CareerOps browser adapter. Local native caller only. Durable exact-job lock. */
const CAREER_LOCK_PREFIX="daikiCareerCommitV1:";
async function careerOperation(m){
 const check=()=>{ensureControlAuthorized();assertNotTimedOut(m);};check();
 if(!["career_scan","career_fill","career_action","career_receipt","career_cv_select"].includes(m.op))throw Error("career_unknown_operation");
 if(m.op==="career_receipt"){
  if(typeof m.job_key!=="string"||!/^(linkedin:\d{5,20}|indeed:[a-z0-9]{8,32}|computrabajo:[a-f0-9]{32}|bumeran:\d{6,18})$/.test(m.job_key))throw Error("career_exact_job_required");
  const k=CAREER_LOCK_PREFIX+m.job_key;return {receipt:(await chrome.storage.local.get([k]))[k]||null};
 }
 let t=await safeGetTab(m.tabId);
 if(m.op==="career_scan"){
  for(let i=0;i<12&&(t.status==="loading"||t.pendingUrl&&t.pendingUrl!==t.url);i++){await new Promise(r=>setTimeout(r,200));check();t=await safeGetTab(m.tabId);}
 }
 if(t.status==="loading"||t.pendingUrl&&t.pendingUrl!==t.url)throw Error("career_tab_unstable");
 await guardedScript({target:{tabId:t.id},files:["careerops-dom.js"]});check();
 const exec=(action,payload)=>inject(t.id,async req=>{
  const a=globalThis.__daikiCareerDOMV10;if(!a)throw Error("career_dom_missing");
  if(location.href!==req.url&&req.action!=="observe")throw Error("career_navigation_changed");
  if(req.action==="scan")return a.stableScan(req.payload||{});
  if(req.action==="observe")return a.scan();
  if(req.action==="select_latest_cv")return a.selectLatestCv(req.payload);
  if(req.action==="fill")return a.fill(req.payload);
  if(req.action==="action")return a.action(req.payload);
  throw Error("career_unknown_action");
 },[{action,payload,url:t.url}]);
 let scan;
 for(let i=0;i<3;i++){
  try{
   scan=await exec("scan",{expectApplication:m.expect_application===true,expectedJobKey:m.job_key||null});check();
   if(scan?.stable===true||m.op!=="career_scan")break;
  }catch(e){
   if(m.op!=="career_scan"||!m.job_key||i===2||!/navigation_changed|tab_document_changed|tab_navigation_changed|career_unstable_form|career_review_changed|DOM|context.*destroyed/i.test(String(e?.message||e)))throw e;
  }
  if(m.op!=="career_scan"||!m.job_key||i===2)break;
  await new Promise(r=>setTimeout(r,200));check();
  t=await safeGetTab(m.tabId);
  await guardedScript({target:{tabId:t.id},files:["careerops-dom.js"]});check();
 }
 if(m.op==="career_scan"&&scan?.job?.key===m.job_key&&(scan.stable!==true||scan.unsupported?.length||["application_not_open","unrecognized_dialog"].includes(scan.phase))){
  try{
   const fallback=await fastFormOperation(t.id,"scan");
   if(fallback.url===t.url&&fallback.scope==="dialog")scan={...scan,recovery:{source:"stable_form_scan",diagnostic_only:true,fields:fallback.fields.map(({question,label,type,required,hasValue})=>({question,label,type,required,hasValue})),missingRequired:fallback.missingRequired,buttons:fallback.buttons.map(({text})=>({text}))}};
  }catch(e){scan={...scan,recovery:{source:"stable_form_scan",error:String(e?.message||e).slice(0,180)}};}
 }
 check();
 if(!scan||typeof scan!=="object"||!scan.job?.key||!scan.signature)throw Error("career_scan_empty_or_job_identity_unverified");
 if(m.op==="career_scan")return scan;
 if(scan.stable!==true||scan.job.key!==m.job_key||scan.signature!==m.signature||scan.phase!=="application_dialog")throw Error("career_stale_section");
 const k=CAREER_LOCK_PREFIX+scan.job.key;
 const old=(await chrome.storage.local.get([k]))[k];
 if(old)return {duplicateBlocked:true,receipt:old,submitted:old.state==="confirmed"};
 if(m.op==="career_cv_select")return exec("select_latest_cv",{job_key:m.job_key,signature:m.signature});
 if(m.op==="career_fill")return exec("fill",{job_key:m.job_key,signature:m.signature,answers:m.answers});
 if(!["next","submit"].includes(m.kind))throw Error("career_unknown_action_kind");
 if(m.kind==="next")return exec("action",{job_key:m.job_key,signature:m.signature,kind:"next",key:m.key});
 if(m.explicit_review!==true||typeof m.review_fingerprint!=="string"||m.review_fingerprint!==scan.reviewFingerprint||typeof m.reservation_id!=="string"||!/^[0-9a-f-]{36}$/i.test(m.reservation_id))throw Error("career_submission_requires_reservation_and_review");
 if(scan.unsupported.length||scan.fields.some(f=>!f.filled&&(f.required||f.type==="radio"))||scan.buttons.filter(b=>b.kind==="submit"&&b.key===m.key).length!==1)throw Error("career_final_form_not_ready");
 const lock={job_key:scan.job.key,tab_id:t.id,reservation_id:m.reservation_id,state:"attempting",at:Date.now()};
 // Persist before any potentially external mutation. No blind retry, even after restart.
 check();await chrome.storage.local.set({[k]:lock});
 const finish=async(state,evidence)=>{lock.state=state;lock.evidence=evidence||null;lock.updated_at=Date.now();await chrome.storage.local.set({[k]:lock});return {submitted:state==="confirmed",receipt:lock};};
 try{
  check();const r=await exec("action",{job_key:m.job_key,signature:m.signature,kind:"submit",key:m.key,explicit_review:true,review_fingerprint:m.review_fingerprint});
  if(!r?.clicked)return finish("uncertain",{reason:"click_not_verified"});
  const until=Date.now()+30000;
  while(Date.now()<until){
   check();try{
    const live=await chrome.tabs.get(t.id);
    if(live.status!=="loading"){
     await guardedScript({target:{tabId:t.id},files:["careerops-dom.js"]});
     const obs=await exec("observe");
     if(obs?.job?.key===m.job_key&&obs.evidence&&["dialog_confirmation","job_detail_applied"].includes(obs.evidence.kind))return finish("confirmed",obs.evidence);
    }
   }catch(_){}
   await new Promise(r=>setTimeout(r,300));
  }
  return finish("uncertain",{reason:"portal_confirmation_not_observed"});
 }catch(e){return finish("uncertain",{reason:String(e?.message||e).slice(0,140)});}
}
