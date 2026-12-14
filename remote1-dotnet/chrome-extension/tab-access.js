/* Browser access: only Chrome-granted permissions; never bypass browser restrictions. */
const tabReplacementMap=new Map(),tabNavState=new Map();
const TAB_MAP_KEY="daikiTabReplacementsV1";
let lastAccessIssue=null;
function accessError(code,tabId,detail=""){
 const e=Error(code+(detail?": "+String(detail).slice(0,180):""));e.accessCode=code;e.tabId=tabId;
 lastAccessIssue={code,tabId,detail:String(detail).slice(0,180),at:Date.now()};return e;
}
function rememberTab(tab){
 if(!Number.isInteger(tab?.id))return;
 tabNavState.set(tab.id,{url:tab.url||"",pendingUrl:tab.pendingUrl||"",status:tab.status||"",windowId:tab.windowId,at:Date.now()});
 if(tabNavState.size>512){const first=tabNavState.keys().next().value;tabNavState.delete(first);}
}
function resolveTabIdSync(id){
 let cur=id;const seen=new Set();
 for(let i=0;i<12;i++){if(seen.has(cur))break;seen.add(cur);const rec=tabReplacementMap.get(cur);if(!rec||Date.now()-rec.at>30*60_000)break;cur=rec.newId;}
 return cur;
}
const tabMappingLoaded=(async()=>{
 try{
  const stored=(await chrome.storage.session.get([TAB_MAP_KEY]))[TAB_MAP_KEY]||{};
  for(const [k,v] of Object.entries(stored))if(Number.isInteger(+k)&&Number.isInteger(v?.newId)&&Date.now()-v.at<30*60_000&&!tabReplacementMap.has(+k))tabReplacementMap.set(+k,v);
  for(const t of await chrome.tabs.query({}))rememberTab(t);
 }catch(_){}
})();
function persistTabMappings(){
 try{const keep=[...tabReplacementMap].filter(([,v])=>Date.now()-v.at<30*60_000).sort((a,b)=>b[1].at-a[1].at).slice(0,128);return chrome.storage.session.set({[TAB_MAP_KEY]:Object.fromEntries(keep)});}catch(_){return Promise.resolve();}
}
chrome.tabs.onReplaced.addListener((added,removed)=>{
 const old=tabNavState.get(removed);
 tabReplacementMap.set(removed,{newId:added,at:Date.now(),oldUrl:old?.pendingUrl||old?.url||"",windowId:old?.windowId??null});
 if(controlledTabs.delete(removed))controlledTabs.add(added);
 if(currentControlTabId===removed)currentControlTabId=added;
 persistTabMappings().catch(()=>{});
 chrome.tabs.get(added).then(rememberTab).catch(()=>{});
});
chrome.tabs.onUpdated.addListener((id,change,tab)=>rememberTab(tab));
chrome.tabs.onRemoved.addListener(id=>{tabNavState.delete(id);controlledTabs.delete(id);if(currentControlTabId===id)currentControlTabId=null;});
function hostOrigin(url){try{const u=new URL(url);return ["http:","https:"].includes(u.protocol)&&!u.username&&!u.password?u.origin:null;}catch{return null;}}
async function getResolvedTab(id,{allowReplacement=true}={}){
 if(!Number.isInteger(id)||id<1)throw accessError("invalid_tab_id",id);
 await tabMappingLoaded;
 const resolved=resolveTabIdSync(id);
 if(resolved!==id&&!allowReplacement)throw accessError("tab_replaced_rescan_required",id);
 let t;try{t=await chrome.tabs.get(resolved);}catch(e){throw accessError("tab_not_found",id,e.message);}
 if(!hostOrigin(t.url))throw accessError("protected_or_unsupported_page",resolved);
 if(resolved!==id){
  const rec=tabReplacementMap.get(id);
  // Do not infer replacements from similar titles/URLs. Only the observed event,
  // with a matching destination URL and window, can recover a stale read.
  if(!rec?.oldUrl||rec.oldUrl!==t.url||rec.windowId!==null&&rec.windowId!==t.windowId)
   throw accessError("tab_replaced_rescan_required",id,"currentTabId="+resolved);
 }
 rememberTab(t);return t;
}
async function stableAccessTab(id,expectedUrl=null){
 const until=Date.now()+6500;
 let stable=0,prior="",t;
 do{
  t=await getResolvedTab(id,{allowReplacement:false});
  if(t.discarded||t.status==="unloaded")throw accessError("tab_discarded_requires_explicit_reload",id);
  if(t.frozen)throw accessError("tab_frozen_requires_user_resume",id);
  if(expectedUrl&&t.url!==expectedUrl)throw accessError("tab_navigation_changed_rescan_required",id);
  if(t.status==="complete"&&(!t.pendingUrl||t.pendingUrl===t.url)){
   const v=t.url;stable=v===prior?stable+1:1;prior=v;if(stable>=2)return t;
  }else{stable=0;prior="";}
  await new Promise(r=>setTimeout(r,140));
 }while(Date.now()<until);
 throw accessError("tab_loading_timeout",id);
}
async function effectiveHost(t){
 const origin=hostOrigin(t.url);
 if(!origin)throw accessError("protected_or_unsupported_page",t.id);
 const u=new URL(t.url);const granted=await chrome.permissions.contains({origins:[u.protocol+"//"+u.hostname+"/*"]});
 return {origin,granted};
}
function classifyInjection(e,t,permission){
 const msg=String(e?.message||e);
 if(/Cannot access contents|must request permission|Missing host permission|Cannot access a chrome/i.test(msg))
  return accessError("host_access_denied",t.id,permission?.granted?"Chrome declared permission present but script injection denied; inspect site access and profile": "Chrome has not granted this host; authorize via Chrome site access");
 if(/No tab with id|tab.*closed/i.test(msg))return accessError("tab_not_found",t.id);
 if(/frame.*(?:removed|not found)|document.*(?:unloaded|not found)|context.*destroyed/i.test(msg))return accessError("tab_document_changed",t.id);
 return e;
}
async function guardedScript(details){
 const id=details?.target?.tabId;
 const t=await stableAccessTab(id);
 const permission=await effectiveHost(t);
 if(!permission.granted)throw accessError("host_permission_not_granted",id,permission.origin);
 try{
  // Bind to the exact top-level document, not just the reusable tab identifier.
  const probe=await chrome.scripting.executeScript({target:{tabId:t.id},func:()=>({href:location.href,ready:document.readyState})});
  const p=probe?.[0];if(!p?.documentId||p.result?.href!==t.url||p.result?.ready==="loading")throw accessError("tab_document_changed",id);
  const now=await chrome.tabs.get(t.id);
  if(now.url!==t.url||now.status==="loading"||now.pendingUrl&&now.pendingUrl!==now.url)throw accessError("tab_navigation_changed_rescan_required",id);
  const out=await chrome.scripting.executeScript({...details,target:{tabId:t.id,documentIds:[p.documentId]}});
  if(!out?.length)throw accessError("tab_document_result_missing",id);
  return out;
 }catch(e){throw classifyInjection(e,t,permission);}
}
// Cross-origin iframe access is limited to frames Chrome has actually granted.
// Never disable site isolation or read the top document's inaccessible frame DOM.
async function grantedFormFrames(tabId){
  const t=await stableAccessTab(tabId);
  const top=await effectiveHost(t);
  if(!top.granted)throw accessError("host_permission_not_granted",tabId,top.origin);
  let results;
  try{
    results=await chrome.scripting.executeScript({
      target:{tabId:t.id,allFrames:true},
      func:()=>({href:location.href,ready:document.readyState})
    });
  }catch(e){throw classifyInjection(e,t,top);}
  const now=await chrome.tabs.get(t.id);
  if(now.url!==t.url||now.status==="loading"||(now.pendingUrl&&now.pendingUrl!==now.url))
    throw accessError("tab_navigation_changed_rescan_required",tabId);
  const allowed=[];
  for(const part of results||[]){
    const href=part?.result?.href,origin=hostOrigin(href);
    if(!origin||part.result.ready==="loading"||!Number.isInteger(part.frameId)||
       typeof part.documentId!=="string"||part.documentId.length<8)continue;
    const u=new URL(href);
    const permission=await chrome.permissions.contains({origins:[u.protocol+"//"+u.hostname+"/*"]});
    if(permission)allowed.push({frameId:part.frameId,documentId:part.documentId,url:href,origin});
  }
  if(!allowed.some(v=>v.frameId===0&&v.url===t.url))
    throw accessError("top_document_changed_during_frame_scan",tabId);
  return allowed.slice(0,16);
}
async function guardedFormFrameScript(tabId,frame,details){
  if(!frame||!Number.isInteger(frame.frameId)||frame.frameId<=0||
     typeof frame.documentId!=="string"||!hostOrigin(frame.url))
    throw accessError("invalid_frame_reference",tabId);
  const t=await stableAccessTab(tabId);
  const top=await effectiveHost(t);
  if(!top.granted)throw accessError("host_permission_not_granted",tabId,top.origin);
  const u=new URL(frame.url);
  if(!await chrome.permissions.contains({origins:[u.protocol+"//"+u.hostname+"/*"]}))
    throw accessError("frame_host_permission_not_granted",tabId,u.origin);
  const target={tabId:t.id,documentIds:[frame.documentId]};
  try{
    const probe=await chrome.scripting.executeScript({
      target,func:()=>({href:location.href,ready:document.readyState})
    });
    if(probe?.length!==1||probe[0].frameId!==frame.frameId||
       probe[0].documentId!==frame.documentId||probe[0].result?.href!==frame.url||
       probe[0].result?.ready==="loading")
      throw accessError("iframe_document_changed_rescan_required",tabId);
    const now=await chrome.tabs.get(t.id);
    if(now.url!==t.url||now.status==="loading"||(now.pendingUrl&&now.pendingUrl!==now.url))
      throw accessError("tab_navigation_changed_rescan_required",tabId);
    const results=await chrome.scripting.executeScript({...details,target});
    if(results?.length!==1||results[0].frameId!==frame.frameId||
       results[0].documentId!==frame.documentId)
      throw accessError("iframe_document_changed_rescan_required",tabId);
    return results;
  }catch(e){throw classifyInjection(e,t,{granted:true});}
}

async function diagnoseTabAccess(id){
 await tabMappingLoaded;const resolved=resolveTabIdSync(id);
 const base={requestedTabId:id,resolvedTabId:resolved,replaced:resolved!==id,declaredOrigins:chrome.runtime.getManifest().host_permissions||[]};
 let t;try{t=await getResolvedTab(id);}catch(e){return {...base,ok:false,reason:e.accessCode||"tab_error",detail:shortError(e)};}
 const permission=await effectiveHost(t);
 const info={...base,origin:permission.origin,permissionContains:permission.granted,tabStatus:t.status,pendingNavigation:!!t.pendingUrl&&t.pendingUrl!==t.url};
 if(!permission.granted)return {...info,ok:false,reason:"host_permission_not_granted"};
 try{
  const probe=await guardedScript({target:{tabId:t.id},func:()=>({origin:location.origin,readyState:document.readyState})});
  return {...info,ok:true,scriptAccess:probe[0]?.result?.origin===permission.origin,readyState:probe[0]?.result?.readyState};
 }catch(e){return {...info,ok:false,scriptAccess:false,reason:e.accessCode||"script_access_failed",detail:shortError(e)};}
}