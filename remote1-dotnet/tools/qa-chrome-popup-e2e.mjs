// Disposable GitHub-hosted Windows Chrome extension + native messaging end-to-end QA.
// Chrome runs in a fresh ephemeral profile with ONLY Daiki's unpacked extension.
// All operations are read-only and require this test's explicit popup authorization.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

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
  const revoke=await evaluate(call({action:'disable'}));
  if(revoke.error||revoke.response?.ok!==true)
    throw Error('Could not revoke Chrome access using popup control');
  const state=await evaluate(call({action:'state'}));
  if(state.error||state.response?.data?.authorized!==false)
    throw Error('Chrome extension did not revoke profile access');
  console.log('CHROME_OWNER_REVOKES_PROFILE_ACCESS_PASS');
}finally{
  try{ws.close()}catch{}
}
