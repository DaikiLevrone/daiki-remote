const $=id=>document.getElementById(id);
function request(action,extra={}){return new Promise((resolve,reject)=>chrome.runtime.sendMessage({action,...extra},response=>{
  if(chrome.runtime.lastError)return reject(Error(chrome.runtime.lastError.message));
  if(!response||!response.ok)return reject(Error(response?.error||"Sin respuesta de Chrome Bridge"));resolve(response.data);
}));}
const themes=new Set(["dark","light","contrast"]);
function applyTheme(theme){
  const choice=themes.has(theme)?theme:"dark";
  document.body.dataset.theme=choice;
  document.querySelectorAll("[data-variant]").forEach(el=>el.setAttribute("aria-pressed",String(el.dataset.variant===choice)));
}
chrome.storage.local.get(["visualTheme"],result=>{if(!chrome.runtime.lastError)applyTheme(result?.visualTheme);});
document.querySelectorAll("[data-variant]").forEach(el=>el.addEventListener("click",()=>{
  const theme=el.dataset.variant;if(!themes.has(theme))return;
  chrome.storage.local.set({visualTheme:theme},()=>{if(chrome.runtime.lastError)$("info").textContent="No se pudo guardar la apariencia: "+chrome.runtime.lastError.message;else applyTheme(theme);});
}));
chrome.storage.onChanged.addListener((changes,area)=>{if(area==="local"&&changes.visualTheme)applyTheme(changes.visualTheme.newValue);});
let refreshing=false;
async function refresh(){
  if(refreshing)return;refreshing=true;
  try{
    const state=await request("state");
    if(document.activeElement!==$("alias"))$("alias").value=state.alias||"daiki";
    const granted=state.authorized===true,connected=state.connected===true;
    const mode=!granted?"off":!connected?"reconnect":state.active?"active":"ready";
    document.body.dataset.mode=mode;
    $("status").textContent=granted&&connected?"Bridge conectado":granted?"Reconexión pendiente":"Acceso sin autorizar";
    const recovery=state.nativeRecovery||{};
    $("status-sub").textContent=mode==="active"?"Daiki está utilizando Chrome":mode==="ready"?"Autorizado y listo para recibir acciones":mode==="reconnect"?"Reconexión automática · intento "+Math.max(1,Number(recovery.reconnectAttempts)||1):"Autoriza el perfil una sola vez";
    $("enable").textContent=granted?(connected?"Acceso autorizado":"Reconectar perfil"):"Autorizar este perfil";
    $("enable").disabled=granted&&connected;$("stop").disabled=!granted;
  }catch(error){document.body.dataset.mode="reconnect";$("status").textContent="Bridge sin respuesta";$("status-sub").textContent=error.message;}
  finally{refreshing=false;}
}
$("enable").addEventListener("click",async()=>{
  try{await request("enable",{alias:$("alias").value.trim()});$("info").textContent="Perfil autorizado. El acceso continúa hasta pulsar Detener.";}
  catch(error){$("info").textContent="No se pudo autorizar: "+error.message;}await refresh();
});
$("stop").addEventListener("click",async()=>{
  try{await request("disable");$("info").textContent="Acceso revocado. El control está detenido.";}
  catch(error){$("info").textContent="Error al detener: "+error.message;}await refresh();
});
$("preview-button").addEventListener("click",async()=>{
  try{const [tab]=await chrome.tabs.query({active:true,currentWindow:true});
    if(!tab||!/^https?:\/\//.test(tab.url||""))throw Error("La pestaña activa no permite captura.");
    $("preview").src=await chrome.tabs.captureVisibleTab(tab.windowId,{format:"png"});
    $("preview").hidden=false;$("info").textContent=tab.title||"Pestaña activa";
  }catch(error){$("info").textContent=error.message;}
});
refresh();setInterval(refresh,3500);
$("universal-panel").addEventListener("click",()=>chrome.tabs.create({url:chrome.runtime.getURL("universal-panel.html")}));
