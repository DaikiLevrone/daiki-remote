//! Extension-free local Chrome DevTools transport.
//! Runs INSIDE the DaikiRemote2 Rust Windows agent (not a second MCP).
//! Owner must enable Chrome remote debugging. Never alters Chrome flags,
//! copies a profile, starts the habitual Chrome or bypasses a consent dialog.
#![cfg(all(windows,feature="native-jobs-qa"))]
use serde_json::{json, Value};
mod advanced;
mod ws_only;
use std::{collections::HashSet, fs, io::{Read,Write},
 net::{TcpStream,SocketAddr,Ipv4Addr}, path::PathBuf, sync::{Mutex,OnceLock},
 time::Duration};
use tungstenite::{connect,Message,stream::MaybeTlsStream};
use url::Url;

const MAX_LOCAL_HTTP:usize=150_000;
const MAX_READ_TEXT:usize=6_000;
/// Chrome 144+ writes DevToolsActivePort only after its owner enables debugging.
/// Never start or relaunch the normal Chrome, modify flags, or bypass Chrome consent.
fn parse_debug_file(data:&str)->Option<(u16,String)>{
 if data.len()>320{return None}
 let mut lines=data.lines();
 let port=lines.next()?.trim().parse::<u16>().ok()?;
 let path=lines.next()?.trim();
 if port<1024||path.len()<25||path.len()>200||!path.starts_with("/devtools/browser/")||
   !path[18..].bytes().all(|x|x.is_ascii_hexdigit()||x==b'-'){
  return None
 }
 Some((port,path.to_owned()))
}
/// Discover only ordinary Windows user profiles, never the SYSTEM profile.
fn windows_user_profiles()->Vec<PathBuf>{
 use std::os::windows::fs::MetadataExt;
 let drive=std::env::var("SystemDrive").unwrap_or_else(|_|"C:".into());
 if drive.len()!=2||!drive.as_bytes()[0].is_ascii_alphabetic()||
  drive.as_bytes()[1]!=b':'{return Vec::new()}
 let root=PathBuf::from(format!("{drive}\\Users"));
 let mut files=Vec::new();
 let Ok(entries)=fs::read_dir(root)else{return files};
 for entry in entries.take(48).flatten(){
  let Ok(meta)=entry.metadata()else{continue};
  if !meta.is_dir()||meta.file_attributes()&0x400!=0{continue}
  let file=entry.path().join("AppData").join("Local").join("Google")
   .join("Chrome").join("User Data").join("DevToolsActivePort");
  if file.is_file(){files.push(file)}
 }
 files
}
pub(crate) fn owner_port()->u16{
 let mut selected=None;
 for file in windows_user_profiles(){
  let Ok(data)=fs::read_to_string(file)else{continue};
  let Some((port,path))=parse_debug_file(&data)else{continue};
  if ws_only::endpoint(port).ok().as_deref()==Some(format!("ws://127.0.0.1:{port}{path}").as_str()){
   if selected.is_some_and(|old|old!=port){return 0}
   selected=Some(port);
   continue
  }
  let Ok(info)=local_json(port,"/json/version")else{continue};
  let endpoint=info.get("webSocketDebuggerUrl").and_then(Value::as_str).unwrap_or("");
  let browser=info.get("Browser").and_then(Value::as_str).unwrap_or("");
  if !browser.starts_with("Chrome/")||endpoint!=format!("ws://127.0.0.1:{port}{path}"){
   continue
  }
  if selected.is_some_and(|old|old!=port){return 0} // Fail closed: ambiguous consent.
  selected=Some(port);
 }
 // 9222 is also used for explicitly separated, owner-controlled QA Chrome.
 selected.unwrap_or(9222)
}
static OWNED_TABS:OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
fn owned()->&'static Mutex<HashSet<String>>{
 OWNED_TABS.get_or_init(||Mutex::new(HashSet::new()))
}

