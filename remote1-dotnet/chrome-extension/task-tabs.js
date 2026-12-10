/* Explicit task ownership. Existing user tabs are never adopted automatically. */
const TASK_TABS_KEY="daikiOwnedTaskTabsV2";
let taskTabTail=Promise.resolve();
async function taskTabs(){const x=(await chrome.storage.session.get([TASK_TABS_KEY]))[TASK_TABS_KEY];return x&&typeof x==="object"?x:{};}
function updateTaskTabs(fn){const p=taskTabTail.catch(()=>{}).then(async()=>{const x=await taskTabs();const result=await fn(x);await chrome.storage.session.set({[TASK_TABS_KEY]:x});return result;});taskTabTail=p;return p;}
function workPortal(url){try{const u=new URL(url);return u.protocol==="https:"&&/^(?:www\.|pe\.)?(?:linkedin\.com|indeed\.com|computrabajo\.com|bumeran\.com\.pe)$/.test(u.hostname)?u.origin:null;}catch{return null;}}
async function ownTaskTab(tab,url){
 if(!workPortal(url)||!Number.isInteger(tab?.id))return;
 await updateTaskTabs(async x=>{
  // Protect at most three active work tabs from memory saver; no cap on open tabs.
  const protectedCount=Object.values(x).filter(v=>v.protected===true).length;
  let protect=false;
  if(protectedCount<3){try{await chrome.tabs.update(tab.id,{autoDiscardable:false});protect=true;}catch(_){}}
  x[tab.id]={tab_id:tab.id,url,window_id:tab.windowId,created_at:Date.now(),state:"clean",protected:protect};
 });
}
async function markTaskDraft(m){
 if(!Number.isInteger(m.tabId)||!["click","type","fill_batch","dom_set","upload","form_flow","semantic_fill","career_fill","career_action"].includes(m.op))return;
 await updateTaskTabs(x=>{const t=x[m.tabId];if(t){t.state="draft_or_commit_pending";t.last_request_id=m.request_id||null;t.updated_at=Date.now();}});
}
chrome.tabs.onReplaced.addListener((added,removed)=>{updateTaskTabs(async x=>{const p=x[removed];if(!p)return;delete x[removed];const t=await chrome.tabs.get(added).catch(()=>null);if(t&&t.url===p.url&&t.windowId===p.window_id){x[added]={...p,tab_id:added};if(p.protected)await chrome.tabs.update(added,{autoDiscardable:false}).catch(()=>{});}}).catch(()=>{});});
chrome.tabs.onActivated.addListener(({tabId})=>{updateTaskTabs(x=>{if(x[tabId])x[tabId].state="user_viewed_review";}).catch(()=>{});});
chrome.tabs.onRemoved.addListener(id=>{updateTaskTabs(x=>{delete x[id];}).catch(()=>{});});
chrome.tabs.onUpdated.addListener((id,change,t)=>{if(change.url)updateTaskTabs(x=>{if(x[id]&&x[id].url!==change.url){x[id].state="navigation_changed_review";x[id].updated_at=Date.now();}}).catch(()=>{});});
async function recoverCleanTaskTab(id,expected=null){
 await taskTabTail.catch(()=>{});const x=await taskTabs();const t=await getResolvedTab(id);
 const owned=x[t.id];
 if(!owned||owned.state!=="clean"||owned.url!==t.url||owned.window_id!==t.windowId||expected&&expected!==t.url)throw accessError("task_tab_not_clean_or_identity_changed",t.id);
 if(t.active||t.pinned||t.audible)throw accessError("task_tab_active_or_in_use",t.id);
 const permission=await effectiveHost(t);if(!permission.granted)throw accessError("host_permission_not_granted",t.id);
 if(t.frozen&&!t.discarded)throw accessError("task_tab_frozen_requires_user_resume",t.id);
 if(!t.discarded&&t.status!=="unloaded")return {tab_id:t.id,reloaded:false,state:"already_loaded"};
 await chrome.tabs.reload(t.id);
 const end=Date.now()+14000;
 while(Date.now()<end){
  try{const live=await getResolvedTab(id);if(live.url!==owned.url)throw accessError("task_tab_identity_changed",id);if(live.status==="complete"&&!live.discarded)return {tab_id:live.id,reloaded:true,state:"recovered"};}catch(e){if(e.accessCode!=="tab_not_found")throw e;}
  await new Promise(r=>setTimeout(r,250));
 }
 throw accessError("task_tab_restore_timeout",id);
}
async function closeUnusedTasks(){
 await taskTabTail.catch(()=>{});const x=await taskTabs(),closed=[],skipped=[];
 for(const [key,p] of Object.entries(x)){
  const id=Number(key);const t=await chrome.tabs.get(id).catch(()=>null);
  if(!t)continue;
  if(p.state!=="clean"||t.active||t.pinned||t.audible||t.url!==p.url||t.windowId!==p.window_id){skipped.push(id);continue;}
  await chrome.tabs.remove(id);closed.push(id);
 }
 return {closed,skipped,ownedOnly:true};
}
let adaptiveParallel=3,fastStreak=0;
function observeCapacity(timing,reply){
 if(!reply.ok&&/capacity_busy|timeout|timed_out|no_response|connection_changed/i.test(String(reply.error))||timing.durationMs>7000){adaptiveParallel=Math.max(1,adaptiveParallel-1);fastStreak=0;}
 else if(reply.ok&&timing.durationMs<2000){if(++fastStreak>=8){adaptiveParallel=Math.min(3,adaptiveParallel+1);fastStreak=0;}}
 else fastStreak=0;
}