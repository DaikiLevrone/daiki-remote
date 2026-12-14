// Disposable GitHub-hosted Windows Chrome extension + native messaging end-to-end QA.
// Chrome runs in a fresh ephemeral profile with ONLY Daiki's unpacked extension.
// All operations are read-only and require this test's explicit popup authorization.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createServer } from 'node:http';

const [,, userProfile, nativeExe, alias = 'qa_e2e', extensionId = 'gbdnoekimjdmicfhajmbdinffmanmmfn'] = process.argv;
if (!userProfile || !nativeExe || process.env.GITHUB_ACTIONS !== 'true' ||
  process.env.RUNNER_ENVIRONMENT !== 'github-hosted' || process.platform !== 'win32') {
  throw Error('Requires an authorized disposable GitHub-hosted Windows QA runner');
}
if (!fs.existsSync(nativeExe)) throw Error('Native messaging host executable missing');
const pause=(ms)=>new Promise(r=>setTimeout(r,ms));
const activePortFile=path.join(userProfile,'DevToolsActivePort');
let portFile='';
for(let k=0;k<100;k++){
  if(fs.existsSync(activePortFile)){
    portFile=fs.readFileSync(activePortFile,'utf8').trim();
    if(portFile.includes('/devtools/browser/'))break;
  }
  await pause(200);
}
if(!portFile.includes('/devtools/browser/'))throw Error('Chrome debugger did not start with isolated profile');
const [port,browserPath]=portFile.split(/\r?\n/);
if(!/^\d{2,5}$/.test(port) || !browserPath.startsWith('/devtools/browser/'))
  throw Error('Invalid local Chrome CDP address');