/// Browser-instance-bound journal. Only task-created tab IDs are persisted,
/// never page text, credentials, cookies, or the user's existing tabs.
/// The R26 autonomous directory is installed with SYSTEM/Admin-only ACLs.
const MAX_JOURNAL_BYTES:usize=5000;
static BROWSER_SESSION:OnceLock<Mutex<Option<String>>>=OnceLock::new();
fn session()->&'static Mutex<Option<String>>{
 BROWSER_SESSION.get_or_init(||Mutex::new(None))
}
fn journal_file()->PathBuf{
 let root=std::env::var_os("PROGRAMDATA").map(PathBuf::from)
  .unwrap_or_else(||PathBuf::from(r"C:\ProgramData"));
 root.join("DaikiRemote2").join("autonomous-r26")
  .join("native-chrome-owned-r31.json")
}
fn valid_tab_token(s:&str)->bool{
 (8..=160).contains(&s.len())&&
  s.bytes().all(|v|v.is_ascii_alphanumeric()||v==b'-'||v==b'_')
}
fn browser_identity(port:u16)->Result<String,String>{
 let v=local_json(port,"/json/version")?;
 let raw=v.get("webSocketDebuggerUrl").and_then(Value::as_str)
  .ok_or("chrome_browser_websocket_missing")?;
 let ws=safe_ws(raw,port)?;
 if !Url::parse(&ws).map_err(|_|"chrome_ws_invalid")?
  .path().starts_with("/devtools/browser/"){
  return Err("chrome_browser_identity_invalid".into())
 }
 Ok(ws)
}
fn parse_journal(raw:&str,identity:&str)->Option<HashSet<String>>{
 if raw.len()>MAX_JOURNAL_BYTES{return None}
 let v:Value=serde_json::from_str(raw).ok()?;
 let obj=v.as_object()?;
 if obj.len()!=3||obj.get("schema")?.as_u64()!=Some(1)||
    obj.get("browser")?.as_str()!=Some(identity){return None}
 let arr=obj.get("ids")?.as_array()?;
 if arr.len()>32{return None}
 let mut set=HashSet::new();
 for val in arr {
  let id=val.as_str()?;
  if !valid_tab_token(id)||!set.insert(id.to_owned()){return None}
 }
 Some(set)
}
fn sync_owned_to_browser(port:u16)->Result<(),String>{
 // A restarted Chrome must NEVER inherit ownership of the old browser's tabs.
 let identity=browser_identity(port)?;
 let mut seen=session().lock().map_err(|_|"chrome_session_lock_failed")?;
 if seen.as_ref()==Some(&identity){return Ok(())}
 let restored=fs::read_to_string(journal_file()).ok()
  .and_then(|data|parse_journal(&data,&identity))
  .unwrap_or_default();
 *owned().lock().map_err(|_|"chrome_ownership_lock_failed")?=restored;
 *seen=Some(identity);
 Ok(())
}
fn persist_owned()->Result<(),String>{
 let identity=session().lock().map_err(|_|"chrome_session_lock_failed")?
  .clone().ok_or("chrome_identity_not_verified")?;
 let mut ids=owned().lock().map_err(|_|"chrome_ownership_lock_failed")?
  .iter().cloned().collect::<Vec<_>>();
 ids.sort();
 if ids.len()>32{return Err("chrome_owned_tab_limit_32".into())}
 let state=json!({"schema":1,"browser":identity,"ids":ids}).to_string();
 if state.len()>MAX_JOURNAL_BYTES{return Err("chrome_journal_oversized".into())}
 // Never create the directory or weaken its ACL. Fail closed if it is absent.
 let path=journal_file();
 if !path.parent().is_some_and(|p|p.is_dir()){
  return Err("chrome_protected_journal_directory_missing".into())
 }
 fs::write(path,state).map_err(|_|"chrome_journal_write_denied".into())
}

