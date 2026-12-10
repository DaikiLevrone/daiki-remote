//! Chrome 144+ approval-based WebSocket transport for an already-running, owner-approved browser.
//! Uses the browser identity written in DevToolsActivePort. No flags, profiles,
//! HTTP discovery workaround, extra MCP, or consent bypass.
//! One verified browser WebSocket is retained to avoid repeated approval prompts.
mod consent;
pub(super) fn approval_status(port:u16)->Value{consent::status(port)}
use super::{parse_debug_file,windows_user_profiles,valid_tab_token,safe_ws};
use serde_json::{json,Value};
use std::{collections::HashMap,net::{TcpStream,SocketAddr,Ipv4Addr},
 sync::{Mutex,OnceLock},time::Duration};
use tungstenite::{client,Message,WebSocket};

pub(super) fn endpoint(port:u16)->Result<String,String>{
 if port<1024{return Err("chrome_debug_port_invalid".into())}
 let mut endpoints=Vec::new();
 for file in windows_user_profiles(){
  let Ok(raw)=std::fs::read_to_string(file)else{continue};
  let Some((number,path))=parse_debug_file(&raw)else{continue};
  if number!=port{continue}
  let url=format!("ws://127.0.0.1:{number}{path}");
  safe_ws(&url,port)?;
  if !endpoints.contains(&url){endpoints.push(url);}
 }
 if endpoints.len()!=1{return Err("chrome_browser_consent_identity_not_unique".into())}
 Ok(endpoints.remove(0))
}
pub(super) fn has_endpoint(port:u16)->bool{endpoint(port).is_ok()}

