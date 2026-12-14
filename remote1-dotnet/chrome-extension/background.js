importScripts("csv-queue.js","test-commit-policy.js","test-commit.js","careerops-bridge.js","universal-file.js");
/* Daiki Remote Chrome Bridge - persistent profile authorization.
   No passwords, cookies, tokens or raw profile directory are exported. */
const HOST = "dev.daiki.remote_chrome";
// DAIKI_PERSISTENT_V5: no fixed authorization deadline.
let nativePort = null;
let profileAlias = "";
let sessionAuthorized = false;
let activeCommands = new Set(); // DAIKI_V4_ACTIVE_COMMANDS
// Only a tab explicitly acted upon may show a control indicator.
const controlledTabs = new Set();
const createdGroups = new Map(); // windowId -> only groups owned by Daiki Remote
let currentControlTabId = null;
let groupIdleTimer = null;
let groupRevision = 0;
let lastActionAt = 0;
let badgeTimer = null;
// DAIKI_NATIVE_RECOVERY_V1: connection watchdog and safe native request ledger.
const RECONNECT_ALARM="daiki-native-reconnect",WATCHDOG_ALARM="daiki-native-watchdog";
const LEDGER_KEY="daikiChromeMutationLedgerV1",RECEIPT_KEY="daikiChromeMutationReceiptsV1";
let receiptCache=null;
const MUTATIONS=new Set(["click","type","fill_batch","dom_set","upload","navigate",
  "focus","scroll","tab_create","tab_duplicate","tab_close","tab_reload","stop","form_flow","csv_import","csv_test","qa_commit","career_fill","career_action","career_cv_select","semantic_fill","resume_task","close_unused_tasks","browser_action"]);
let connectInFlight=null,reconnectTimer=null,reconnectAttempts=0,lastConnectedAt=0,lastDisconnectedAt=0,nativeEpoch=0;
let lastDisconnectReason="",commandQueue=[],ledgerCache=null;
const runningJobs=new Set(),readVisualTasks=new Map();
const MAX_PARALLEL=3;
const GLOBAL_BARRIERS=new Set(["tab_create","tab_duplicate","tab_close","tab_reload","focus","stop","resume_task","close_unused_tasks"]);
function laneFor(message){return Number.isInteger(message.tabId)?"tab:"+resolveTabIdSync(message.tabId):"control";}
function isWrite(message){return !RETRYABLE_READS.has(message.op)&&message.op!=="dom_wait"&&message.op!=="screenshot";}
function isBarrier(message){return GLOBAL_BARRIERS.has(message.op);}
function canStart(job,index){
  if(runningJobs.size>=adaptiveParallel)return false;
  if([...runningJobs].some(x=>isBarrier(x.message)))return false;
  if(commandQueue.slice(0,index).some(x=>isBarrier(x.message)))return false;
  if(isBarrier(job.message))return index===0&&runningJobs.size===0;
  if([...runningJobs].some(x=>laneFor(x.message)===laneFor(job.message)))return false;
  if(commandQueue.slice(0,index).some(x=>laneFor(x.message)===laneFor(job.message)))return false;
  if(isWrite(job.message)&&([...runningJobs].some(x=>isWrite(x.message))||commandQueue.slice(0,index).some(x=>isWrite(x.message))))return false;
  return true;
}
let nativeTiming={op:"",durationMs:0,queueMs:0,at:0,ok:true},slowNativeCalls=0,nativeTimeouts=0;
const MAX_QUEUE=40,LEDGER_TTL=30*60_000;
function cancelRecovery(){
  clearTimeout(reconnectTimer);reconnectTimer=null;
  chrome.alarms.clear(RECONNECT_ALARM).catch(()=>{});
}
function scheduleRecovery(reason){
  if(!sessionAuthorized||nativePort)return;
  lastDisconnectReason=String(reason||"native_disconnected").slice(0,160);
  const delay=Math.min(60_000,1500*(2**Math.min(6,reconnectAttempts++)));
  clearTimeout(reconnectTimer);
  reconnectTimer=setTimeout(()=>{reconnectTimer=null;connect().catch(()=>{});},delay);
  chrome.alarms.create(RECONNECT_ALARM,{when:Date.now()+Math.max(30_000,delay)});
  chrome.alarms.create(WATCHDOG_ALARM,{periodInMinutes:1});
}
function replyTo(port,reply){
  if(port!==nativePort||!sessionAuthorized)return false;
  try{port.postMessage(reply);return true;}catch(e){
    const reason="native_reply_failed: "+String(e?.message||e);
    lastDisconnectReason=reason.slice(0,160);
    if(port===nativePort){try{port.disconnect();}catch(_){}
      nativeDisconnected(port,lastDisconnectReason);}
    return false;
  }
}
function shortError(e){return String(e?.message||e||"unknown_error").slice(0,400);}
function validRequestId(id){return typeof id==="string"&&/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(id);}
async function readReceipts(){
  if(receiptCache)return receiptCache;
  const saved=(await chrome.storage.local.get([RECEIPT_KEY]))?.[RECEIPT_KEY];
  const entries=Object.entries(saved&&typeof saved==="object"?saved:{})
    .filter(([,v])=>v&&Number.isFinite(v.at)&&Date.now()-v.at<24*60*60_000);
  receiptCache=Object.fromEntries(entries);return receiptCache;
}
async function noteReceipt(message,state,semanticKey=null){
  if(!validRequestId(message.request_id)&&!semanticKey)return;
  const receipts=await readReceipts();
  const entry={state,op:String(message.op).slice(0,30),tabId:message.tabId??null,at:Date.now()};
  if(validRequestId(message.request_id))receipts[message.request_id]=entry;
  if(semanticKey)receipts[semanticKey]=entry;
  receiptCache=Object.fromEntries(Object.entries(receipts).sort((a,b)=>b[1].at-a[1].at).slice(0,100));
  await chrome.storage.local.set({[RECEIPT_KEY]:receiptCache});
}
async function requestKey(message){
  const stable=validRequestId(message.request_id)?{request_id:message.request_id}:message;
  const bytes=new TextEncoder().encode(JSON.stringify(stable));
  const digest=await crypto.subtle.digest("SHA-256",bytes);
  return Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,"0")).join("");
}
async function readLedger(){
  if(ledgerCache)return ledgerCache;
  if(!chrome.storage.session)throw Error("mutation_guard_unavailable");
  const saved=(await chrome.storage.session.get(LEDGER_KEY))?.[LEDGER_KEY];
  ledgerCache=saved&&typeof saved==="object"?saved:{};
  for(const [key,v] of Object.entries(ledgerCache))
    if(!v||!Number.isFinite(v.at)||Date.now()-v.at>LEDGER_TTL)delete ledgerCache[key];
  return ledgerCache;
}
async function noteMutation(key,state){
  const ledger=await readLedger();ledger[key]={state,at:Date.now()};
  ledgerCache=Object.fromEntries(Object.entries(ledger).sort((a,b)=>b[1].at-a[1].at).slice(0,120));
  await chrome.storage.session.set({[LEDGER_KEY]:ledgerCache});
}
function assertNotTimedOut(message){
  if(message.__daikiEpoch!==undefined&&message.__daikiEpoch!==nativeEpoch)
    throw Error("request_connection_changed_verify_before_retry");
  if(message.__daikiCancelled||(message.__daikiDeadline&&Date.now()>message.__daikiDeadline))
    throw Error("request_timed_out_verify_before_retry");
}
const RETRYABLE_READS=new Set(["recover_command","health_check","host_access","status","tabs","tab_find","tab_info","read","read_fast",
  "form_scan","dom_inspect","dom_links","dom_tables","dom_meta","dom_search","ui_status","image_list","image_read","screenshot","csv_status","csv_record","career_scan","career_receipt"]);