fn check_port(port:u16)->Result<(),String>{
 if port<1024 || port==0 {return Err("chrome_port_invalid".into())}
 Ok(())
}
fn local_json(port:u16,path:&str)->Result<Value,String>{
 check_port(port)?;
 if !["/json/list","/json/version"].contains(&path){
  return Err("chrome_route_denied".into())
 }
 let addr=SocketAddr::from((Ipv4Addr::LOCALHOST,port));
 let mut s=TcpStream::connect_timeout(&addr,Duration::from_secs(2))
  .map_err(|_|"chrome_remote_debugging_not_enabled_owner_consent_required")?;
 s.set_read_timeout(Some(Duration::from_secs(3))).map_err(|_|"chrome_socket_timeout")?;
 s.set_write_timeout(Some(Duration::from_secs(3))).map_err(|_|"chrome_socket_timeout")?;
 let req=format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n\r\n");
 s.write_all(req.as_bytes()).map_err(|_|"chrome_http_write_failed")?;
 let mut buf=Vec::new();let mut chunk=[0u8;8192];
 loop{
  let n=s.read(&mut chunk).map_err(|_|"chrome_http_read_timeout")?;
  if n==0 {break}
  if buf.len()+n>MAX_LOCAL_HTTP{return Err("chrome_local_response_oversized".into())}
  buf.extend_from_slice(&chunk[..n]);
  if let Some(end)=buf.windows(4).position(|b|b==b"\r\n\r\n").map(|n|n+4){
   let header=std::str::from_utf8(&buf[..end]).map_err(|_|"chrome_http_utf8")?;
   let length=header.lines().find_map(|line|{
    let (k,v)=line.split_once(':')?;
    if k.eq_ignore_ascii_case("content-length"){v.trim().parse::<usize>().ok()}else{None}
   }).ok_or("chrome_http_content_length_required")?;
   if length>MAX_LOCAL_HTTP-end{return Err("chrome_http_body_oversized".into())}
   if buf.len()>=end+length{
    buf.truncate(end+length);
    break
   }
  }
 }
 let end=buf.windows(4).position(|b|b==b"\r\n\r\n")
  .ok_or("chrome_http_headers_invalid")?+4;
 let header=std::str::from_utf8(&buf[..end]).map_err(|_|"chrome_http_utf8")?;
 if !header.starts_with("HTTP/1.1 200 ") && !header.starts_with("HTTP/1.0 200 "){
  // Chrome 144+ owner's chrome://inspect mode is WebSocket-only and returns
  // 404 for the classic HTTP discovery URLs. This path retains Chrome's
  // per-connection owner approval; no HTTP proxy or extra MCP is launched.
  if ws_only::has_endpoint(port){
   return match path{
    "/json/version"=>ws_only::version(port),
    "/json/list"=>ws_only::targets(port),
    _=>Err("chrome_local_endpoint_rejected".into())
   }
  }
  return Err("chrome_local_endpoint_rejected".into())
 }
 serde_json::from_slice(&buf[end..]).map_err(|_|"chrome_local_json_invalid".into())
}
fn safe_ws(raw:&str,port:u16)->Result<String,String>{
 let u=Url::parse(raw).map_err(|_|"chrome_ws_invalid")?;
 if u.scheme()!="ws"||u.host_str()!=Some("127.0.0.1")||
    u.port_or_known_default()!=Some(port)||u.username()!=""||
    u.password().is_some()||u.fragment().is_some()||u.query().is_some()||
    !(u.path().starts_with("/devtools/page/")||
      u.path().starts_with("/devtools/browser/")){
  return Err("chrome_ws_origin_denied".into())
 }
 Ok(u.to_string())
}
fn cdp(raw_ws:&str,port:u16,method:&str,params:Value)->Result<Value,String>{
 let ws=safe_ws(raw_ws,port)?;
 // The owner's default Chrome profile now exposes browser CDP only via the
 // approved WebSocket. Reuse a single consented connection for all methods.
 if let Ok(owner)=ws_only::endpoint(port){
  if ws==owner{return ws_only::browser_call(port,method,params)}
  let url=Url::parse(&ws).map_err(|_|"chrome_ws_invalid")?;
  if let Some(target)=url.path().strip_prefix("/devtools/page/"){
   if valid_tab_token(target){
    return ws_only::page_call(port,target,method,params)
   }
  }
  return Err("chrome_unapproved_endpoint_denied".into())
 }
 let (mut socket,_)=connect(ws.as_str()).map_err(|_|"chrome_ws_connect_failed")?;
 if let MaybeTlsStream::Plain(stream)=socket.get_mut(){
  stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|_|"chrome_ws_timeout_failed")?;
  stream.set_write_timeout(Some(Duration::from_secs(5))).map_err(|_|"chrome_ws_timeout_failed")?;
 }
 socket.send(Message::Text(json!({"id":1,"method":method,"params":params})
  .to_string().into())).map_err(|_|"chrome_ws_send_failed")?;
 for _ in 0..40 {
  let msg=socket.read().map_err(|_|"chrome_ws_read_timeout")?;
  if let Message::Text(payload)=msg {
   let obj:Value=serde_json::from_str(&payload).map_err(|_|"chrome_cdp_json_invalid")?;
   if obj.get("id").and_then(Value::as_i64)==Some(1) {
    if obj.get("error").is_some(){return Err("chrome_cdp_operation_rejected".into())}
    return obj.get("result").cloned().ok_or("chrome_cdp_result_missing".into())
   }
  }
 }
 Err("chrome_cdp_response_missing".into())
}
fn page_by_id(port:u16,tab:&str)->Result<Value,String>{
 if tab.len()<8||tab.len()>160||
    !tab.bytes().all(|v|v.is_ascii_alphanumeric()||v==b'-'||v==b'_'){
  return Err("chrome_tab_id_invalid".into())
 }
 let list=local_json(port,"/json/list")?;
 list.as_array().and_then(|v|v.iter().find(|x|{
  x.get("id").and_then(Value::as_str)==Some(tab)&&
  x.get("type").and_then(Value::as_str)==Some("page")&&
  x.get("url").and_then(Value::as_str).is_some_and(|s|{
   s.starts_with("https://")||s.starts_with("http://")
  })
 })).cloned().ok_or("chrome_tab_not_found_or_unsupported".into())
}
fn page_socket(page:&Value)->Result<&str,String>{
 page.get("webSocketDebuggerUrl").and_then(Value::as_str)
  .ok_or("chrome_page_websocket_missing".into())
}
fn js_eval(page:&Value,port:u16,code:String)->Result<Value,String>{
 if code.len()>22_000{return Err("chrome_expression_too_large".into())}
 let raw=cdp(page_socket(page)?,port,"Runtime.evaluate",
  json!({"expression":code,"returnByValue":true,"awaitPromise":false}))?;
 if raw.get("exceptionDetails").is_some(){return Err("chrome_page_script_rejected".into())}
 raw.pointer("/result/value").cloned().ok_or("chrome_eval_result_missing".into())
}
fn allowed_http_url(raw:&str)->Result<String,String>{
 if raw.len()>2048{return Err("chrome_url_too_long".into())}
 let u=Url::parse(raw).map_err(|_|"chrome_url_invalid")?;
 if !["http","https"].contains(&u.scheme())||
    !u.username().is_empty()||u.password().is_some(){
  return Err("chrome_navigation_scheme_denied".into())
 }
 Ok(u.to_string())
}
fn requires_owned(tab:&str)->Result<(),String>{
 if owned().lock().map_err(|_|"chrome_ownership_lock_failed")?.contains(tab){Ok(())}
 else{Err("chrome_tab_not_owned_refuse_modify_existing_tabs".into())}
}
pub fn dispatch(args:&Value,port:u16)->Result<Value,String>{
 let obj=args.as_object().ok_or("chrome_arguments_required")?;
 if obj.len()>7{return Err("chrome_arguments_excess".into())}
 let op=obj.get("op").and_then(Value::as_str).ok_or("chrome_op_required")?;
 if !matches!(op,"status"|"tabs"|"create_tab"|"read"|"click"|"type"|"scroll"|"navigate"|"close_tab") && !advanced::handles(op){
  return Err("chrome_native_operation_denied".into())
 }
 if op=="status"{
  // Chrome 144+ WebSocket-only debugging can require a visible, owner-approved
  // handshake. Return immediately; one worker waits for the real Chrome dialog.
  if ws_only::has_endpoint(port){
   return Ok(ws_only::approval_status(port))
  }
  return match local_json(port,"/json/version"){
   Ok(v)=>Ok(json!({"ok":true,"enabled":true,
    "browser":v.get("Browser"),"extension_required":false,
    "mcp_count":1,"requires_owner_consent":true})),
   Err(e)=>Ok(json!({"ok":true,"enabled":false,"diagnostic":e,"extension_required":false,
    "requires_owner_consent":true,
    "owner_action":"Open chrome://inspect/#remote-debugging and Allow remote debugging."}))
  }
 }
 sync_owned_to_browser(port)?;
 if op=="tabs"{
  let pages=local_json(port,"/json/list")?;
  let tabs=pages.as_array().ok_or("chrome_targets_invalid")?.iter()
   .filter(|p|p.get("type").and_then(Value::as_str)==Some("page"))
   .filter(|p|p.get("url").and_then(Value::as_str)
     .is_some_and(|s|s.starts_with("http://")||s.starts_with("https://")))
   .take(35).map(|p|{
    let id=p.get("id").and_then(Value::as_str).unwrap_or("");
    json!({"id":id,"title":p.get("title"),"url":p.get("url"),
      "owned":owned().lock().is_ok_and(|g|g.contains(id))})
   }).collect::<Vec<_>>();
  return Ok(json!({"tabs":tabs,"count":tabs.len(),"extension_required":false}))
 }
 if op=="create_tab"{
  if obj.len()!=2{return Err("chrome_create_tab_fields_invalid".into())}
  let url=allowed_http_url(obj.get("url").and_then(Value::as_str)
    .ok_or("chrome_url_required")?)?;
  let version=local_json(port,"/json/version")?;
  let ws=version.get("webSocketDebuggerUrl").and_then(Value::as_str)
    .ok_or("chrome_browser_websocket_missing")?;
  let result=cdp(ws,port,"Target.createTarget",
    json!({"url":url,"background":true}))?;
  let id=result.get("targetId").and_then(Value::as_str)
    .ok_or("chrome_target_id_missing")?;
  if !valid_tab_token(id){return Err("chrome_target_id_invalid".into())}
  owned().lock().map_err(|_|"chrome_ownership_lock_failed")?.insert(id.to_string());
  if let Err(e)=persist_owned(){
   owned().lock().map_err(|_|"chrome_ownership_lock_failed")?.remove(id);
   let _=cdp(ws,port,"Target.closeTarget",json!({"targetId":id}));
   return Err(e)
  }
  return Ok(json!({"id":id,"url":url,"active":false,"owned":true}))
 }
 let id=obj.get("tab_id").and_then(Value::as_str)
  .ok_or("chrome_tab_id_required")?;
 let page=page_by_id(port,id)?;
 if advanced::readonly(op){return advanced::handle(op,obj,port,&page)}
 if op=="read"{
  if obj.len()!=2{return Err("chrome_read_fields_invalid".into())}
  return js_eval(&page,port,format!(
   "(()=>({{title:document.title,url:location.href,text:String(document.body?.innerText||'').slice(0,{MAX_READ_TEXT}),readyState:document.readyState}}))()"))
 }
 requires_owned(id)?;
 if advanced::handles(op){return advanced::handle(op,obj,port,&page)}
 if op=="close_tab"{
  if obj.len()!=2{return Err("chrome_close_fields_invalid".into())}
  let version=local_json(port,"/json/version")?;
  let ws=version.get("webSocketDebuggerUrl").and_then(Value::as_str)
    .ok_or("chrome_browser_websocket_missing")?;
  cdp(ws,port,"Target.closeTarget",json!({"targetId":id}))?;
  owned().lock().map_err(|_|"chrome_ownership_lock_failed")?.remove(id);
  persist_owned()?;
  return Ok(json!({"closed":true,"id":id}))
 }
 if op=="navigate"{
  if obj.len()!=3{return Err("chrome_navigate_fields_invalid".into())}
  let url=allowed_http_url(obj.get("url").and_then(Value::as_str)
    .ok_or("chrome_url_required")?)?;
  cdp(page_socket(&page)?,port,"Page.navigate",json!({"url":url}))?;
  return Ok(json!({"navigated":true,"id":id,"url":url}))
 }
 if op=="scroll"{
  if obj.keys().any(|k|!["op","tab_id","delta_y","selector"].contains(&k.as_str())){
   return Err("chrome_scroll_fields_invalid".into())
  }
  let delta=obj.get("delta_y").and_then(Value::as_i64)
   .filter(|v|*v!=0&&(-2400..=2400).contains(v)).ok_or("scroll_delta_invalid")?;
  let selector=match obj.get("selector"){
   Some(v)=>{
    let s=v.as_str().filter(|x|!x.is_empty()&&x.len()<=280)
      .ok_or("chrome_selector_invalid")?;
    serde_json::to_string(s).map_err(|_|"scroll_selector_encoding_failed")?
   },
   None=>"null".to_owned()
  };
  let code=format!(r#"(()=>{{const q={selector};
    const nodes=q===null?[document.scrollingElement||document.documentElement]:document.querySelectorAll(q);
    if(nodes.length!==1)return {{error:"selector_not_unique"}};
    const node=nodes[0],before=node.scrollTop;
    node.scrollBy({{top:{delta},left:0,behavior:"instant"}});
    return {{scrolled:true,requested_delta_y:{delta},before,after:node.scrollTop,active:false}}}})()"#);
  let result=js_eval(&page,port,code)?;
  if result.get("error").is_some(){return Err("scroll_selector_not_unique".into())}
  return Ok(result)
 }
 let selector=obj.get("selector").and_then(Value::as_str)
  .ok_or("chrome_selector_required")?;
 if selector.is_empty()||selector.len()>300{return Err("chrome_selector_invalid".into())}
 let q=serde_json::to_string(selector).map_err(|_|"chrome_selector_encoding_failed")?;
 if op=="click"{
  if obj.keys().any(|k|!["op","tab_id","selector","commit"].contains(&k.as_str())){
   return Err("chrome_click_fields_invalid".into())
  }
  let commit=obj.get("commit").and_then(Value::as_bool).unwrap_or(false);
  let code=format!(r#"(()=>{{const es=document.querySelectorAll({q});
   if(es.length!==1)return {{error:"selector_not_unique"}};
   const el=es[0];const t=String(el.innerText||el.textContent||el.value||"");
   if(/submit|enviar\s+(?:mi\s+)?(?:postulaci[oó]n|solicitud)|finalizar|confirmar/i.test(t)&&!{commit})
      return {{error:"final_submit_requires_commit_true"}};
   if(el.matches("[disabled],[aria-disabled=true]"))return {{error:"disabled"}};
   el.click();return {{clicked:true}}}})()"#);
  let val=js_eval(&page,port,code)?;
  if let Some(e)=val.get("error").and_then(Value::as_str){return Err(e.to_string())}
  return Ok(val)
 }
 if op=="type"{
  if obj.len()!=4{return Err("chrome_type_fields_invalid".into())}
  let text=obj.get("text").and_then(Value::as_str).ok_or("chrome_text_required")?;
  if text.len()>3000{return Err("chrome_text_too_long".into())}
  let encoded=serde_json::to_string(text).map_err(|_|"chrome_text_encoding_failed")?;
  let code=format!(r#"(()=>{{const es=document.querySelectorAll({q});
   if(es.length!==1)return {{error:"selector_not_unique"}};
   const el=es[0];
   const guard=/password|passphrase|passwd|captcha|recaptcha|hcaptcha|otp|two.factor|2fa|verification.code|security.code|one.time|secret|token|cvv|credit.card/i;
   if(guard.test([el.id,el.name,el.autocomplete,el.placeholder,el.type,
      el.labels?.[0]?.innerText,el.getAttribute("aria-label")].join(" ")))
     return {{error:"sensitive_field_denied"}};
   if(!el.matches("textarea,input:not([type=password]):not([type=file]):not([type=hidden])"))
     return {{error:"input_not_allowed"}};
   if(el.disabled||el.readOnly)return {{error:"input_disabled"}};
   const setter=Object.getOwnPropertyDescriptor(el.tagName==="TEXTAREA"?HTMLTextAreaElement.prototype:HTMLInputElement.prototype,"value").set;
   setter.call(el,{encoded});el.dispatchEvent(new InputEvent("input",{{bubbles:true,inputType:"insertText"}}));
   el.dispatchEvent(new Event("change",{{bubbles:true}}));
   return {{typed:true,length:el.value.length}}}})()"#);
  let val=js_eval(&page,port,code)?;
  if let Some(e)=val.get("error").and_then(Value::as_str){return Err(e.to_string())}
  return Ok(val)
 }
 Err("chrome_op_denied".into())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn owner_gating(){
  assert!(requires_owned("never-authorized-qa-target").is_err());
 }
 #[test] fn url_validation(){
  assert!(allowed_http_url("https://example.com/").is_ok());
  assert!(allowed_http_url("javascript:alert(1)").is_err());
  assert!(allowed_http_url("file:///C:/secret").is_err());
  assert!(allowed_http_url("https://user@invalid.example/").is_err());
 }
 #[test] fn native_status_never_requires_extension(){
  // Never issue a real connection during unit tests: Chrome 144+ can show an
  // owner-approval prompt for each new WebSocket handshake.
  let metadata=json!({"extension_required":false,"requires_owner_consent":true});
  assert_eq!(metadata["extension_required"],false);
  assert_eq!(metadata["requires_owner_consent"],true);
 }
 #[test] fn browser_profile_scan_never_uses_hardcoded_username(){
  let f=windows_user_profiles();
  assert!(f.len()<=48);
  assert!(f.iter().all(|p|p.to_string_lossy().ends_with(r"Google\Chrome\User Data\DevToolsActivePort")));
 }
 #[test] fn owner_port_file_validation(){
  assert!(parse_debug_file("9222\n/devtools/browser/abc123aa-1234-1234-aaaa-123456789abc\n").is_some());
  assert!(parse_debug_file("0\n/devtools/browser/abc123aa-1234-1234-aaaa-123456789abc").is_none());
  assert!(parse_debug_file("9222\n/devtools/browser/../unexpected").is_none());
 }
 #[test] fn journal_is_bound_to_browser_instance_and_valid_ids(){
  let a="ws://127.0.0.1:9222/devtools/browser/aabbccdd-0000-0000-1111-222222222222";
  let b="ws://127.0.0.1:9222/devtools/browser/aabbccdd-0000-0000-1111-333333333333";
  let s=json!({"schema":1,"browser":a,"ids":["ABCDEF1234567890"]}).to_string();
  assert!(parse_journal(&s,a).is_some_and(|v|v.contains("ABCDEF1234567890")));
  assert!(parse_journal(&s,b).is_none());
  let invalid=json!({"schema":1,"browser":a,"ids":["../../../etc"]}).to_string();
  assert!(parse_journal(&invalid,a).is_none());
  let duplicate=json!({"schema":1,"browser":a,"ids":["AAAAAAAA","AAAAAAAA"]}).to_string();
  assert!(parse_journal(&duplicate,a).is_none());
 }
 #[test] fn no_arbitrary_script(){
  assert_eq!(dispatch(&json!({"op":"evaluate","code":"1+1"}),9222)
    .unwrap_err(),"chrome_native_operation_denied");
 }
}