const ws=new WebSocket('ws://127.0.0.1:'+port+browserPath);
await new Promise((resolve,reject)=>{
  const timer=setTimeout(()=>reject(Error('Chrome debugger websocket timeout')),9000);
  ws.addEventListener('open',()=>{clearTimeout(timer);resolve();},{once:true});
  ws.addEventListener('error',()=>{clearTimeout(timer);reject(Error('Chrome debugger websocket connection failed'));},{once:true});
});
let id=0;
const outstanding=new Map();
ws.addEventListener('message',event=>{
  let msg;
  try{msg=JSON.parse(event.data)}catch{return}
  if(typeof msg.id!=='number')return;
  const awaiting=outstanding.get(msg.id);
  if(!awaiting)return;
  outstanding.delete(msg.id);
  clearTimeout(awaiting.timer);
  if(msg.error)awaiting.reject(Error('CDP '+msg.error.code+': '+msg.error.message));
  else awaiting.resolve(msg.result);
});
const cmd=(method,params={},sessionId)=>{
  const mid=++id;
  return new Promise((resolve,reject)=>{
    const timer=setTimeout(()=>{outstanding.delete(mid);reject(Error('CDP timeout '+method))},13000);
    outstanding.set(mid,{resolve,reject,timer});
    ws.send(JSON.stringify({id:mid,method,params,...(sessionId?{sessionId}:{})}));
  });
};
let fixtureServer=null,iframeServer=null;
try{
  const targetUrl='chrome-extension://'+extensionId+'/popup.html';
  const {targetId}=await cmd('Target.createTarget',{url:targetUrl});
  const {sessionId}=await cmd('Target.attachToTarget',{targetId,flatten:true});
  await cmd('Runtime.enable',{},sessionId);
  let ready=false;
  for(let attempt=0;attempt<35;attempt++){
    try{
      const p=await cmd('Runtime.evaluate',{expression:'document.readyState === "complete" && typeof chrome !== "undefined" && !!chrome.runtime?.sendMessage',returnByValue:true},sessionId);
      if(p?.result?.value===true){ready=true;break}
    }catch{}
    await pause(200);
  }
  if(!ready)throw Error('Installed unpacked Chrome extension popup did not initialize');
  console.log('CHROME_UNPACKED_POPUP_INITIALIZED_PASS');
  const evaluate=async(expression)=>{
    const result=await cmd('Runtime.evaluate',{expression,awaitPromise:true,returnByValue:true},sessionId);
    if(result.exceptionDetails)throw Error('Chrome popup evaluation failed');
    return result.result?.value;
  };
  const call=(data)=>'new Promise(resolve=>chrome.runtime.sendMessage('+JSON.stringify(data)+
    ',response=>resolve({response,error:chrome.runtime.lastError?.message||null})))';
  const initially=await evaluate(call({action:'state'}));
  if(initially.error || initially.response?.data?.authorized===true)
    throw Error('Fresh Chrome user profile unexpectedly pre-authorized');
  console.log('CHROME_FRESH_PROFILE_REQUIRES_OWNER_AUTH_PASS');
  const approval=await evaluate(call({action:'enable',alias}));
  if(approval.error||approval.response?.ok!==true||approval.response?.data?.authorized!==true)
    throw Error('Explicit QA Chrome owner authorization was rejected');
  console.log('CHROME_OWNER_PROFILE_EXPLICITLY_AUTHORIZED_PASS');
  let connected=false;
  for(let k=0;k<40;k++){
    const state=await evaluate(call({action:'state'}));
    if(state?.response?.data?.connected===true){connected=true;break}
    await pause(150);
  }
  if(!connected)throw Error('Chrome native host did not connect after popup authorization');
  console.log('CHROME_NATIVE_MESSAGE_CONNECTED_PASS');
  let health;
  for(let k=0;k<8;k++){
    const proc=spawnSync(nativeExe,['cli',alias,'{"op":"health_check"}'],{
      timeout:6500,encoding:'utf8',windowsHide:true,env:process.env
    });
    if(proc.status===0 && proc.stdout?.trim()){
      try{health=JSON.parse(proc.stdout);if(health.ok===true)break;}catch{}
    }
    await pause(250);
  }
  if(!health?.ok || !health.data || health.data.connected!==true ||
     health.data.authorized!==true) {
    throw Error('Actual Chrome-to-native-to-CLI health check failed');
  }
  console.log('CHROME_REAL_NATIVE_CLI_ROUNDTRIP_PASS');
  const tabResponse=spawnSync(nativeExe,['cli',alias,'{"op":"tabs"}'],{
    timeout:6500,encoding:'utf8',windowsHide:true,env:process.env
  });
  if(tabResponse.status!==0)throw Error('Read-only Chrome tab-list request failed');
  const tabs=JSON.parse(tabResponse.stdout);
  if(tabs.ok!==true)throw Error('Read-only Chrome tab-list returned a failure');
  console.log('CHROME_REAL_READONLY_TAB_QUERY_PASS');
  // True browser-owned write QA on a self-hosted local fixture only.
  // There is no external website, real identity, submission or production profile.
  // Two separate localhost ports are distinct web origins. The parent cannot
  // access the child DOM under the same-origin policy; only Chrome-granted
  // extension injection may interact with the embedded form.
  const embeddedHtml = `<!doctype html><html><head><meta charset="utf-8"><title>Embedded local QA form</title></head><body>
    <h2>Embedded cross-origin test form</h2><form id="embedded-form">
      <label for="embedded-name">Embedded project name</label>
      <input id="embedded-name" name="embedded-name" required>
      <div id="embedded-combo" role="combobox" aria-expanded="false" tabindex="0"
        onclick="document.getElementById('embedded-options').hidden=false;this.setAttribute('aria-expanded','true')">Category</div>
      <div id="embedded-options" role="listbox" hidden>
        <div id="embedded-option" role="option" onclick="document.getElementById('embedded-category').value='Developer Tools';document.getElementById('embedded-options').hidden=true">Developer Tools</div>
      </div>
      <label for="embedded-category">Selected category</label><input id="embedded-category" name="embedded-category" readonly>
      <button type="button" id="embedded-open" onclick="document.getElementById('embedded-dialog').showModal()">Open embedded dialog</button>
      <button type="submit" id="embedded-submit">Do not submit</button>
    </form>
    <dialog id="embedded-dialog"><h3>Embedded consent modal test</h3>
      <label for="embedded-note">Embedded QA note</label><input id="embedded-note" name="embedded-note">
      <button type="button" id="embedded-close" onclick="this.closest('dialog').close()">Close embedded dialog</button>
    </dialog>
    <script>window.embeddedSubmits=0;document.getElementById('embedded-form').addEventListener('submit',e=>{e.preventDefault();window.embeddedSubmits++})</script>
    </body></html>`;
  iframeServer=createServer((req,res)=>{
    if(req.url!=='/embedded'){res.writeHead(404);res.end('not found');return}
    res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'});
    res.end(embeddedHtml);
  });
  await new Promise((resolve,reject)=>{
    iframeServer.once('error',reject);
    iframeServer.listen(0,'127.0.0.1',resolve);
  });
  const embeddedUrl='http://127.0.0.1:'+iframeServer.address().port+'/embedded';
  const html='<!doctype html><html><head><meta charset="utf-8"><title>Daiki local forms QA</title></head>'+
    '<body><h1>Owner authorized local form QA</h1><form id="qa-form">'+
    '<label for="qa-name">QA name</label><input id="qa-name" name="qa-name" required>'+
    '<label for="qa-topic">QA topic</label><select id="qa-topic"><option value="">Choose</option><option value="safe">Safe</option></select>'+
    '<label for="qa-note">QA note</label><textarea id="qa-note"></textarea>'+
    '<button type="button" id="qa-open-dialog" onclick="document.querySelector(\'#qa-dialog\').showModal()">Open dialog</button>'+
    '<button type="submit" id="qa-submit">Do not submit</button></form>'+
    '<dialog id="qa-dialog"><h2>QA dialog</h2><label for="qa-dialog-input">Dialog answer</label>'+
    '<input id="qa-dialog-input"><button type="button" id="qa-close-dialog" onclick="this.closest(\'dialog\').close()">Close dialog</button></dialog>'+
    '<script>globalThis.__qaSubmissions=0;document.getElementById("qa-form").addEventListener("submit",e=>{e.preventDefault();globalThis.__qaSubmissions++})</script>'+
    '<iframe id="qa-embedded-frame" src="'+embeddedUrl+'" title="Embedded cross-origin form"></iframe>'+
    '</body></html>';
  fixtureServer=createServer((req,res)=>{
    if(req.url!=='/qa'){res.writeHead(404);res.end('missing');return;}
    res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'});
    res.end(html);
  });
  await new Promise((resolve,reject)=>{
    fixtureServer.once('error',reject);
    fixtureServer.listen(0,'127.0.0.1',resolve);
  });
  const fixtureUrl='http://127.0.0.1:'+fixtureServer.address().port+'/qa';
  const fixtureTarget=await cmd('Target.createTarget',{url:fixtureUrl});
  const {sessionId:fixtureSession}=await cmd('Target.attachToTarget',{targetId:fixtureTarget.targetId,flatten:true});
  await cmd('Runtime.enable',{},fixtureSession);
  let pageReady=false;
  for(let i=0;i<35;i++){
    try {
      const ready=await cmd('Runtime.evaluate',{
        expression:'document.readyState === "complete" && !!document.querySelector("#qa-name") && globalThis.__qaSubmissions === 0',
        returnByValue:true
      },fixtureSession);
      if(ready?.result?.value===true){pageReady=true;break;}
    }catch{}
    await pause(130);
  }
  if(!pageReady)throw Error('Disposable local form did not load before native CLI test');
  let fixtureTab=null;
  const runLocal=(message)=>{
    const proc=spawnSync(nativeExe,['cli',alias,JSON.stringify(message)],{
      timeout:12000,encoding:'utf8',windowsHide:true,env:process.env
    });
    if(proc.status!==0)throw Error('Local QA command process failed '+JSON.stringify({op:message.op,stderr:proc.stderr?.slice(0,300)}));
    let parsed;try{parsed=JSON.parse(proc.stdout)}catch{throw Error('Invalid native JSON from '+message.op);}
    if(parsed.ok!==true)throw Error('Local QA browser op failed '+message.op+': '+JSON.stringify(parsed).slice(0,400));
    return parsed.data;
  };
  for(let i=0;i<30;i++){
    const tabs=runLocal({op:'tabs'});
    fixtureTab=Array.isArray(tabs)?tabs.find(t=>t.url===fixtureUrl):null;
    if(fixtureTab?.id)break;
    await pause(180);
  }
  if(!fixtureTab?.id)throw Error('Local QA fixture tab not found via actual Chrome native bridge');
  const tabId=fixtureTab.id;
  let scan;
  for(let i=0;i<15;i++){
    try{
      scan=runLocal({op:'form_scan',tabId});
      if(scan?.stable===true&&scan.fields?.some(f=>f.selector==='#qa-name'))break;
    }catch{}
    await pause(180);
  }
  if(!scan?.stable||!scan.fields?.some(f=>f.selector==='#qa-name'))
    throw Error('Local form_scan did not recognize the real Chrome form');
  console.log('CHROME_LOCAL_FORM_SCAN_PASS');
  const filled=runLocal({op:'fill_batch',tabId,fields:[
    {selector:'#qa-name',value:'Daiki QA'},
    {selector:'#qa-topic',value:'safe'},
    {selector:'#qa-note',value:'Authorized local fixture'}
  ]});
  if(filled?.filled!==3||filled?.failed!==0)
    throw Error('Local form fill_batch did not verify three fields');
  const localState=await cmd('Runtime.evaluate',{
    expression:'JSON.stringify({name:document.querySelector("#qa-name").value,topic:document.querySelector("#qa-topic").value,note:document.querySelector("#qa-note").value,submits:globalThis.__qaSubmissions})',
    returnByValue:true
  },fixtureSession);
  const formState=JSON.parse(localState?.result?.value||'{}');
  if(formState.name!=='Daiki QA'||formState.topic!=='safe'||formState.note!=='Authorized local fixture'||formState.submits!==0)
    throw Error('Local fixture DOM mismatch or form submitted without consent');
  console.log('CHROME_LOCAL_FORM_FILL_VERIFIED_WITHOUT_SUBMIT_PASS');
  runLocal({op:'click',tabId,selector:'#qa-open-dialog'});
  const dialogScan=runLocal({op:'form_scan',tabId});
  if(dialogScan?.scope!=='dialog'||!dialogScan?.fields?.some(f=>f.selector==='#qa-dialog-input'))
    throw Error('Open local dialog not detected or not scoped');
  console.log('CHROME_LOCAL_DIALOG_SCOPED_SCAN_PASS');
  const dialogFill=runLocal({op:'fill_batch',tabId,fields:[{selector:'#qa-dialog-input',value:'Modal QA approved'}]});
  if(dialogFill?.filled!==1||dialogFill?.failed!==0)throw Error('Local modal fill not confirmed');
  const dialogState=await cmd('Runtime.evaluate',{
    expression:'JSON.stringify({value:document.querySelector("#qa-dialog-input").value,opened:document.querySelector("#qa-dialog").open,submits:globalThis.__qaSubmissions})',
    returnByValue:true
  },fixtureSession);
  const modal=JSON.parse(dialogState?.result?.value||'{}');
  if(modal.value!=='Modal QA approved'||modal.opened!==true||modal.submits!==0)
    throw Error('Local modal value not persisted or unauthorized submit occurred');
  runLocal({op:'click',tabId,selector:'#qa-close-dialog'});
  console.log('CHROME_LOCAL_DIALOG_FILL_AND_CLOSE_PASS');
  const parentIsolation=await cmd('Runtime.evaluate',{
    expression:"(()=>{try{document.querySelector('#qa-embedded-frame').contentWindow.document.querySelector('#embedded-name');return false}catch(e){return e.name==='SecurityError'}})()",
    returnByValue:true
  },fixtureSession);
  if(parentIsolation?.result?.value!==true)throw Error('Iframe is not truly cross-origin');
  console.log('CHROME_CROSS_ORIGIN_BROWSER_ISOLATION_PASS');

  let embeddedField=null,embeddedOpen=null;
  for(let i=0;i<22;i++){
    const scan=runLocal({op:'form_scan',tabId});
    embeddedField=scan.fields?.find(f=>f.name==='embedded-name'&&f.frameId>0&&f.frameUrl===embeddedUrl);
    embeddedOpen=scan.buttons?.find(b=>b.text==='Open embedded dialog'&&b.frameId===embeddedField?.frameId);
    if(embeddedField&&embeddedOpen)break;
    await pause(180);
  }
  if(!embeddedField||!embeddedOpen||!/^frame:\d+:[A-Za-z0-9-]{8,100}:/.test(embeddedField.selector))
    throw Error('Chrome extension failed to discover cross-origin embedded form and its button');
  console.log('CHROME_CROSS_ORIGIN_IFRAME_FORM_SCAN_PASS');
  const embeddedFill=runLocal({op:'fill_batch',tabId,
    fields:[{selector:embeddedField.selector,value:'Verified iframe QA'}]});
  if(embeddedFill.filled!==1||embeddedFill.failed!==0||embeddedFill.submitted!==false)
    throw Error('Chrome failed to fill field in authorized cross-origin iframe');
  console.log('CHROME_CROSS_ORIGIN_IFRAME_FORM_FILL_PASS');
  const comboScan=runLocal({op:'form_scan',tabId});
  const combo=comboScan.fields?.find(f=>f.frameId===embeddedField.frameId&&
    f.selector?.endsWith(':#embedded-combo')&&f.type==='combobox');
  if(!combo)throw Error('Embedded combobox is absent from frame form_scan');
  runLocal({op:'click',tabId,selector:combo.selector});
  const optionsScan=runLocal({op:'form_scan',tabId});
  const option=optionsScan.buttons?.find(b=>b.frameId===embeddedField.frameId&&
    b.text==='Developer Tools'&&b.selector.endsWith(':#embedded-option'));
  if(!option)throw Error('Visible embedded role=option not discovered');
  runLocal({op:'click',tabId,selector:option.selector});
  const categoryScan=runLocal({op:'form_scan',tabId});
  const category=categoryScan.fields?.find(f=>f.name==='embedded-category'&&
    f.frameId===embeddedField.frameId);
  if(category?.hasValue!==true)throw Error('Embedded custom select click not reflected');
  console.log('CHROME_CROSS_ORIGIN_IFRAME_COMBOBOX_PASS');

  const afterEmbeddedFill=runLocal({op:'form_scan',tabId});
  const checked=afterEmbeddedFill.fields?.find(f=>f.name==='embedded-name'&&f.frameId===embeddedField.frameId);
  if(checked?.hasValue!==true)throw Error('Embedded form did not retain verified value');
  const openAgain=afterEmbeddedFill.buttons?.find(b=>b.text==='Open embedded dialog'&&b.frameId===embeddedField.frameId);
  if(!openAgain)throw Error('Missing embedded modal trigger after form rescan');
  runLocal({op:'click',tabId,selector:openAgain.selector});
  const modalScan=runLocal({op:'form_scan',tabId});
  const modalField=modalScan.fields?.find(f=>f.name==='embedded-note'&&f.frameId===embeddedField.frameId);
  if(!modalField)throw Error('Cross-origin modal not scoped in frame scan');
  const modalFill=runLocal({op:'fill_batch',tabId,fields:[
    {selector:modalField.selector,value:'Cross origin modal verified'}
  ]});
  if(modalFill.filled!==1||modalFill.failed!==0)
    throw Error('Cross-origin modal fill failed');
  console.log('CHROME_CROSS_ORIGIN_IFRAME_MODAL_PASS');
  const noSubmit=runLocal({op:'form_scan',tabId});
  if(noSubmit.submitted!==false)throw Error('Cross-origin fixture was submitted');
  await cmd('Target.closeTarget',{targetId:fixtureTarget.targetId});
  fixtureServer.closeAllConnections();
  await new Promise(resolve=>fixtureServer.close(resolve));
  fixtureServer=null;
  iframeServer.closeAllConnections();
  await new Promise(resolve=>iframeServer.close(resolve));
  iframeServer=null;

  const revoke=await evaluate(call({action:'disable'}));
  if(revoke.error||revoke.response?.ok!==true)
    throw Error('Could not revoke Chrome access using popup control');
  const state=await evaluate(call({action:'state'}));
  if(state.error||state.response?.data?.authorized!==false)
    throw Error('Chrome extension did not revoke profile access');
  console.log('CHROME_OWNER_REVOKES_PROFILE_ACCESS_PASS');
}finally{
  if(fixtureServer){try{fixtureServer.closeAllConnections();fixtureServer.close()}catch{}}
  if(iframeServer){try{iframeServer.closeAllConnections();iframeServer.close()}catch{}}
  try{ws.close()}catch{}
}