function transientReadError(e){
  if(["tab_not_found","tab_loading_timeout","tab_document_changed","tab_document_result_missing","tab_navigation_changed_rescan_required"].includes(e?.accessCode))return true;
  return /timeout|timed out|disconnected|no se obtuvo respuesta|context.*destroyed|frame.*removed|frame.*not found|execution context|could not establish connection/i
    .test(String(e?.message||e).replace(/\s+/g," "))||/career_tab_unstable|form_render_not_stable_rescan|career_unstable_form|computrabajo_questionnaire_loading/i.test(String(e?.message||e));
}
async function runReadWithSafeRetry(message){
  for(let attempt=0;;attempt++){
    assertNotTimedOut(message);
    try{
      if(RETRYABLE_READS.has(message.op)&&message.op!=="host_access"&&Number.isInteger(message.tabId)){
        const original=message.__originalTabId??message.tabId;
        message.__originalTabId=original;
        let tab=await getResolvedTab(original);
        if((tab.discarded||tab.status==="unloaded")&&["form_scan","read_fast","read","dom_inspect","career_scan"].includes(message.op)){const owned=(await taskTabs())[tab.id];if(owned?.state==="clean"){const restored=await recoverCleanTaskTab(original);tab=await getResolvedTab(restored.tab_id,{allowReplacement:false});}}
        message.tabId=tab.id;
      }
      return await runCommand(message);
    }
    catch(e){
      if(!RETRYABLE_READS.has(message.op)||attempt>=3||!transientReadError(e))
        throw e;
      await new Promise(resolve=>setTimeout(resolve,250));
      assertNotTimedOut(message);
    }
  }
}
// For a final application submit, guard the semantic action across DIFFERENT request IDs.
// This intentionally never attempts to replay a submit after an uncertain result.
async function finalApplicationKey(message){
  if(message.op!=="click"||!Number.isInteger(message.tabId)||
     typeof message.selector!=="string")return null;
  try{
    const details=await inject(message.tabId, selector=>{
      const el=document.querySelector(selector);
      if(!el)return null;
      const label=[el.getAttribute("aria-label"),el.innerText,el.textContent,
        el.getAttribute("value"),el.getAttribute("title")].filter(Boolean).join(" ").trim();
      const finalSubmit=/enviar\s+(?:mi\s+)?solicitud|enviar\s+postulaci[oó]n|confirmar\s+postulaci[oó]n|finalizar\s+solicitud|submit\s+(?:my\s+)?application|send\s+application|complete\s+application/i
        .test(label.replace(/\s+/g," "));
      if(!finalSubmit)return null;
      const u=new URL(location.href);
      const jobId=u.searchParams.get("currentJobId")||u.searchParams.get("jobId")||u.pathname.match(/\/jobs\/view\/(\d+)/)?.[1]||"";
      return {label:label.toLowerCase().slice(0,80),
        context:jobId?u.origin+"/jobs/?job="+jobId:u.origin+u.pathname};
    },[message.selector]);
    if(!details?.label)return null;
    const fingerprint=JSON.stringify(details.context.includes("?job=")?
      {context:details.context,action:"final-application-submit"}:
      {tabId:message.tabId,context:details.context,label:details.label,selector:message.selector});
    const digest=await crypto.subtle.digest("SHA-256",new TextEncoder().encode(fingerprint));
    return "final-submit-"+Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,"0")).join("");
  }catch(_){return null;}
}
async function executeNative(message,job){
  const mutating=MUTATIONS.has(message.op),rid=message.rid;
  const epoch=nativeEpoch;
  const started=Date.now();
  let key=null,commitKey=null;
  if(mutating){
    if(Number.isInteger(message.tabId)){await tabMappingLoaded;if(resolveTabIdSync(message.tabId)!==message.tabId)throw accessError("tab_replaced_rescan_required",message.tabId,"currentTabId="+resolveTabIdSync(message.tabId));}

    key=await requestKey(message);
    if(epoch!==nativeEpoch||!sessionAuthorized)throw Error("connection_changed_before_execution");
    commitKey=await finalApplicationKey(message);
    if(epoch!==nativeEpoch||!sessionAuthorized)throw Error("connection_changed_before_execution");
    const ledger=await readLedger();
    const receipts=await readReceipts();
    const persisted=validRequestId(message.request_id)?receipts[message.request_id]:null;
    const semantic=commitKey?receipts[commitKey]:null;
    const previous=persisted||semantic||ledger[key]||(commitKey?ledger[commitKey]:null);
    if(previous)return {rid,ok:false,error:"mutation_not_repeated_verify_page_state",
      recovery:{duplicateBlocked:true,priorState:previous.state,
        finalApplication:!!commitKey}};
    // Persist before execution; a final submit remains protected even if the RID changes.
    await noteMutation(key,"started");
    if(commitKey)await noteMutation(commitKey,"started");
    await noteReceipt(message,"started",commitKey);
  }
  const readBudget=["form_scan","read_fast","career_scan","dom_links","dom_inspect"].includes(message.op)?25_000:18_000;
  const ms=Math.max(1,(mutating?45_000:readBudget)-(Date.now()-started));
  message.__daikiDeadline=Date.now()+ms;
  message.__daikiEpoch=epoch;
  let timeout;
  const timed=new Promise((_,reject)=>{timeout=setTimeout(()=>{
    message.__daikiCancelled=true;
    reject(Error(mutating?"mutation_timed_out_verify_before_retry":"read_timed_out_retry_safe"));
  },ms);});
  try{
    assertNotTimedOut(message);
    const operation=runReadWithSafeRetry(message);
    job.tail=operation.then(data=>{if(message.op==='semantic_fill')job.semanticOutcome=data;},()=>{});
    const data=await Promise.race([operation,timed]);
    if(mutating){await noteMutation(key,"completed");if(commitKey)await noteMutation(commitKey,"completed");await noteReceipt(message,"completed",commitKey);}
    return {rid,ok:true,data};
  }catch(e){
    if(mutating){await noteMutation(key,"uncertain");if(commitKey)await noteMutation(commitKey,"uncertain");await noteReceipt(message,"uncertain",commitKey);}
    return {rid,ok:false,error:shortError(e),recovery:{verifyBeforeRetry:mutating}};
  }finally{clearTimeout(timeout);}
}
function queueNative(port,message){
  if(!Number.isInteger(message?.rid)||port!==nativePort||!sessionAuthorized)return;
  if(commandQueue.length+runningJobs.size>=MAX_QUEUE){
    replyTo(port,{rid:message.rid,ok:false,error:"native_queue_full_retry_later"});return;
  }
  commandQueue.push({port,message,queuedAt:Date.now()});
  drainNative().catch(e=>{lastDisconnectReason="queue_failure: "+shortError(e);});
}
async function drainNative(){
  while(runningJobs.size<adaptiveParallel){
    commandQueue=commandQueue.filter(x=>x.port===nativePort&&sessionAuthorized);
    const index=commandQueue.findIndex(canStart);
    if(index<0)return;
    const job=commandQueue.splice(index,1)[0];
    runningJobs.add(job);
    runQueuedJob(job).catch(e=>{lastDisconnectReason="queue_failure: "+shortError(e);})
      .finally(()=>{runningJobs.delete(job);drainNative().catch(()=>{});});
  }
}
async function runQueuedJob(job){
  const {port,message,queuedAt}=job;
  if(port!==nativePort||!sessionAuthorized)return;
  const began=Date.now(),epoch=nativeEpoch;let reply;
  const durable=MUTATIONS.has(message.op)&&validRequestId(message.request_id);
  try{
    if(durable){
      await journalTail.catch(()=>{});
      const prior=(await readJournal())[message.request_id];
      if(prior){reply={rid:message.rid,ok:false,error:"command_already_recorded_recover_by_request_id",recovery:{state:prior.state,verifyBeforeRetry:true}};}
      else{await journalWrite(message,"started");await markTaskDraft(message);reply=await executeNative(message,job);}
    }else reply=await executeNative(message,job);
  }catch(e){reply={rid:message.rid,ok:false,error:shortError(e)};}
  if(durable&&reply.error!=="command_already_recorded_recover_by_request_id"){
    try{await journalWrite(message,reply.ok?(message.op==="semantic_fill"&&reply.data?.allVerified!==true?"partial":"completed"):"uncertain",reply,{duration_ms:Date.now()-began});}
    catch(e){reply={rid:message.rid,ok:false,error:"command_journal_write_failed_verify_page",recovery:{verifyBeforeRetry:true}};}
  }
  nativeTiming={op:String(message.op||"").slice(0,30),durationMs:Date.now()-began,
    queueMs:began-queuedAt,at:Date.now(),ok:reply.ok};
  observeCapacity(nativeTiming,reply);
  if(nativeTiming.durationMs>5000)slowNativeCalls++;
  if(String(reply.error||"").includes("timed_out"))nativeTimeouts++;
  if(validRequestId(message.request_id))reply.request_id=message.request_id;
  replyTo(port,reply);
  if(Number.isInteger(message.tabId)&&epoch===nativeEpoch){
    const visual=readVisualTasks.get(message.rid);
    if(visual){readVisualTasks.delete(message.rid);visual.finally(()=>{if(epoch===nativeEpoch)return overlayComplete(message.tabId,message.rid);}).catch(()=>{});}
    else if(activeCommands.has(message.rid))overlayComplete(message.tabId,message.rid).catch(()=>{});
  }
  if(message.op==="stop"&&reply.ok){commandQueue=[];await disable();}
  // Never release a lane while a timed-out DOM operation may still be executing.
  if(job.tail)await job.tail;
  if(durable&&message.op==='semantic_fill'&&!reply.ok&&job.semanticOutcome?.submitted===false&&job.semanticOutcome?.stable===true){const data=job.semanticOutcome;await journalWrite(message,data.allVerified===true&&data.failed===0?'completed':'partial',{ok:true,data},{late_completion:true,duration_ms:Date.now()-began});}
}
function nativeDisconnected(port,reasonOverride){
  if(nativePort!==port)return;
  const reason=reasonOverride||chrome.runtime.lastError?.message||"native_port_disconnected";
  const lived=Date.now()-lastConnectedAt;
  nativePort=null;nativeEpoch++;lastDisconnectedAt=Date.now();
  if(lived>15_000)reconnectAttempts=0;
  commandQueue=commandQueue.filter(job=>job.port!==port);
  readVisualTasks.clear();activeCommands.clear();lastActionAt=0;
  scheduleBadge();cleanupOwnedTabs().catch(()=>{});
  scheduleRecovery(reason);
}
function activeNow() {
  return !!nativePort && sessionAuthorized &&
    (activeCommands.size > 0 || Date.now() - lastActionAt < 1250);
}
function updateBadge(){
  setBadge(activeNow());
}
function scheduleBadge() {
  if (badgeTimer) clearTimeout(badgeTimer);
  updateBadge();
  if (activeCommands.size > 0) {
    badgeTimer=setTimeout(()=>{
      if (activeCommands.size && Date.now()-lastActionAt>8500)
        activeCommands.clear();
      scheduleBadge();
    }, 8500);
  } else if (activeNow()) {
    badgeTimer=setTimeout(updateBadge, 1300);
  }
}
async function overlayComplete(tabId,rid) {
  if(!activeCommands.has(rid))return;
  activeCommands.delete(rid);
  lastActionAt=Date.now();
  // The completion event is independent from the native reply.
  try { await overlayMessage(tabId,{action:"complete",rid}); } catch(_){}
  scheduleBadge();
  scheduleGroupIdle();
}

