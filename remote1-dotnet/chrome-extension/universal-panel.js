const $=id=>document.getElementById(id);let tabs=[],grant=null;
async function ask(action,extra={}){const r=await chrome.runtime.sendMessage({action,...extra});if(!r?.ok)throw Error(r?.error||"No response");return r.data;}
const show=x=>{$("status").textContent=typeof x==="string"?x:JSON.stringify(x,null,2);};
function wrap(fn){return async()=>{try{await fn();}catch(e){show(e.message);}};}
async function refresh(){tabs=await ask("universal_tabs");$("tab").replaceChildren(...tabs.map(t=>{const o=document.createElement("option");o.value=t.id;o.textContent=t.title+" — "+t.url;return o;}));}
$("refresh").onclick=wrap(refresh);
$("grant").onclick=wrap(async()=>{const t=tabs.find(t=>t.id===Number($("tab").value)),f=$("file").files[0];if(!t||!f||f.size>4*1024*1024)throw Error("Selecciona archivo hasta 4 MiB y pestaña");const bytes=new Uint8Array(await f.arrayBuffer());let binary="";for(let i=0;i<bytes.length;i+=8192)binary+=String.fromCharCode(...bytes.subarray(i,i+8192));grant=await ask("universal_grant",{tab_id:t.id,expected_url:t.url,file:{name:f.name,mime:f.type,base64:btoa(binary)}});show(grant);});
$("revoke").onclick=wrap(async()=>{grant=null;show(await ask("universal_revoke"));});
for(const [id,action] of [["attach","attach_file"],["drop","drop_file"]])$(id).onclick=wrap(async()=>{if(!grant)throw Error("Autoriza el archivo primero");const g=grant;grant=null;show(await ask("universal_local_action",{envelope:{version:1,action,tab_id:g.tab_id,expected_url:g.url,grant_id:g.grant_id,selector:$("selector").value,confirm:true}}));});
refresh().catch(e=>show(e.message));