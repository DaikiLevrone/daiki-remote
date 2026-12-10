/* Explicitly scoped Google Forms QA commit. Never applies to other destinations. */
const DAIKI_QA_FORM="https://docs.google.com/forms/d/e/1FAIpQLSehn23gymgzXqY4ZFoZX8N7XAHItbIpM3PWYPSZIB2uDMGppw";
const qaReceiptKey=id=>"daikiGoogleQaReceiptV1:"+id;
const qaReviewKey=id=>"daikiGoogleQaReviewV1:"+id;
function qaAllowed(url){const a=formAddress(url);return a?.kind==="google"&&a.key===DAIKI_QA_FORM&&a.account==="0";}
async function qaTab(message){
  ensureControlAuthorized();assertNotTimedOut(message);
  if(globalThis.DAIKI_GOOGLE_QA_ENABLED!==true)throw Error("qa_commit_not_enabled_on_this_device");
  const t=await chrome.tabs.get(message.tabId);
  if(!qaAllowed(t?.url)||t.status==="loading"||t.pendingUrl&&!qaAllowed(t.pendingUrl))throw Error("qa_form_not_allowlisted_or_unstable");
  return t;
}
// Executed in the isolated extension world. Returns hashes, not answer contents.
async function qaDocument({base,expectedUrl,expectedHash,click}){
  const allowed=()=>{
    const u=new URL(location.href),m=u.pathname.match(/^\/forms\/(?:u\/0\/)?d\/e\/([A-Za-z0-9_-]+)\/(?:viewform|formResponse)\/?$/);
    return u.origin==="https://docs.google.com"&&!!m&&u.origin+"/forms/d/e/"+m[1]===base&&(!u.searchParams.has("authuser")||u.searchParams.get("authuser")==="0")&&location.href===expectedUrl;
  };
  if(!allowed())return {ok:false,error:"qa_document_mismatch"};
  const engine=globalThis.__daikiFastFormsV6;
  if(!engine)return {ok:false,error:"qa_engine_missing"};
  const inspect=()=>{
    const scan=engine.scan();
    if(!Array.isArray(scan.fields)||!scan.fields.length||scan.missingRequired?.length)return null;
    const visible=el=>{const r=el.getBoundingClientRect(),s=getComputedStyle(el);return r.width>0&&r.height>0&&s.visibility!=="hidden"&&s.display!=="none"&&!el.disabled&&el.getAttribute("aria-disabled")!=="true";};
    const label=el=>String(el.getAttribute("aria-label")||el.innerText||el.value||"").replace(/\s+/g," ").trim().toLowerCase();
    const buttons=[...document.querySelectorAll('button,[role="button"],input[type="submit"]')].filter(visible);
    const final=buttons.filter(el=>/^(enviar|submit)$/.test(label(el)));
    if(final.length!==1||buttons.some(el=>/^(siguiente|continuar|next|continue|next step|siguiente paso)$/.test(label(el))))return null;
    const values=[];
    for(const f of scan.fields){
      const nodes=document.querySelectorAll(f.selector);
      if(nodes.length!==1)return null;
      const el=nodes[0];
      values.push([f.selector,f.question,f.label,f.type,f.checked??null,f.hasValue,el instanceof HTMLInputElement||el instanceof HTMLTextAreaElement||el instanceof HTMLSelectElement?el.value:el.isContentEditable?el.textContent:null]);
    }
    return {button:final[0],serialized:JSON.stringify([location.href,scan.headings,values]),fieldCount:scan.fields.length};
  };
  const first=inspect();if(!first)return {ok:false,error:"qa_final_section_not_ready"};
  const digest=Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",new TextEncoder().encode(first.serialized))),b=>b.toString(16).padStart(2,"0")).join("");
  const second=inspect();
  if(!allowed()||!second||second.serialized!==first.serialized)return {ok:false,error:"qa_draft_changed"};
  if(click){
    if(digest!==expectedHash)return {ok:false,error:"qa_review_snapshot_changed"};
    second.button.click();
    return {ok:true,clicked:true,hash:digest};
  }
  return {ok:true,hash:digest,fieldCount:first.fieldCount,finalButton:true};
}
async function qaCommit(message){
  const check=()=>{ensureControlAuthorized();assertNotTimedOut(message);};
  check();
  if(globalThis.DAIKI_GOOGLE_QA_ENABLED!==true)throw Error("qa_commit_not_enabled_on_this_device");
  const id=message.record_id;
  if(message.action!=="check"&&(!/^TEST-[0-9]{3,8}$/.test(id||"")))throw Error("qa_test_record_id_required");
  const rk=id?qaReceiptKey(id):null,vk=id?qaReviewKey(id):null;
  const prior=rk?(await chrome.storage.local.get([rk]))[rk]:null;
  if(message.action==="receipt")return {record_id:id,receipt:prior||null};
  if(prior)return {record_id:id,receipt:prior,duplicateBlocked:true};
  const tab=await qaTab(message);
  await fastFormOperation(tab.id,"scan");
  const snapshot=await inject(tab.id,qaDocument,[{base:DAIKI_QA_FORM,expectedUrl:tab.url,click:false}]);
  if(!snapshot?.ok)return {ready:false,reason:snapshot?.error||"qa_snapshot_failed"};
  if(message.action==="check")return {ready:true,scope:"confirmed_google_forms_test_copy",fieldCount:snapshot.fieldCount,finalButton:true,submitted:false};
  const record=await globalThis.__daikiCsvQueueV1.run({action:"record",dataset_id:message.dataset_id,record_id:id},check);
  if(record.mode!=="test"||record.state!=="simulated_submitted"||!/sint[eé]tic[oa]|synthetic|no encuesta real/i.test(record.values?.["Tipo de registro"]||""))throw Error("qa_validated_synthetic_record_required");
  if(message.action==="prepare"){
    const review={review_id:crypto.randomUUID(),dataset_id:message.dataset_id,record_id:id,tab_id:tab.id,hash:snapshot.hash,expires:Date.now()+180000};
    check();await chrome.storage.session.set({[vk]:review});
    return {ready:true,record_id:id,review_id:review.review_id,expires_in_seconds:180,fieldCount:snapshot.fieldCount,submitted:false};
  }
  if(message.action!=="submit"||message.confirm_reviewed!==true)throw Error("qa_explicit_review_confirmation_required");
  const review=(await chrome.storage.session.get([vk]))[vk];
  if(!review||review.expires<Date.now()||review.review_id!==message.review_id||review.dataset_id!==message.dataset_id||review.tab_id!==tab.id||review.hash!==snapshot.hash)throw Error("qa_review_missing_expired_or_changed");
  // The durable lock is written BEFORE clicking. Never retry an uncertain commit.
  const receipt={record_id:id,dataset_id:message.dataset_id,kind:"google_forms_test",state:"attempting",at:Date.now(),receipt_id:crypto.randomUUID()};
  check();await chrome.storage.local.set({[rk]:receipt});
  const save=async(state,detail)=>{receipt.state=state;receipt.detail=detail;receipt.updatedAt=Date.now();await chrome.storage.local.set({[rk]:receipt});return {record_id:id,receipt,submitted:state==="confirmed"};};
  try{
    const live=await qaTab(message);
    if(live.url!==tab.url)return await save("uncertain","url_changed_before_click");
    check();const result=await inject(tab.id,qaDocument,[{base:DAIKI_QA_FORM,expectedUrl:tab.url,expectedHash:review.hash,click:true}]);
    if(!result?.clicked)return await save("uncertain",result?.error||"click_not_confirmed");
    const until=Date.now()+14000;
    while(Date.now()<until){
      check();
      try{
        const t=await chrome.tabs.get(tab.id);
        if(t.status!=="loading"&&qaAllowed(t.url)){
          const ok=await inject(tab.id,()=>{const lines=String(document.body?.innerText||"").split(/\n/).map(v=>v.trim().toLowerCase().replace(/[.!]+$/,""));
            const recorded=lines.some(v=>["your response has been recorded","se registró tu respuesta","tu respuesta se ha registrado","se ha registrado tu respuesta","hemos registrado tu respuesta","se ha registrado la respuesta","tu respuesta ha sido registrada"].includes(v));
            const form=[...document.querySelectorAll('button,[role="button"],input[type=submit]')].some(el=>{const r=el.getBoundingClientRect();return r.width&&r.height&&/^(enviar|submit)$/i.test(String(el.getAttribute("aria-label")||el.innerText||el.value||"").trim());});
            return recorded&&!form;});
          if(ok)return await save("confirmed","google_forms_confirmation_observed");
        }
      }catch(_){}
      await new Promise(r=>setTimeout(r,250));
    }
    return await save("uncertain","confirmation_not_observed_do_not_retry");
  }catch(e){return await save("uncertain",String(e?.message||e).slice(0,160));}
}