function validAlias(value) {
  return /^[a-zA-Z0-9_-]{1,32}$/.test(value || "");
}
function safeTab(tab) {
  return tab && /^https?:\/\//i.test(tab.url || "");
}
async function getState() {
  const s = await chrome.storage.local.get(["alias", "persistentAuthorized"]);
  return { alias: s.alias || "daiki", authorized: s.persistentAuthorized === true };
}
function setBadge(enabled) {
  chrome.action.setBadgeText({ text: enabled ? "ON" : "" });
  if (enabled) chrome.action.setBadgeBackgroundColor({ color: "#141414" });
}

// ------------------------------------------------------------------
// Visible, user-revocable control indicator for the selected profile.
// The content script is responsible only for visualization.
// ------------------------------------------------------------------
async function overlayMessage(tabId, info) {
  const message = { kind: "daiki:overlay", ...info };
  try {
    return await chrome.tabs.sendMessage(tabId, message);
  } catch (_) {
    try {
      await guardedScript({
        target: { tabId }, files: ["overlay.js"]
      });
      return await chrome.tabs.sendMessage(tabId, message);
    } catch (_) { return false; }
  }
}
function overlaySession(tabId) {
  return {
    action: "state", alias: profileAlias || "daiki",
    authorized: sessionAuthorized,
    connected: !!nativePort && sessionAuthorized,
    selectedTab: Number.isInteger(tabId) && tabId === currentControlTabId
  };
}
async function overlaySyncAll() {
  // Never broadcast the indicator to every open page.
  await Promise.allSettled([...controlledTabs].map(tabId =>
    overlayMessage(tabId, overlaySession(tabId))
  ));
}
async function ensureTabGroup(tabId) {
  if (!chrome.tabGroups || !chrome.tabs.group) return;
  const tab = await chrome.tabs.get(tabId);
  if (!safeTab(tab)) return;
  let groupId = createdGroups.get(tab.windowId);
  if (tab.groupId === groupId && Number.isInteger(groupId)) return;
  // Respect existing tab groups created by the user or another extension.
  if (Number.isInteger(tab.groupId) && tab.groupId !== -1) return;
  if (Number.isInteger(groupId)) {
    try {
      await chrome.tabs.group({tabIds: [tabId], groupId});
      return;
    } catch (_) {
      createdGroups.delete(tab.windowId);
    }
  }
  groupId = await chrome.tabs.group({tabIds: [tabId]});
  createdGroups.set(tab.windowId, groupId);
  await chrome.tabGroups.update(groupId, {
    title: "Daiki Remote · Trabajo", color: "grey", collapsed: false
  });
}
async function cleanupOwnedTabs() {
  groupRevision++;
  clearTimeout(groupIdleTimer);
  groupIdleTimer = null;
  const ids = [...controlledTabs];
  controlledTabs.clear();
  currentControlTabId = null;
  await Promise.allSettled(ids.map(tabId =>
    overlayMessage(tabId, {action: "stop"})
  ));
  // Undo only the grouping we created, never someone else's groups.
  for (const tabId of ids) {
    try {
      const tab = await chrome.tabs.get(tabId);
      if (createdGroups.get(tab.windowId) === tab.groupId)
        await chrome.tabs.ungroup(tabId);
    } catch (_) {}
  }
  createdGroups.clear();
}
function scheduleGroupIdle() {
  clearTimeout(groupIdleTimer);
  if (activeCommands.size || currentControlTabId === null) return;
  const revision = ++groupRevision;
  groupIdleTimer = setTimeout(() => {
    if (revision === groupRevision && activeCommands.size === 0)
      cleanupOwnedTabs().catch(() => {});
  }, 12000);
}
async function selectControlledTab(tabId) {
  groupRevision++;
  clearTimeout(groupIdleTimer);
  const previous = currentControlTabId;
  currentControlTabId = tabId;
  controlledTabs.add(tabId);
  if (Number.isInteger(previous) && previous !== tabId)
    await overlayMessage(previous, {action: "unselect"});
  await overlayMessage(tabId, overlaySession(tabId));
  // DAIKI_BACKGROUND_V1: background form work must never regroup,
  // activate, or visibly rearrange the user's existing tabs.
  // Explicit foreground focus may group the selected tab separately.
}
function beginReadVisual(tabId,rid){
  const task=overlayActivity(tabId,"read",null,rid).catch(()=>{});
  readVisualTasks.set(rid,task);
}
async function overlayActivity(tabId, op, selector = null, rid = null) {
  const epoch=nativeEpoch;
  await selectControlledTab(tabId);
  if(epoch!==nativeEpoch||!sessionAuthorized)return;
  let pointer;
  if (selector) {
    try {
      pointer = await inject(tabId, css => {
        const el = document.querySelector(css);
        if (!el) throw Error("Elemento no encontrado");
        el.scrollIntoView({ block: "center", behavior: "instant" });
        const r = el.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0) throw Error("Elemento no visible");
        return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      }, [selector]);
    } catch (e) {
      // The command itself will still validate or reject the element.
      pointer = undefined;
    }
  }
  if(Number.isInteger(rid)){
    activeCommands.add(rid);
    lastActionAt=Date.now();
    scheduleBadge();
  }
  const response=await overlayMessage(tabId,{action:"activity",op,pointer,rid});
  // Animate visibly before a click/type, while keeping reads nonblocking.
  if(pointer && ["click","type","upload","drag"].includes(op)){
    const ms=Math.min(465,Math.max(0,Number(response?.motionMs)||165));
    await new Promise(resolve=>setTimeout(resolve,ms));
  }
}