struct Broker{
 ws:WebSocket<TcpStream>,
 endpoint:String,
 counter:u64,
 sessions:HashMap<String,String>,
}
impl Broker{
 fn call(&mut self,method:&str,params:Value,session:Option<&str>)->Result<Value,String>{
  self.counter=self.counter.checked_add(1).ok_or("chrome_cdp_id_exhausted")?;
  let id=self.counter;
  let mut req=json!({"id":id,"method":method,"params":params});
  if let Some(s)=session{req["sessionId"]=json!(s);}
  self.ws.send(Message::Text(req.to_string().into())).map_err(|_|"chrome_ws_send_failed")?;
  for _ in 0..160{
   let msg=self.ws.read().map_err(|_|"chrome_ws_read_failed")?;
   if let Message::Text(txt)=msg{
    let response:Value=serde_json::from_str(&txt).map_err(|_|"chrome_ws_invalid_response")?;
    if response.get("id").and_then(Value::as_u64)!=Some(id){continue}
    if response.get("error").is_some(){return Err("chrome_cdp_operation_rejected".into())}
    return response.get("result").cloned().ok_or("chrome_cdp_result_missing".into())
   }
  }
  Err("chrome_cdp_response_not_received".into())
 }
 fn page_call(&mut self,tab:&str,method:&str,params:Value)->Result<Value,String>{
  if !valid_tab_token(tab){return Err("chrome_tab_id_invalid".into())}
  if !self.sessions.contains_key(tab){
   let listing=self.call("Target.getTargets",json!({}),None)?;
   let found=listing.get("targetInfos").and_then(Value::as_array).is_some_and(|all|all.iter().any(|t|{
    t.get("targetId").and_then(Value::as_str)==Some(tab)&&
    t.get("type").and_then(Value::as_str)==Some("page")&&
    t.get("url").and_then(Value::as_str).is_some_and(|url|url.starts_with("http://")||url.starts_with("https://"))
   }));
   if !found{return Err("chrome_tab_not_found_or_unsupported".into())}
   let attach=self.call("Target.attachToTarget",json!({"targetId":tab,"flatten":true}),None)?;
   let session=attach.get("sessionId").and_then(Value::as_str)
    .filter(|s|!s.is_empty()&&s.len()<160).ok_or("chrome_cdp_session_missing")?;
   self.sessions.insert(tab.to_owned(),session.to_owned());
  }
  let session=self.sessions.get(tab).cloned().ok_or("chrome_cdp_session_missing")?;
  self.call(method,params,Some(&session))
 }
}
static BROKER:OnceLock<Mutex<Option<Broker>>>=OnceLock::new();
fn state()->&'static Mutex<Option<Broker>>{BROKER.get_or_init(||Mutex::new(None))}
fn connect_browser(uri:&str,port:u16)->Result<Broker,String>{
 if safe_ws(uri,port)?!=uri{return Err("chrome_browser_endpoint_not_canonical".into())}
 let addr=SocketAddr::from((Ipv4Addr::LOCALHOST,port));
 let stream=TcpStream::connect_timeout(&addr,Duration::from_secs(2))
  .map_err(|_|"chrome_remote_debugging_port_not_available")?;
 stream.set_read_timeout(Some(Duration::from_secs(70))).map_err(|_|"chrome_socket_timeout_invalid")?;
 stream.set_write_timeout(Some(Duration::from_secs(6))).map_err(|_|"chrome_socket_timeout_invalid")?;
 // Chrome owns the user approval handshake. Do not retry or alter its consent.
 let (ws,_)=client(uri,stream).map_err(|e|match e{
  tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) if response.status().as_u16()==403=>
   "chrome_owner_approval_rejected_http403",
  tungstenite::HandshakeError::Failure(tungstenite::Error::Io(ref io))
   if matches!(io.kind(),std::io::ErrorKind::TimedOut|std::io::ErrorKind::WouldBlock)=>
   "chrome_owner_approval_timed_out",
  _=>"chrome_websocket_handshake_not_approved",
 })?;
 let mut broker=Broker{ws,endpoint:uri.to_owned(),counter:0,sessions:HashMap::new()};
 broker.ws.get_mut().set_read_timeout(Some(Duration::from_secs(8)))
  .map_err(|_|"chrome_socket_timeout_invalid")?;
 let reply=broker.call("Browser.getVersion",json!({}),None)?;
 if !reply.get("product").and_then(Value::as_str)
  .is_some_and(|s|s.starts_with("Chrome/")||s.starts_with("HeadlessChrome/")){
  return Err("chrome_browser_identity_unverified".into())
 }
 Ok(broker)
}
fn with_broker<F>(port:u16,f:F)->Result<Value,String>
where F:FnOnce(&mut Broker)->Result<Value,String>{
 let uri=endpoint(port)?;
 let mut locked=state().lock().map_err(|_|"chrome_browser_connection_lock_failed")?;
 // No second handshake may be started by a parallel tabs/read request.
 // Only explicit status starts one owner-approval worker.
 if locked.as_ref().is_none_or(|b|b.endpoint!=uri){
  return Err(if consent::is_pending_or_denied(&uri){
   "chrome_owner_approval_pending_or_not_granted".into()
  }else{
   "chrome_connect_status_required_for_owner_approval".into()
  })
 }
 let b=locked.as_mut().ok_or("chrome_broker_unavailable")?;
 let result=f(b);
 if result.as_ref().err().is_some_and(|e|
    e.starts_with("chrome_ws_")||e.starts_with("chrome_cdp_response_")){
  *locked=None;
  consent::mark_disconnected(&uri);
 }
 result
}
pub(super) fn browser_call(port:u16,method:&str,params:Value)->Result<Value,String>{
 with_broker(port,|b|b.call(method,params,None))
}
pub(super) fn page_call(port:u16,tab:&str,method:&str,params:Value)->Result<Value,String>{
 with_broker(port,|b|b.page_call(tab,method,params))
}
pub(super) fn version(port:u16)->Result<Value,String>{
 let identity=endpoint(port)?;
 let result=browser_call(port,"Browser.getVersion",json!({}))?;
 Ok(json!({"Browser":result.get("product"),
  "webSocketDebuggerUrl":identity,"approval_based":true,"http_discovery":false}))
}
fn pages_from_targets(v:&Value,port:u16)->Result<Value,String>{
 let infos=v.get("targetInfos").and_then(Value::as_array)
  .ok_or("chrome_target_list_invalid")?;
 let pages=infos.iter().filter_map(|t|{
  let id=t.get("targetId").and_then(Value::as_str)?;
  let url=t.get("url").and_then(Value::as_str)?;
  let typ=t.get("type").and_then(Value::as_str)?;
  if !valid_tab_token(id)||typ!="page"||!(url.starts_with("https://")||url.starts_with("http://")){return None}
  Some(json!({"id":id,"type":"page","title":t.get("title"),
   "url":url,"webSocketDebuggerUrl":format!("ws://127.0.0.1:{port}/devtools/page/{id}")}))
 }).take(60).collect::<Vec<_>>();
 Ok(Value::Array(pages))
}
pub(super) fn targets(port:u16)->Result<Value,String>{
 let response=browser_call(port,"Target.getTargets",json!({}))?;
 pages_from_targets(&response,port)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn filter_http_pages(){
  let input=json!({"targetInfos":[
   {"targetId":"ABCDEF1234567890","type":"page","url":"https://example.com","title":"Example"},
   {"targetId":"ABCDEF1234567891","type":"page","url":"chrome://settings","title":"Settings"},
   {"targetId":"ABCDEF1234567892","type":"service_worker","url":"https://example.com/x","title":"Worker"}]});
  let pages=pages_from_targets(&input,9222).unwrap();
  assert_eq!(pages.as_array().unwrap().len(),1);
  assert_eq!(pages[0]["id"],"ABCDEF1234567890");
 }
 #[test]fn reject_invalid_endpoint(){assert!(endpoint(0).is_err());}
}
