"use strict";
let token="",busy=false;
const $=id=>document.getElementById(id);
function show(v){$("output").textContent=typeof v==="string"?v:JSON.stringify(v,null,2)}
async function api(path,opts={}){
 if(!token)throw Error("Introduce la clave privada del operador.");
 const res=await fetch(path,{...opts,cache:"no-store",
  headers:{"Authorization":"Bearer "+token,"X-Daiki-Command":"1","Content-Type":"application/json"}});
 const value=await res.json();
 if(!res.ok||value.ok===false)throw Error(value.error||"HTTP "+res.status);
 return value;
}
$("connect").onclick=async()=>{
 token=$("token").value.trim();$("token").value="";
 try{
  const response=await api("/api/status");
  $("connection").textContent=response.ok?"HP conectado":"No disponible";
  $("connection").className=response.ok?"success":"error";show(response)
 }catch(err){show(String(err));$("connection").textContent="Acceso rechazado";$("connection").className="error";token=""}
};
async function command(op,args={}){
 if(busy)return;busy=true;$("run").disabled=true;show("Ejecutando en HP...");
 try{
  const response=await api("/api/command",{method:"POST",body:JSON.stringify({operation:op,arguments:args})});
  show(response);
 }catch(err){show(String(err))}
 finally{busy=false;$("run").disabled=false}
}
document.querySelectorAll("button[data-op]").forEach(btn=>btn.onclick=()=>{
 let args={};try{args=JSON.parse(btn.dataset.args||"{}")}catch{}command(btn.dataset.op,args);
});
$("run").onclick=()=>{try{command($("operation").value,JSON.parse($("arguments").value))}catch(err){show(String(err))}};
$("operation").onchange=()=>{
 const op=$("operation").value;
 $("arguments").value=JSON.stringify(
 op==="list_directory"?{path:"C:\\ProgramData\\DaikiRemoteMCP\\work",depth:1}:
 op==="read_file"?{path:"C:\\ProgramData\\DaikiRemoteMCP\\work\\USAR_DAIKI_REMOTE_2_PERSONAL.txt",length:50}:
 op==="desktop_action"?{op:"status",params:{}}:
 op==="start_process"?{shell:"powershell",working_directory:"C:\\ProgramData\\DaikiRemoteMCP\\work",command:"Get-Date"}:{},null,2)
};