function disconnect(){
  cancelRecovery();
  const old=nativePort;nativePort=null;nativeEpoch++;
  if(old)try{old.disconnect();}catch(_){}
  commandQueue=[];readVisualTasks.clear();activeCommands.clear();lastActionAt=0;
  scheduleBadge();cleanupOwnedTabs().catch(()=>{});
}
async function disable() {
  sessionAuthorized = false;
  disconnect();
  await chrome.storage.local.set({ persistentAuthorized: false, enabledUntil: 0 });
  await chrome.alarms.clear("daiki-bridge-expire");
  await overlaySyncAll();
}
async function connect(){
  if(connectInFlight)return connectInFlight;
  connectInFlight=(async()=>{
    const state=await getState();
    if(!state.authorized||!validAlias(state.alias)){
      sessionAuthorized=false;disconnect();
      await chrome.alarms.clear("daiki-bridge-expire");
      await chrome.alarms.clear(WATCHDOG_ALARM);
      return;
    }
    profileAlias=state.alias.toLowerCase();sessionAuthorized=true;
    if(nativePort){await overlaySyncAll();return;}
    let port=null;
    try{
      port=chrome.runtime.connectNative(HOST);
      nativePort=port;nativeEpoch++;lastConnectedAt=Date.now();
      port.onMessage.addListener(m=>{if(port===nativePort&&sessionAuthorized)queueNative(port,m);});
      port.onDisconnect.addListener(()=>nativeDisconnected(port));
      port.postMessage({type:"hello",alias:profileAlias,version:"0.6.0"});
      cancelRecovery();
      chrome.alarms.create(WATCHDOG_ALARM,{periodInMinutes:1});
      setBadge(false);await overlaySyncAll();
      await chrome.alarms.clear("daiki-bridge-expire");
    }catch(e){
      if(nativePort===port)nativePort=null;
      lastDisconnectedAt=Date.now();
      activeCommands.clear();lastActionAt=0; scheduleBadge();
      overlaySyncAll().catch(()=>{});scheduleRecovery(e?.message||e);
      throw e;
    }
  })().finally(()=>{connectInFlight=null;});
  return connectInFlight;
}
async function safeGetTab(tabId){return getResolvedTab(tabId,{allowReplacement:false});}
async function inject(tabId, func, args = []) {
  const result = await guardedScript({
    target: { tabId }, func, args,
  });
  if (!result.length) throw Error("No se obtuvo respuesta del DOM");
  return result[0].result;
}
async function fastFormOperation(tabId, action, payload, guard=null, frame=null) {
  const execute=(func,args)=>frame
    ?guardedFormFrameScript(tabId,frame,{func,args}).then(r=>r[0].result)
    :inject(tabId,func,args);
  const invoke = () => execute(request => {
    const engine = globalThis.__daikiFastFormsV11;
    if (!engine) return { needLoad: true };
    if (request.action === "scan") return engine.stableScan();
    if (request.action === "set") return engine.setControl(request.fields);
    if (request.action === "semantic") return engine.semanticFill(request.fields);
    if (request.action === "fill") {
      if(request.guard){
        const scan=engine.scan(),norm=v=>String(v||"").normalize("NFKC").replace(/\s+/g," ").trim().toLowerCase();
        const signature=JSON.stringify([...new Set([...(scan.headings||[]),...scan.fields.flatMap(f=>[f.question,f.label])].map(norm).filter(Boolean))].sort());
        if(location.href!==request.guard.url||signature!==request.guard.signature)return {guardRejected:true};
      }
      return engine.fill(request.fields);
    }
    throw Error("Unknown form action");
  }, [{ action, fields: payload, guard }]);
  let result = await invoke();
  if (result && result.needLoad) {
    if(frame)await guardedFormFrameScript(tabId,frame,{files:["fast-forms.js"]});
    else await guardedScript({target: { tabId }, files: ["fast-forms.js"] });
    result = await invoke();
  }
  if(!result||typeof result!=="object")throw Error("form_dom_result_missing");
  if(action==="scan"&&result.stable!==true)throw Error("form_render_not_stable_rescan");
  return result;
}

// A frame CSS token is issued only by a previous scan in the same authorized tab.
// Binding a frameId AND Chrome documentId prevents writing to a navigated iframe.
const FRAME_CSS=/^frame:([1-9]\d*):([A-Za-z0-9-]{8,100}):([\s\S]+)$/;
const frameFormReceipts=new Map();
function frameCss(frame,css){
  return "frame:"+frame.frameId+":"+frame.documentId+":"+css;
}
function resolveScannedFrameSelector(tabId,selector,kind="field"){
  if(typeof selector!=="string"||selector.length>500)throw Error("invalid_form_selector");
  if(!selector.startsWith("frame:"))return {selector,frame:null};
  const match=FRAME_CSS.exec(selector);
  if(!match)throw Error("iframe_selector_invalid_rescan_required");
  const frameId=Number(match[1]),documentId=match[2],css=match[3];
  const receipt=frameFormReceipts.get(tabId)?.get(frameId+":"+documentId);
  if(!receipt||Date.now()-receipt.at>2*60_000)throw Error("iframe_scan_expired_rescan_required");
  const allowed=kind==="click"?(receipt.buttons.has(css)||receipt.fields.has(css)):
    kind==="button"?receipt.buttons.has(css):receipt.fields.has(css);
  if(!allowed)throw Error("iframe_selector_not_in_latest_scan");
  return {selector:css,frame:{frameId,documentId,url:receipt.url}};
}
async function scanAllFormFrames(tabId) {
  const top=await fastFormOperation(tabId,"scan");
  const all={...top,fields:[...top.fields],buttons:[...(top.buttons||[])],
    missingRequired:[...(top.missingRequired||[])],frames:[],iframeAccess:"granted_hosts_only"};
  const receipts=new Map();
  frameFormReceipts.set(tabId,receipts); // A new scan invalidates previous cross-frame tokens.
  let frames;
  try{frames=await grantedFormFrames(tabId);}
  catch(e){
    all.frameError=shortError(e);all.framesScanned=0;
    return all; // Keep ordinary top-level forms working if iframe access is unavailable.
  }
  for(const frame of frames.filter(f=>f.frameId>0).slice(0,12)){
    try{
      const scan=await fastFormOperation(tabId,"scan",null,null,frame);
      const fields=new Set(),buttons=new Set();
      const asToken=entry=>{
        const css=String(entry.selector||"");
        if(!css||frameCss(frame,css).length>500)return null;
        return frameCss(frame,css);
      };
      for(const field of scan.fields||[]){
        const token=asToken(field);if(!token)continue;
        fields.add(field.selector);
        all.fields.push({...field,selector:token,frameId:frame.frameId,frameUrl:frame.url});
      }
      for(const btn of scan.buttons||[]){
        const token=asToken(btn);if(!token)continue;
        buttons.add(btn.selector);
        all.buttons.push({...btn,selector:token,frameId:frame.frameId,frameUrl:frame.url});
      }
      for(const required of scan.missingRequired||[]){
        const token=asToken(required);if(token)
          all.missingRequired.push({...required,selector:token,frameId:frame.frameId,frameUrl:frame.url});
      }
      receipts.set(frame.frameId+":"+frame.documentId,{...frame,fields,buttons,at:Date.now()});
      all.frames.push({frameId:frame.frameId,url:frame.url,fieldCount:fields.size,buttonCount:buttons.size,stable:true});
    }catch(e){all.frames.push({frameId:frame.frameId,url:frame.url,stable:false,error:shortError(e)});}
  }
  await stableAccessTab(tabId,top.url);
  all.framesScanned=all.frames.filter(f=>f.stable).length;
  all.inspected=top.inspected+all.frames.reduce((n,f)=>n+(f.fieldCount||0),0);
  all.truncated=top.truncated||all.fields.length>200;
  return all;
}
async function fillScannedFormFrames(tabId,fields) {
  const groups=new Map();
  // Resolve every target before making any mutation; a changed document fails closed.
  for(let i=0;i<fields.length;i++){
    const item=fields[i]||{};
    const target=resolveScannedFrameSelector(tabId,item.selector,"field");
    const key=target.frame?target.frame.frameId+":"+target.frame.documentId:"top";
    if(!groups.has(key))groups.set(key,{frame:target.frame,items:[]});
    groups.get(key).items.push({index:i,original:item,field:{...item,selector:target.selector}});
  }
  const results=Array(fields.length);
  const validation=[];
  for(const group of groups.values()){
    ensureControlAuthorized();
    const response=await fastFormOperation(tabId,"fill",group.items.map(x=>x.field),null,group.frame);
    for(let i=0;i<group.items.length;i++){
      const item=group.items[i];
      results[item.index]={...response.results?.[i],selector:item.original.selector,
        ...(group.frame?{frameId:group.frame.frameId,frameUrl:group.frame.url}:{})};
    }
    if(response.validation?.missingRequired?.length)
      validation.push(...response.validation.missingRequired.map(x=>({
        ...x,selector:group.frame?frameCss(group.frame,x.selector):x.selector
      })));
  }
  return {filled:results.filter(x=>x?.ok).length,failed:results.filter(x=>!x?.ok).length,
    results,validation:{missingRequired:validation},submitted:false,framesTouched:groups.size};
}
function ensureControlAuthorized() {
  if(!sessionAuthorized || !nativePort) throw Error("Control Chrome revocado");
}

