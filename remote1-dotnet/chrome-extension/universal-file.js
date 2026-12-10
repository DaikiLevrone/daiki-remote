/* Universal file actions. Owner selects the document locally, grants one exact tab,
   and can revoke at any time. No filesystem paths or raw executable operations. */
const UNIVERSAL_GRANT="daikiUniversalFileGrantV1", UNIVERSAL_TTL=30*60*1000, UNIVERSAL_MAX=4*1024*1024;
function universalValidateGrant(g,tab,now=Date.now()){
 if(!g||!g.file||now>=g.expires||!tab||g.tabId!==tab.id||g.url!==tab.url||tab.status!=="complete"||tab.discarded||tab.frozen||tab.pendingUrl&&tab.pendingUrl!==tab.url)throw Error("local_grant_or_fresh_tab_required");
 const u=new URL(tab.url);if(u.protocol!=="https:"||u.username||u.password)throw Error("invalid_tab_url");
 return g;
}
async function universalFileDigest(bytes){return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),x=>x.toString(16).padStart(2,"0")).join("");}
async function universalApplyFile(req){
 if(location.href!==req.url||document.readyState!=="complete")throw Error("document_changed");
 const elements=document.querySelectorAll(req.selector);
 if(elements.length!==1)throw Error("selector_not_unique");
 const el=elements[0],bytes=Uint8Array.from(atob(req.file.base64),c=>c.charCodeAt(0));
 if(bytes.length!==req.file.size||bytes.length<1||bytes.length>4*1024*1024)throw Error("invalid_file_size");
 const hash=Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),x=>x.toString(16).padStart(2,"0")).join("");
 if(hash!==req.file.sha256||location.href!==req.url||document.querySelectorAll(req.selector).length!==1||document.querySelector(req.selector)!==el||!el.isConnected)throw Error("document_or_file_changed");
 const f=new File([bytes],req.file.name,{type:req.file.mime}),dt=new DataTransfer();dt.items.add(f);
 if(req.action==="attach_file"){
  if(!(el instanceof HTMLInputElement)||el.type!=="file"||el.disabled||el.files?.length)throw Error("file_input_not_empty_or_unavailable");
  const rules=el.accept.split(",").map(x=>x.trim().toLowerCase()).filter(Boolean),n=f.name.toLowerCase(),t=f.type.toLowerCase();
  if(rules.length&&!rules.some(x=>x.startsWith(".")?n.endsWith(x):x.endsWith("/*")?t.startsWith(x.slice(0,-1)):x===t))throw Error("file_type_not_accepted");
  el.files=dt.files;el.dispatchEvent(new Event("input",{bubbles:true,composed:true}));el.dispatchEvent(new Event("change",{bubbles:true,composed:true}));
  return {dispatched:true,selected:el.files?.[0]?.name===f.name&&el.files[0].size===f.size,filename:f.name,size:f.size,sha256:hash,portal_persistence_verified:false};
 }
 if(req.action==="drop_file"){
  if(!el.getClientRects().length)throw Error("drop_target_not_visible");
  const r=el.getBoundingClientRect(),x=r.x+r.width/2,y=r.y+r.height/2;
  if(x<0||y<0||x>=innerWidth||y>=innerHeight||!el.contains(document.elementFromPoint(x,y)))throw Error("drop_target_obscured");
  for(const type of ["dragenter","dragover","drop"]){if(location.href!==req.url||!el.isConnected)throw Error("document_changed");el.dispatchEvent(new DragEvent(type,{bubbles:true,cancelable:true,composed:true,dataTransfer:dt,clientX:x,clientY:y}));}
  return {dispatched:true,filename:f.name,size:f.size,sha256:hash,synthetic:true,portal_persistence_verified:false};
 }
 throw Error("unsupported_action");
}
let universalQueue=Promise.resolve();
function universalSerial(fn){const p=universalQueue.then(fn);universalQueue=p.catch(()=>{});return p;}
async function universalGetGrant(){return (await chrome.storage.session.get(UNIVERSAL_GRANT))[UNIVERSAL_GRANT];}
async function universalClear(){await chrome.storage.session.remove(UNIVERSAL_GRANT);await chrome.alarms.clear(UNIVERSAL_GRANT);}
chrome.alarms.onAlarm.addListener(a=>{if(a.name===UNIVERSAL_GRANT)universalSerial(universalClear).catch(()=>{});});
chrome.tabs.onRemoved.addListener(id=>{universalSerial(async()=>{const g=await universalGetGrant();if(g?.tabId===id)await universalClear();}).catch(()=>{});});
chrome.tabs.onUpdated.addListener((id,change)=>{if(change.url||change.status==="loading")universalSerial(async()=>{const g=await universalGetGrant();if(g?.tabId===id)await universalClear();}).catch(()=>{});});
async function universalPanel(message,sender){
 if(sender.id!==chrome.runtime.id||sender.url!==chrome.runtime.getURL("universal-panel.html"))throw Error("owner_panel_required");
 return universalSerial(async()=>{
  if(message.action==="universal_revoke"){await universalClear();return {revoked:true};}
  if(message.action==="universal_tabs")return (await chrome.tabs.query({})).filter(t=>/^https:\/\//.test(t.url||"")).map(t=>({id:t.id,title:t.title,url:t.url,status:t.status}));
  if(message.action==="universal_grant"){
   ensureControlAuthorized();
   const t=await safeGetTab(message.tab_id);
   if(t.url!==message.expected_url||t.status!=="complete"||!t.url.startsWith("https://"))throw Error("tab_changed");
   const f=message.file;
   if(!f||typeof f.name!=="string"||!f.name||f.name.length>180||/[\\/\x00-\x1f]/.test(f.name)||f.name.includes("..")||typeof f.mime!=="string"||f.mime.length>120||typeof f.base64!=="string"||f.base64.length>Math.ceil(UNIVERSAL_MAX*4/3)+8)throw Error("invalid_file");
   const bytes=Uint8Array.from(atob(f.base64),c=>c.charCodeAt(0));if(!bytes.length||bytes.length>UNIVERSAL_MAX)throw Error("invalid_file_size");
   const sha256=await universalFileDigest(bytes),g={id:crypto.randomUUID(),tabId:t.id,url:t.url,expires:Date.now()+UNIVERSAL_TTL,file:{name:f.name,mime:f.mime||"application/octet-stream",size:bytes.length,sha256,base64:f.base64},used:false};
   universalValidateGrant(g,t);
   await chrome.storage.session.set({[UNIVERSAL_GRANT]:g});
   await chrome.alarms.create(UNIVERSAL_GRANT,{when:g.expires});
   return {grant_id:g.id,tab_id:g.tabId,url:g.url,filename:g.file.name,size:g.file.size,sha256,expires:g.expires};
  }
  if(message.action==="universal_local_action")return universalAction(message.envelope,()=>ensureControlAuthorized());
  throw Error("unsupported_panel_action");
 });
}
async function universalAction(m,check){
 check();
 if(!m||m.version!==1||!["attach_file","drop_file"].includes(m.action)||typeof m.selector!=="string"||m.selector.length<1||m.selector.length>500||!Number.isSafeInteger(m.tab_id)||m.confirm!==true||Object.keys(m).some(k=>!["version","action","tab_id","expected_url","grant_id","selector","confirm"].includes(k)))throw Error("invalid_action");
 const t=await safeGetTab(m.tab_id),g=universalValidateGrant(await universalGetGrant(),t);
 if(g.id!==m.grant_id||g.url!==m.expected_url||g.used)throw Error("grant_not_available");
 // Reserve before any side effect; uncertainty requires re-observation and a new grant.
 g.used=true;await chrome.storage.session.set({[UNIVERSAL_GRANT]:g});check();
 const current=await safeGetTab(m.tab_id);universalValidateGrant(g,current);
 try{return await inject(t.id,universalApplyFile,[{url:g.url,action:m.action,selector:m.selector,file:g.file}]);}finally{await universalClear();}
}
if(typeof module!=="undefined")module.exports={universalValidateGrant,universalApplyFile};