// DAIKI_VISION_V1: read selected rendered media, never export credentials or fetch arbitrary URLs.
async function inspectPageImages(tabId,message){
  return inject(tabId, ({scope,offset,limit})=>{
    const root=scope?document.querySelector(scope):document;
    if(!root)throw Error("Image container not found");
    const clean=(v,n)=>String(v||"").replace(/\s+/g," ").trim().slice(0,n);
    function selector(el){
      if(el.id&&document.querySelectorAll("#"+CSS.escape(el.id)).length===1)return "#"+CSS.escape(el.id);
      const parts=[];let p=el;
      while(p&&p!==document.documentElement&&parts.length<24){
        let i=1;for(let x=p.previousElementSibling;x;x=x.previousElementSibling)if(x.localName===p.localName)i++;
        parts.unshift(p.localName+":nth-of-type("+i+")");p=p.parentElement;
      }
      return "html > "+parts.join(" > ");
    }
    const all=[...root.querySelectorAll("img,canvas")].filter(el=>{
      const r=el.getBoundingClientRect(),style=getComputedStyle(el);
      return r.width>=12&&r.height>=12&&style.display!=="none"&&style.visibility!=="hidden"&&
        !el.closest("#__daiki_remote_visual_indicator_v2__");
    });
    const images=all.slice(offset,offset+limit).map(el=>{
      const card=el.closest('[role="listitem"],article,[role="button"],li')||el.parentElement?.parentElement;
      return {selector:selector(el),kind:el.localName,alt:clean(el.getAttribute("alt")||el.getAttribute("aria-label"),160),
        context:clean(card?.innerText,280),width:el.naturalWidth||el.width||0,height:el.naturalHeight||el.height||0,
        loaded:el.localName==="canvas"||Boolean(el.complete&&el.naturalWidth),visible:true};
    });
    return {title:document.title,images,total:all.length,offset,nextOffset:offset+images.length<all.length?offset+images.length:null,scope:scope||null};
  },[{scope:message.selector||null,offset:Math.max(0,Math.min(10000,Number(message.offset)||0)),limit:Math.max(1,Math.min(30,Number(message.limit)||15))}]);
}
async function readRenderedImage(tabId,message){
  const edge=Math.max(64,Math.min(1024,Number(message.maxEdge)||720));
  const result=await inject(tabId, ({selector,maxEdge})=>{
    try{
      const matches=document.querySelectorAll(selector);
      if(matches.length!==1)return {error:"image_selector_must_match_one"};
      const el=matches[0],rect=el.getBoundingClientRect(),style=getComputedStyle(el);
      if(!["img","canvas"].includes(el.localName)||rect.width<1||rect.height<1||style.display==="none"||style.visibility==="hidden")return {error:"select_displayed_img_or_canvas"};
      const sw=el.naturalWidth||el.width,sh=el.naturalHeight||el.height;
      if(!sw||!sh||(el.localName==="img"&&!el.complete))return {error:"image_not_loaded"};
      const canvas=document.createElement("canvas"),ctx=canvas.getContext("2d");
      const scale=Math.min(1,maxEdge/Math.max(sw,sh));
      let w=Math.max(1,Math.round(sw*scale)),h=Math.max(1,Math.round(sh*scale));
      for(let i=0;i<10;i++){
        canvas.width=w;canvas.height=h;ctx.fillStyle="#ffffff";ctx.fillRect(0,0,w,h);ctx.drawImage(el,0,0,w,h);
        let url;try{url=canvas.toDataURL("image/jpeg",0.78-i*0.035);}
        catch(e){
          // A loaded public cross-origin img may be readable through the extension's existing host permissions.
          if(el.localName==="img"&&/^https?:\/\//i.test(el.currentSrc||""))return {publicSource:el.currentSrc,originalWidth:sw,originalHeight:sh};
          return {error:"image_pixel_access_denied"};
        }
        if(url.length<=28000)return {dataUrl:url,width:w,height:h,originalWidth:sw,originalHeight:sh,alt:String(el.getAttribute("alt")||"").slice(0,160)};
        w=Math.max(1,Math.floor(w*.78));h=Math.max(1,Math.floor(h*.78));
      }
      return {error:"image_exceeds_transport_limit"};
    }catch(e){return {error:String(e?.message||e).slice(0,200)};}
  },[{selector:message.selector,maxEdge:edge}]);
  if(!result)throw Error("image_dom_result_missing");
  if(result.error)throw Error(result.error);
  if(result.dataUrl)return result;
  if(!result.publicSource)throw Error("image_pixel_access_denied");
  const source=new URL(result.publicSource);
  if(!["https:","http:"].includes(source.protocol)||source.username||source.password)throw Error("invalid_rendered_image_source");
  // Do not retrieve authenticated media, signed requests are not exposed in returned metadata.
  // No arbitrary URL parameter: the source must be the selected loaded image.
  const controller=new AbortController(),timer=setTimeout(()=>controller.abort(),6500);
  let bitmap;
  try{
    assertNotTimedOut(message);
    const response=await fetch(source.href,{credentials:"omit",redirect:"error",cache:"force-cache",signal:controller.signal});
    if(!response.ok||!/^image\/(?:jpeg|png|webp|gif|avif)(?:;|$)/i.test(response.headers.get("Content-Type")||""))throw Error("public_image_unavailable");
    const reader=response.body.getReader(),chunks=[];let size=0;
    while(true){const {done,value}=await reader.read();if(done)break;size+=value.byteLength;if(size>6*1024*1024){await reader.cancel();throw Error("source_image_too_large");}chunks.push(value);}
    bitmap=await createImageBitmap(new Blob(chunks,{type:response.headers.get("Content-Type")}));
    if(bitmap.width*bitmap.height>30_000_000)throw Error("image_dimensions_too_large");
    const scale=Math.min(1,edge/Math.max(bitmap.width,bitmap.height));
    let w=Math.max(1,Math.round(bitmap.width*scale)),h=Math.max(1,Math.round(bitmap.height*scale));
    for(let i=0;i<10;i++){
      const c=new OffscreenCanvas(w,h),ctx=c.getContext("2d");ctx.fillStyle="#fff";ctx.fillRect(0,0,w,h);ctx.drawImage(bitmap,0,0,w,h);
      const blob=await c.convertToBlob({type:"image/jpeg",quality:.78-i*.035});
      if(blob.size<=20500){const bytes=new Uint8Array(await blob.arrayBuffer());let bin="";for(const byte of bytes)bin+=String.fromCharCode(byte);
        return {dataUrl:"data:image/jpeg;base64,"+btoa(bin),width:w,height:h,originalWidth:bitmap.width,originalHeight:bitmap.height,method:"public_loaded_image"};}
      w=Math.max(1,Math.floor(w*.78));h=Math.max(1,Math.floor(h*.78));
    }
    throw Error("image_exceeds_transport_limit");
  }finally{clearTimeout(timer);if(bitmap)bitmap.close();}
}
async function capturePageImage(tab,message){
  // captureVisibleTab is intentionally limited to the selected tab in its own window.
  if(!tab.active)throw Error("inactive_tab_screenshot_not_supported_use_image_elements");
  assertNotTimedOut(message);
  const before=await chrome.tabs.query({windowId:tab.windowId,active:true});
  if(before[0]?.id!==tab.id)throw Error("tab_selection_changed");
  const dataUrl=await chrome.tabs.captureVisibleTab(tab.windowId,{format:"jpeg",quality:85});
  const after=await chrome.tabs.query({windowId:tab.windowId,active:true});
  if(after[0]?.id!==tab.id)throw Error("tab_selection_changed");
  const bitmap=await createImageBitmap(await (await fetch(dataUrl)).blob());
  try{
    const scale=Math.min(1,Math.max(160,Math.min(1400,Number(message.maxEdge)||1000))/Math.max(bitmap.width,bitmap.height));
    let w=Math.max(1,Math.round(bitmap.width*scale)),h=Math.max(1,Math.round(bitmap.height*scale));
    for(let i=0;i<10;i++){
      const c=new OffscreenCanvas(w,h);c.getContext("2d").drawImage(bitmap,0,0,w,h);
      const blob=await c.convertToBlob({type:"image/jpeg",quality:0.80-i*.035});
      if(blob.size<=20500){
        const bytes=new Uint8Array(await blob.arrayBuffer());let bin="";
        for(const b of bytes)bin+=String.fromCharCode(b);
        return {dataUrl:"data:image/jpeg;base64,"+btoa(bin),width:w,height:h,originalWidth:bitmap.width,originalHeight:bitmap.height,tabId:tab.id};
      }
      w=Math.max(1,Math.floor(w*.78));h=Math.max(1,Math.floor(h*.78));
    }
    throw Error("Screenshot exceeds bounded transport size");
  }finally{bitmap.close();}
}


// DAIKI_FORM_URL_V1: allow only the same Google Forms document, never a different ID.
function formAddress(value){
  try{
    const u=new URL(value);
    if(!["https:","http:"].includes(u.protocol)||u.username||u.password)return null;
    if(u.origin==="https://docs.google.com"){
      const m=u.pathname.match(/^\/forms\/(?:u\/(\d+)\/)?d\/(e\/)?([A-Za-z0-9_-]{8,250})\/(?:viewform|formResponse)\/?$/);
      if(m){
        const account=u.searchParams.get("authuser");
        if(account!==null&&!/^\d+$/.test(account))return null;
        if(account!==null&&m[1]!==undefined&&account!==m[1])return null;
        return {kind:"google",key:u.origin+"/forms/d/"+(m[2]||"")+m[3],account:account??m[1]??"0",href:u.href};
      }
    }
    return {kind:"exact",key:u.href,account:"",href:u.href};
  }catch{return null;}
}
function sameFormAddress(expected,actual){
  return !!expected&&!!actual&&expected.kind===actual.kind&&expected.key===actual.key&&expected.account===actual.account;
}

// DAIKI_FORM_FLOW_V3. Stable URL + semantic identity, no final submission.
function normalizeSectionText(v){return String(v||"").normalize("NFKC").replace(/\s+/g," ").trim().toLowerCase();}
function sectionIdentity(scan){
  const parts=[...(scan.headings||[]),...scan.fields.flatMap(f=>[f.question,f.label])].map(normalizeSectionText).filter(Boolean);
  const texts=[...new Set(parts)].sort();
  return {texts,signature:JSON.stringify(texts)};
}
function matchesSection(identity,step){
  return step.section_text.every(t=>identity.texts.includes(normalizeSectionText(t)));
}
async function formFlow(tab,message){
  const steps=message.steps;
  if(!Array.isArray(steps)||steps.length<1||steps.length>8)throw Error("flow_requires_1_to_8_sections");
  const validSelector=x=>typeof x==="string"&&x.length>0&&x.length<=500;
  if(!steps.every((step,i)=>step&&validSelector(step.marker)&&
    Array.isArray(step.section_text)&&step.section_text.length>=1&&step.section_text.length<=8&&
    step.section_text.every(x=>typeof x==="string"&&normalizeSectionText(x).length>=3&&x.length<=420)&&
    (i===steps.length-1||validSelector(step.next))&&Array.isArray(step.fields)&&step.fields.length>=1&&step.fields.length<=35&&
    step.fields.every(f=>f&&validSelector(f.selector)&&["string","boolean","number"].includes(typeof f.value)&&String(f.value).length<=5000)))
    throw Error("section_identity_required_use_exact_scan_heading_or_question");
  const expected=formAddress(message.expectedUrl);
  if(!expected)throw Error("invalid_form_url");
  const check=()=>{ensureControlAuthorized();assertNotTimedOut(message);};
  const pause=ms=>new Promise(r=>setTimeout(r,ms));
  const readTab=async()=>{check();return chrome.tabs.get(tab.id);};
  const tabAddress=t=>sameFormAddress(expected,formAddress(t?.url))&&t.status!=="loading"&&
    (!t.pendingUrl||sameFormAddress(expected,formAddress(t.pendingUrl)))?formAddress(t.url):null;
  // A temporary URL/pending navigation is read-only: do not inject, fill or click until settled.
  const observe=async()=>{
    const until=Date.now()+4000;let previous="",stable=0,lastReason="form_url_unstable_verify_before_continuing";
    while(Date.now()<until){
      check();
      const current=await readTab(),address=tabAddress(current);
      if(!address){previous="";stable=0;lastReason="form_url_changed_review_before_continuing";await pause(150);continue;}
      stable=address.href===previous?stable+1:1;previous=address.href;
      if(stable<2){await pause(120);continue;}
      let scan;
      try{scan=await fastFormOperation(tab.id,"scan");}catch(e){
        if(!transientReadError(e)&&!/Cannot access|No tab with id/i.test(String(e?.message||e)))throw e;
        previous="";stable=0;lastReason="form_document_not_ready";await pause(150);continue;
      }
      check();const after=tabAddress(await readTab());
      if(!after||after.href!==address.href||!scan||!Array.isArray(scan.fields)||
         !sameFormAddress(expected,formAddress(scan.url))||formAddress(scan.url)?.href!==after.href){
        previous="";stable=0;lastReason="form_document_identity_unconfirmed";await pause(150);continue;
      }
      return {scan,...sectionIdentity(scan),documentUrl:scan.url};
    }
    throw Error(lastReason);
  };
  const guardCurrent=async observation=>{
    const address=tabAddress(await readTab());
    if(!address||address.href!==formAddress(observation.documentUrl)?.href)throw Error("form_document_changed_before_mutation");
    check();
    return {url:observation.documentUrl,signature:observation.signature};
  };
  const candidates=obs=>steps.map((step,index)=>matchesSection(obs,step)?index:-1).filter(i=>i>=0);
  const uniquelyMatches=(obs,i)=>{const hits=candidates(obs);return hits.length===1&&hits[0]===i;};
  const completed=[];
  const stopped=(i,reason,extra={})=>({completed,readyForReview:false,submitted:false,stoppedAt:i+1,reason,...extra});
  let initial=await observe();
  const hits=candidates(initial);
  if(hits.length!==1)return stopped(0,"section_identity_ambiguous_or_missing");
  const start=message.resumeCurrent===true?hits[0]:0;
  if(hits[0]!==start)return stopped(0,"current_section_differs_review_before_resume",{observedSection:hits[0]+1});
  for(let i=start;i<steps.length;i++){
    const step=steps[i],pre=await observe();
    if(!uniquelyMatches(pre,i))return stopped(i,"current_section_identity_changed");
    const known=new Set(pre.scan.fields.map(f=>f.selector));
    if(step.fields.some(f=>!known.has(f.selector)))return stopped(i,"rescan_section_selectors_before_fill");
    const fillGuard=await guardCurrent(pre);
    const result=await fastFormOperation(tab.id,"fill",step.fields,fillGuard);
    if(result?.guardRejected)return stopped(i,"form_document_changed_before_fill",{verifyBeforeRetry:true});
    const after=await observe();
    if(!uniquelyMatches(after,i))return stopped(i,"section_changed_during_fill");
    if(!result||result.failed||result.filled!==step.fields.length||
      after.scan.missingRequired?.length||result.results?.some(x=>x.verified!==true))
      return stopped(i,"field_validation_failed",{missingRequired:after.scan.missingRequired||[],failed:result?.failed??null});
    completed.push({section:i+1,filled:result.filled,verified:true,advanced:false});
    if(i===steps.length-1)break;
    // The same CSS marker may exist in both sections. Only content decides identity.
    const guard=await observe();
    if(!uniquelyMatches(guard,i))return stopped(i,"section_changed_before_next");
    const clickGuard=await guardCurrent(guard);
    const click=await inject(tab.id,({css,guard})=>{
      try{
        const scan=globalThis.__daikiFastFormsV6?.scan();
        const norm=v=>String(v||"").normalize("NFKC").replace(/\s+/g," ").trim().toLowerCase();
        const signature=scan&&JSON.stringify([...new Set([...(scan.headings||[]),...scan.fields.flatMap(f=>[f.question,f.label])].map(norm).filter(Boolean))].sort());
        if(location.href!==guard.url||signature!==guard.signature)return {ok:false,error:"form_document_changed_before_next"};
        const a=document.querySelectorAll(css);if(a.length!==1)return {ok:false,error:"ambiguous_button"};
        const el=a[0],r=el.getBoundingClientRect();
        const label=String(el.getAttribute("aria-label")||el.innerText||el.value||"").trim().toLowerCase();
        if(!el.matches('button,[role="button"],input[type="button"]')||!r.width||!r.height||el.disabled||el.getAttribute("aria-disabled")==="true"||
           el.getAttribute("type")==="submit"||(el.tagName==="BUTTON"&&el.form&&el.type==="submit")||
           !/^(siguiente|continuar|next|continue|next step|siguiente paso)$/.test(label))
          return {ok:false,error:"only_explicit_non_submit_next_button"};
        el.click();return {ok:true};
      }catch{return {ok:false,error:"next_click_failed"};}
    },[{css:step.next,guard:clickGuard}]);
    if(!click?.ok)return stopped(i,click?.error||"next_click_uncertain",{verifyBeforeRetry:true});
    const deadline=Date.now()+6500;let lastSignature="",stable=0,confirmed=false;
    while(Date.now()<deadline){
      let next;
      try{next=await observe();}catch(e){
        if(!/^form_(?:url|document)/.test(String(e?.message||e)))throw e;
        return stopped(i,String(e.message),{verifyBeforeRetry:true});
      }
      if(uniquelyMatches(next,i+1)&&next.signature!==guard.signature){
        stable=next.signature===lastSignature?stable+1:1;lastSignature=next.signature;
        if(stable>=2){confirmed=true;break;}
      }else{stable=0;lastSignature="";}
      await new Promise(r=>setTimeout(r,180));
    }
    if(!confirmed)return stopped(i,"transition_unconfirmed_verify_before_retry",{verifyBeforeRetry:true});
    completed[completed.length-1].advanced=true;
  }
  return {completed,readyForReview:true,submitted:false,sectionCount:completed.length,resumedFrom:start+1};
}

async function runCommand(message) {
  ensureControlAuthorized();
  const op = message.op;
  assertNotTimedOut(message);
  if(op==="browser_action"){
    if(!validRequestId(message.request_id)||message.tabId!==message.envelope?.tab_id)throw Error("browser_action_request_invalid");
    return universalSerial(()=>universalAction(message.envelope,()=>{ensureControlAuthorized();assertNotTimedOut(message);}));
  }
  if(op==="recover_command")return recoverCommand(message.target_request_id);
  if(op==="health_check")return {...await browserHealth(),adaptiveParallel,ownedTaskTabs:Object.values(await taskTabs()).map(({tab_id,state,protected:keep})=>({tab_id,state,protected:keep}))};
  if(op==="resume_task")return recoverCleanTaskTab(message.tabId,message.expected_url);
  if(op==="close_unused_tasks"){if(message.confirm!==true)throw Error("confirm_required");return closeUnusedTasks();}
  if(op==="host_access")return diagnoseTabAccess(message.tabId);
  if (op === "status") return {
    alias: profileAlias, extensionId: chrome.runtime.id,
    controlledTabId: currentControlTabId, groupedTabCount: controlledTabs.size,
    authorized: sessionAuthorized, timeRemainingMs: null,
    uiVersion: "0.6.32", iframeForms:true, iframeAccessPolicy:"Chrome-granted origins + document-bound selector tokens", cvUndatedRecovery:true, careerStableRecovery:true, latestPlatformCv:true, numericAnswerClassification:true, nativeDialogController:false, universalFileCandidate:true, computrabajoQuestionnaire:true, finalCvRecognition:true, semanticLateRecovery:true, modalShellDetection:true, adaptiveConcurrency:true, taskTabRecovery:true, commandJournal:true, semanticVerifiedFill:true, hostAccessDiagnostics:true, tabReplacementRecovery:true, lastAccessIssue, formEngineVersion:11, openTabLimit:null, careerCapabilities:["scoped_application_scan","hidden_radio_groups","guarded_fill","job_commit_receipts"], qaCommitEnabled:globalThis.DAIKI_GOOGLE_QA_ENABLED===true, qaCommitScope:"single_confirmed_google_forms_test_copy", csvCapabilities:["csv_import","csv_queue","local_test_receipts"], formCapabilities:["form_flow","semantic_section_identity","resume_current","stable_form_url","visible_label_controls","group_required","stable_render","verified_set_control","batch_option_labels"], visualCapabilities:["image_list","image_read","screenshot"], controlled: !!nativePort && sessionAuthorized,
    active: activeNow(),
    nativeRecovery:{queueDepth:commandQueue.length,activeLanes:runningJobs.size,maxParallel:MAX_PARALLEL,adaptiveParallel,reconnectAttempts,lastConnectedAt,
      lastDisconnectedAt,lastDisconnectReason,guard:"storage.local + command journal",
      lastCommand:nativeTiming,slowNativeCalls,nativeTimeouts,
      recentReceipts:Object.entries(await readReceipts()).filter(([id])=>validRequestId(id)).sort((a,b)=>b[1].at-a[1].at).slice(0,12)
        .map(([request_id,entry])=>({request_id,...entry}))}
  };
  if (["csv_import","csv_status","csv_record","csv_test"].includes(op)) return globalThis.__daikiCsvQueueV1.run({...message,action:op.slice(4)},()=>{ensureControlAuthorized();assertNotTimedOut(message);});
  if (op === "qa_commit") return qaCommit(message);
  if (["career_scan","career_fill","career_action","career_receipt","career_cv_select"].includes(op)) return careerOperation(message);
  if (op === "stop") return { stopped: true };
  if (op === "tabs") {
    const tabs = await chrome.tabs.query({});
    return tabs.filter(safeTab).map(t => ({
      id: t.id, title: t.title || "", url: t.url || "",
      active: !!t.active, windowId: t.windowId
    }));
  }

  // DAIKI_ADVANCED_V1: tab management and isolated DOM helpers; never focus.
  if (op === "tab_find") {
    const q=String(message.query||"").trim().toLowerCase();
    const tabs=await chrome.tabs.query({});
    const found=tabs.filter(safeTab).filter(t=>!q ||
      String(t.title||"").toLowerCase().includes(q) || String(t.url||"").toLowerCase().includes(q));
    return {total:found.length,tabs:found.slice(0,100).map(t=>({
      id:t.id,title:t.title||"",url:t.url||"",active:!!t.active,windowId:t.windowId
    }))};
  }
  if (op === "tab_create" || op === "tab_duplicate") {
    assertNotTimedOut(message);
    let href;
    if(op==="tab_create")href=String(message.url||"");
    else href=(await safeGetTab(message.tabId)).url;
    let u;try{u=new URL(href)}catch{throw Error("URL inválida")}
    if(!["http:","https:"].includes(u.protocol) || u.href.length>2048)throw Error("Solo HTTP/HTTPS hasta 2048 caracteres");
    assertNotTimedOut(message);
    const created=await chrome.tabs.create({url:u.href,active:false});
    await ownTaskTab(created,u.href);
    return {id:created.id,url:created.url||u.href,active:!!created.active,
      windowId:created.windowId,created:true,backgroundOnly:true};
  }
  if(op==="tab_close") {
    if(message.confirm!==true)throw Error("Se requiere confirm:true para cerrar una pestaña");
    const closing=await safeGetTab(message.tabId);
    if(closing.active)throw Error("No se puede cerrar la pestaña visible con esta operación");
    assertNotTimedOut(message);
    await chrome.tabs.remove(closing.id);
    return {closed:true,id:closing.id};
  }
  if(op==="tab_reload") {
    const reloaded=await safeGetTab(message.tabId);
    if(reloaded.active && message.allowActive!==true)throw Error("Pestaña visible: requiere allowActive:true");
    assertNotTimedOut(message);
    await chrome.tabs.reload(reloaded.id);
    return {reloaded:true,id:reloaded.id,active:!!reloaded.active};
  }
  if(op==="tab_info") {
    const t=await safeGetTab(message.tabId);
    return {id:t.id,title:t.title||"",url:t.url||"",active:!!t.active,
      windowId:t.windowId,status:t.status||"",pinned:!!t.pinned,audible:!!t.audible,
      muted:!!t.mutedInfo?.muted};
  }
  const advancedOps=new Set(["dom_inspect","dom_links","dom_tables","dom_meta",
    "dom_search","dom_set","dom_wait"]);
  if(op==="dom_set"){
    const t=await safeGetTab(message.tabId);
    if(typeof message.selector!=="string")throw Error("selector requerido");
    await overlayActivity(t.id,"type",message.selector,message.rid);
    ensureControlAuthorized();assertNotTimedOut(message);
    return fastFormOperation(t.id,"set",{selector:message.selector,value:message.value,checked:message.checked});
  }
  if(advancedOps.has(op)) {
    const t=await safeGetTab(message.tabId);
    if(op==="dom_set"&&typeof message.selector!=="string")throw Error("selector requerido");
    const m={op,selector:message.selector,query:message.query,
      visibleOnly:message.visibleOnly,state:message.state,
      timeoutMs:message.timeoutMs,value:message.value,checked:message.checked};
    if(op==="dom_set")await overlayActivity(t.id,"type",message.selector,message.rid);
    else beginReadVisual(t.id,message.rid);
    assertNotTimedOut(message);
    await guardedScript({target:{tabId:t.id},files:["advanced-dom.js"]});
    assertNotTimedOut(message);
    return inject(t.id,async payload=>{
      if(!globalThis.__daikiAdvancedDOMV1)throw Error("Módulo DOM avanzado no disponible");
      return globalThis.__daikiAdvancedDOMV1.run(payload);
    },[m]);
  }
  const tab = await safeGetTab(message.tabId);
  if(op==="semantic_fill"){
    if(tab.url!==message.expected_url)throw Error("semantic_form_url_mismatch");
    ensureControlAuthorized();assertNotTimedOut(message);
    return fastFormOperation(tab.id,"semantic",{expected_url:message.expected_url,answers:message.answers,deadline:Math.min(message.__daikiDeadline||Infinity,Date.now()+18000)});
  }
  if(op==="form_flow"){beginReadVisual(tab.id,message.rid);return formFlow(tab,message);}
  if(op==="image_list"){beginReadVisual(tab.id,message.rid);return inspectPageImages(tab.id,message);}
  if(op==="image_read"){beginReadVisual(tab.id,message.rid);return readRenderedImage(tab.id,message);}
  // Fast, targeted question/answer inspection: no 30k-character full-page scrape.
  if (op === "form_scan" || op === "read_fast") {
    beginReadVisual(tab.id,message.rid);
    return op==="form_scan" ? scanAllFormFrames(tab.id) : fastFormOperation(tab.id, "scan");
  }
  // One native IPC round-trip for up to 35 verified answers. Never submits.
  if (op === "fill_batch") {
    if (!Array.isArray(message.fields) || message.fields.length > 35)
      throw Error("fill_batch requires 1-35 fields");
    const first = message.fields.find(x => x && typeof x.selector === "string");
    await overlayActivity(tab.id, "type", first?.selector?.startsWith("frame:") ? null : first?.selector || null, message.rid);
    ensureControlAuthorized();
    assertNotTimedOut(message);
    return fillScannedFormFrames(tab.id, message.fields);
  }
  if (op === "ui_status") return inject(tab.id, () => {
    const node = document.getElementById("__daiki_remote_visual_indicator_v2__");
    return {
      installed: !!node, visible: !!node && node.style.display === "block",
      url: location.href, cursorLayer: !!node && !!node.shadowRoot === false
    };
  });
  if (op === "focus") {
    // No implicit foreground switches: a client must explicitly request it.
    if (message.userRequestedForeground !== true)
      return { id: tab.id, focused: false, backgroundOnly: true };
    assertNotTimedOut(message);
    await chrome.tabs.update(tab.id, { active: true });
    assertNotTimedOut(message);
    await chrome.windows.update(tab.windowId, { focused: true });
    await overlayActivity(tab.id, "focus", null, message.rid);
    try { await ensureTabGroup(tab.id); } catch (_) {}
    return { id: tab.id, focused: true };
  }
  if (op === "navigate") {
    const url = new URL(String(message.url || ""));
    if (!["http:", "https:"].includes(url.protocol)) throw Error("Solo se permiten enlaces HTTPS/HTTP");
    await overlayActivity(tab.id, "navigate", null, message.rid);
    assertNotTimedOut(message);
    await chrome.tabs.update(tab.id, { url: url.toString() });
    return { id: tab.id, url: url.toString() };
  }
  if (op === "screenshot") {beginReadVisual(tab.id,message.rid);return capturePageImage(tab,message);}
  if (op === "read") {
    beginReadVisual(tab.id,message.rid);
    return inject(tab.id, () => {
    const visible = el => {
      const r = el.getBoundingClientRect();
      const s = getComputedStyle(el);
      return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none";
    };
    const selector = el => {
      if (el.id) return "#" + CSS.escape(el.id);
      if (el.name) return el.tagName.toLowerCase() + '[name="' + CSS.escape(el.name) + '"]';
      return "";
    };
    const fields = [...document.querySelectorAll("input,textarea,select,button")]
      .filter(visible).slice(0, 100).map(el => ({
        tag: el.tagName.toLowerCase(), type: el.type || "",
        name: el.name || "", label: el.labels?.[0]?.innerText?.trim()?.slice(0, 100) || "",
        text: (el.innerText || "").slice(0, 100),
        placeholder: el.placeholder || "", required: !!el.required,
        selector: selector(el)
      }));
    return { title: document.title, url: location.href,
      text: (document.body?.innerText || "").slice(0, 30_000), fields };
    });
  }
  if (op === "click") {
    const css = String(message.selector || "");
    if (!css || css.length > 500) throw Error("Selector requerido");
    const target=resolveScannedFrameSelector(tab.id,css,"click");
    await overlayActivity(tab.id, "click", target.frame?null:css, message.rid);
    ensureControlAuthorized();
    assertNotTimedOut(message);
    const executor=target.frame?func=>guardedFormFrameScript(tab.id,target.frame,{func,args:[target.selector]}).then(r=>r[0].result):
      func=>inject(tab.id,func,[target.selector]);
    return executor(css => {
      const el = document.querySelector(css);
      if (!el) throw Error("Elemento no encontrado");
      const r = el.getBoundingClientRect();
      if (!r.width || !r.height) throw Error("Elemento no visible");
      el.click();
      return { clicked: true, selector: css, trustedGesture: false };
    });
  }
  if (op === "upload") {
    const css = String(message.selector || "");
    const filename = String(message.filename || "");
    const base64 = String(message.fileBase64 || "");
    if (!css || !filename.toLowerCase().endsWith(".pdf") || base64.length > 600_000)
      throw Error("Adjunto PDF no permitido");
    await overlayActivity(tab.id, "upload", css, message.rid);
    ensureControlAuthorized();
    assertNotTimedOut(message);
    return inject(tab.id, ({css, filename, base64}) => {
      const input = document.querySelector(css);
      if (!(input instanceof HTMLInputElement) || input.type !== "file")
        throw Error("El selector no corresponde a un input file");
      const binary = atob(base64);
      const bytes = Uint8Array.from(binary, c => c.charCodeAt(0));
      const file = new File([bytes], filename, { type: "application/pdf" });
      const dt = new DataTransfer();
      dt.items.add(file);
      input.files = dt.files;
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.dispatchEvent(new Event("change", { bubbles: true }));
      return { attached: input.files?.[0]?.name === filename,
               filename, bytes: file.size };
    }, [{ css, filename, base64 }]);
  }
  if (op === "type") {
    const css = String(message.selector || "");
    const value = String(message.value ?? "");
    if (!css || css.length > 500 || value.length > 5000) throw Error("Selector o longitud inválida");
    const target=resolveScannedFrameSelector(tab.id,css,"field");
    await overlayActivity(tab.id, "type", target.frame?null:css, message.rid);
    ensureControlAuthorized();
    assertNotTimedOut(message);
    const executor=target.frame?func=>guardedFormFrameScript(tab.id,target.frame,{func,args:[{css:target.selector,value}]}).then(r=>r[0].result):
      func=>inject(tab.id,func,[{css:target.selector,value}]);
    return executor(({ css, value }) => {
      const el = document.querySelector(css);
      if (!el) throw Error("Elemento no encontrado");
      if (["password", "file", "hidden"].includes((el.type || "").toLowerCase()))
        throw Error("Campo protegido: no se puede escribir");
      if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
        const prototype = el instanceof HTMLInputElement
          ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(prototype, "value").set;
        setter.call(el, value);
      } else if (el instanceof HTMLSelectElement) {
        el.value = value;
      } else if (el.isContentEditable) {
        el.textContent = value;
      } else throw Error("Elemento no editable");
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return { filled: true, selector: css, length: value.length };
    });
  }
  if (op === "scroll") {
    await overlayActivity(tab.id, "scroll", null, message.rid);
    assertNotTimedOut(message);
    return inject(tab.id, amount => {
    const deltaY = Math.max(-2000, Math.min(2000, Number(amount) || 500));
    window.scrollBy(0, deltaY);
    return { scrolled: deltaY, y: window.scrollY };
    }, [message.deltaY]);
  }
  throw Error("Operación desconocida");
}

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  (async () => {
    if (typeof message.action==="string"&&message.action.startsWith("universal_")) return universalPanel(message,sender);
    if (message.action === "state") {
      const state = await getState();
      return { ...state, connected: !!nativePort && sessionAuthorized,
        nativeRecovery:{reconnectAttempts,lastDisconnectedAt,lastDisconnectReason,
          queueDepth:commandQueue.length,lastCommand:nativeTiming},
        active: activeNow(), selectedTab: Number.isInteger(sender?.tab?.id) &&
          sender.tab.id === currentControlTabId, extensionId: chrome.runtime.id };
    }
    if (message.action === "enable") {
      const alias = String(message.alias || "").trim();
      if (!validAlias(alias)) throw Error("Perfil: solo letras, números, guiones y _");
      // A separate storage area per Chrome profile: explicit choice is mandatory.
      await chrome.storage.local.set({ alias: alias.toLowerCase(), persistentAuthorized: true, enabledUntil: 0 });
      await connect();
      return { enabled: true, authorized: true, alias: profileAlias };
    }
    if (message.action === "disable") {
      await universalSerial(universalClear);
      await disable();
      return { enabled: false };
    }
    throw Error("Acción desconocida");
  })().then(result => respond({ ok: true, data: result }),
           error => respond({ ok: false, error: String(error.message || error) }));
  return true;
});
chrome.alarms.onAlarm.addListener(alarm=>{
  if(alarm.name==="daiki-bridge-expire"){
    chrome.alarms.clear("daiki-bridge-expire").catch(()=>{});return;
  }
  if(alarm.name===RECONNECT_ALARM||alarm.name===WATCHDOG_ALARM)
    connect().catch(()=>{});
});
chrome.runtime.onStartup.addListener(() => { connect().catch(() => {}); });
chrome.runtime.onInstalled.addListener(() => {
  setBadge(false);
  // On upgrade, dismiss indicators left by legacy all-tab content scripts.
  chrome.tabs.query({}).then(tabs => Promise.allSettled(
    tabs.filter(safeTab).map(tab => chrome.tabs.sendMessage(
      tab.id, {kind:"daiki:overlay", action:"stop"}
    ))
  )).catch(() => {});
});
importScripts("tab-access.js","command-journal.js","task-tabs.js");
connect().catch(() => {});
chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  if (changeInfo.status === "complete" && nativePort && safeTab(tab) &&
      controlledTabs.has(tabId)) {
    overlayMessage(tabId, overlaySession(tabId)).catch(() => {});
  }
});
chrome.tabs.onActivated.addListener(({tabId}) => {
  if (nativePort && controlledTabs.has(tabId))
    overlayMessage(tabId, overlaySession(tabId)).catch(() => {});
});






setTimeout(async()=>{const k="daikiActivationV0623";try{const a=(await chrome.storage.local.get([k]))?.[k];if(a&&Date.now()-a.at<120000&&Number.isInteger(a.id)){const t=await chrome.tabs.get(a.id).catch(()=>null);if(t?.url==="chrome-extension://"+chrome.runtime.id+"/activate-v0623.html")await chrome.tabs.remove(a.id);}if(a)await chrome.storage.local.remove(k);}catch(_){}},1800);