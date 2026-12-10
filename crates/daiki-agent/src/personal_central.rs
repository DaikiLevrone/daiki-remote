//! Daiki Remote 2 Portable — outbound-only cloud-hub connection for any paired Windows PC.
//!
//! No MCP servers, no Chrome extension requirement, no Tailscale dependency,
//! no listener or inbound firewall port. Each machine uses an owner-approved
//! credential and the same centralized registry as PC Daiki Control.
//! TLS uses native Windows roots and validates the hub certificate.
#![cfg(all(windows,feature="native-jobs-qa"))]
use crate::native_jobs;
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::{json,Value};
use native_tls::TlsConnector;
use std::{
 fs,io::{Read,Write},net::{TcpStream,ToSocketAddrs},path::Path,
 sync::atomic::{AtomicBool,Ordering},thread,time::{Duration,Instant}
};
use url::Url;

const MAX_HTTP:usize=145_000;
const MAX_PAYLOAD:usize=65_536;
/// Version embedded at build time. This is the signed release installed on a PC.
/// Never report a historic constant in central device heartbeats.
const AGENT_RELEASE: &str = match option_env!("DAIKI_RELEASE_VERSION") {
 Some(v) => v,
 None => env!("CARGO_PKG_VERSION"),
};

struct Settings {
 hub:Url,
 device_id:String,
 token_path:String,
 config_path:String,
}

fn settings(path:&str)->Result<Settings,String>{
 let text=fs::read_to_string(path).map_err(|_|"portable_settings_missing")?;
 let root:Value=serde_json::from_str(&text).map_err(|_|"portable_settings_invalid")?;
 let obj=root.as_object().ok_or("portable_settings_object_required")?;
 let h=obj.get("HubUrl").and_then(Value::as_str).ok_or("hub_url_missing")?;
 let hub=Url::parse(h).map_err(|_|"hub_url_invalid")?;
 if hub.scheme()!="https"||hub.host_str().is_none()||!hub.username().is_empty()||
  hub.password().is_some()||hub.query().is_some()||hub.fragment().is_some()||
  !["","/"].contains(&hub.path()) {
  return Err("hub_must_be_https_origin".into())
 }
 let device_id=obj.get("DeviceId").and_then(Value::as_str).ok_or("device_id_missing")?;
 if !device_id.starts_with("daiki2-")||device_id.len()>50||
    !device_id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){
  return Err("device_id_invalid".into())
 }
 let token_path=obj.get("TokenFile").and_then(Value::as_str).ok_or("token_file_missing")?;
 let config_path=obj.get("NativeConfig").and_then(Value::as_str).ok_or("native_config_missing")?;
 if !Path::new(token_path).is_absolute()||!Path::new(config_path).is_absolute(){
  return Err("portable_absolute_paths_required".into())
 }
 Ok(Settings{hub,device_id:device_id.to_owned(),token_path:token_path.to_owned(),config_path:config_path.to_owned()})
}
fn token(path:&str)->Result<String,String>{
 let secret=fs::read_to_string(path).map_err(|_|"device_token_missing")?;
 let s=secret.trim();
 if !(40..=96).contains(&s.len())||!s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'){
  return Err("device_token_invalid".into())
 }
 Ok(s.to_owned())
}
fn header_end(data:&[u8])->Option<usize>{
 data.windows(4).position(|w|w==b"\r\n\r\n").map(|i|i+4)
}
fn decode_chunked(data:&[u8])->Result<Vec<u8>,String>{
 let mut at=0usize;
 let mut out=Vec::new();
 loop{
  let size_end=data[at..].windows(2).position(|w|w==b"\r\n")
   .ok_or("chunk_size_missing")?+at;
  if size_end-at>32{return Err("chunk_size_too_long".into())}
  let raw=std::str::from_utf8(&data[at..size_end]).map_err(|_|"chunk_size_utf8")?;
  let hex=raw.split(';').next().ok_or("chunk_size_invalid")?.trim();
  let n=usize::from_str_radix(hex,16).map_err(|_|"chunk_size_invalid")?;
  at=size_end+2;
  if n==0{break}
  if n>MAX_HTTP||at+n+2>data.len()||out.len()+n>MAX_HTTP{
   return Err("chunk_exceeds_limit".into())
  }
  out.extend_from_slice(&data[at..at+n]);at+=n;
  if &data[at..at+2]!=b"\r\n"{return Err("chunk_terminator_invalid".into())}
  at+=2;
 }
 Ok(out)
}
fn read_response(data:&[u8])->Result<Value,String>{
 let end=header_end(data).ok_or("http_headers_incomplete")?;
 if end>16_384{return Err("http_headers_too_large".into())}
 let head=std::str::from_utf8(&data[..end]).map_err(|_|"http_header_utf8")?;
 let first=head.split("\r\n").next().ok_or("http_status_missing")?;
 let words=first.split_whitespace().collect::<Vec<_>>();
 if words.len()<2||!words[0].starts_with("HTTP/1."){return Err("http_protocol_invalid".into())}
 let code=words[1].parse::<u16>().map_err(|_|"http_status_invalid")?;
 if code!=200{return Err(format!("hub_http_{code}"))}
 let chunked=head.lines().any(|s|s.to_ascii_lowercase().starts_with("transfer-encoding:")&&
                                  s.to_ascii_lowercase().contains("chunked"));
 let payload=if chunked{decode_chunked(&data[end..])?}else{
  let len=head.lines().find_map(|s|s.to_ascii_lowercase().strip_prefix("content-length:")?
   .trim().parse::<usize>().ok()).unwrap_or(data.len()-end);
  if len>MAX_HTTP||data.len()-end<len{return Err("http_body_invalid".into())}
  data[end..end+len].to_vec()
 };
 if payload.len()>MAX_HTTP{return Err("hub_response_too_big".into())}
 serde_json::from_slice(&payload).map_err(|_|"hub_invalid_json".into())
}
fn request(settings:&Settings,token:&str,route:&str,payload:&Value)->Result<Value,String>{
 if !route.starts_with("/api/daiki2/agent/"){return Err("hub_route_rejected".into())}
 let host=settings.hub.host_str().ok_or("hub_host_invalid")?;
 let port=settings.hub.port_or_known_default().ok_or("hub_port_invalid")?;
 let body=serde_json::to_string(payload).map_err(|_|"hub_json_failed")?;
 if body.len()>8192{return Err("hub_payload_too_large".into())}
 let mut addrs=(host,port).to_socket_addrs().map_err(|_|"hub_dns_failed")?;
 let addr=addrs.next().ok_or("hub_no_address")?;
 let raw=TcpStream::connect_timeout(&addr,Duration::from_secs(8)).map_err(|_|"hub_connect_failed")?;
 raw.set_read_timeout(Some(Duration::from_secs(12))).map_err(|_|"hub_io_timeout")?;
 raw.set_write_timeout(Some(Duration::from_secs(12))).map_err(|_|"hub_io_timeout")?;
 let connector=TlsConnector::new().map_err(|_|"native_tls_unavailable")?;
 let mut socket=connector.connect(host,raw).map_err(|_|"hub_certificate_or_tls_failed")?;
 let h=if port==443{host.to_owned()}else{format!("{host}:{port}")};
 let head=format!(
  "POST {route} HTTP/1.1\r\nHost: {h}\r\nContent-Type: application/json\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nAuthorization: Daiki2 {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
  body.len()
 );
 socket.write_all(head.as_bytes()).map_err(|_|"hub_request_failed")?;
 socket.write_all(body.as_bytes()).map_err(|_|"hub_request_failed")?;
 socket.flush().map_err(|_|"hub_request_failed")?;
 let mut buf=Vec::new();let mut chunk=[0u8;8192];
 loop{
  match socket.read(&mut chunk){
   Ok(0)=>break,
   Ok(n)=>{
    if buf.len()+n>MAX_HTTP+16_384{return Err("hub_response_exceeds_limit".into())}
    buf.extend_from_slice(&chunk[..n])
   },
   Err(_)=>return Err("hub_read_timeout".into())
  }
 }
 read_response(&buf)
}
fn allowed_operation(op:&str)->bool{
 matches!(op,"get_system_metrics"|"get_services"|"list_processes"|
  "get_disk_usage"|"list_directory"|"get_file_info"|"read_file"|
  "read_multiple_files"|"get_policy"|
  "get_active_jobs"|"get_job_status"|"read_process_output"|
  "start_process"|"start_interactive_process"|"interact_with_process"|
  "write_file"|"edit_block"|"create_directory"|"move_file"|
  "copy_file"|"delete_file"|"desktop_action"|"chrome_native_action"|
  "chrome_native_probe"|
  "start_search"|"list_searches"|"get_more_search_results"|"stop_search"|
  "get_recent_tool_calls"|"get_usage_stats"|"list_remote_tool_calls"|
  "get_tool_result"|"list_sessions")
}
fn valid_probe_arguments(args:&serde_json::Map<String,Value>)->bool{
 args.len()==1&&args.get("op").and_then(Value::as_str)==Some("status")
}
fn perform(job:&Value,manager:&mut native_jobs::Manager,cfg:&AgentConfig,guard:&AllowedRoots)->(Option<String>,Option<String>){
 let Some(op)=job.get("operation").and_then(Value::as_str)else{
  return (None,Some("operation_missing".into()))
 };
 if !allowed_operation(op){return (None,Some("operation_denied".into()))}
 let Some(args)=job.get("arguments").and_then(Value::as_object)else{
  return (None,Some("arguments_invalid".into()))
 };
 // Chrome CDP runs directly in the Rust Windows agent, independent
 // of Chrome Bridge extensions, other MCPs or legacy executors.
 if op=="chrome_native_action"||op=="chrome_native_probe"{
  // Independent TO-BE consent probe. Its only allowable request is
  // explicit status; never issue Target.getTargets or mutate browser state.
  if op=="chrome_native_probe"&&!valid_probe_arguments(args){
   return (None,Some("chrome_native_probe_status_only".into()))
  }
  return match crate::native_chrome::dispatch(&Value::Object(args.clone()),crate::native_chrome::owner_port()){
   Ok(v)=>(Some(v.to_string()),None),
   Err(e)=>(None,Some(e.chars().take(230).collect()))
  }
 }
 // Desktop operations are validated by desktop_action::dispatch.
 // The local desktop watchdog, visible indicator, and consent gate remain mandatory.
 // Do not reject every action before the local controller can check its consent.
 let job_id=job.get("id").and_then(Value::as_str).unwrap_or("");
 if job_id.len()!=36||!job_id.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-'){
  return (None,Some("job_id_invalid".into()))
 }
 let invocation=json!({"kind":"invoke","request_id":job_id,
                       "operation":op,"arguments":args});
 let result=native_jobs::handle_production(manager,cfg,guard,invocation.to_string().as_bytes());
 match result{
  Ok(Some(bytes))=>match serde_json::from_slice::<Value>(&bytes){
   Ok(v)=>{
    let output=v.get("result").and_then(Value::as_str)
     .map(|s|s.chars().take(MAX_PAYLOAD-500).collect());
    let error=v.get("error").and_then(Value::as_str).map(|s|s.chars().take(250).collect());
    (output,error)
   },
   Err(_)=>(None,Some("native_result_invalid".into()))
  },
  _=>(None,Some("native_dispatch_failed".into()))
 }
}
fn pause(stop:&AtomicBool,delay:Duration){
 let until=Instant::now()+delay;
 while !stop.load(Ordering::Acquire)&&Instant::now()<until{
  thread::sleep(Duration::from_millis(250))
 }
}
pub(crate) fn service_worker(path:&str,stop:&AtomicBool)->Result<(),String>{
 let setup=settings(path)?;
 let native=AgentConfig::load(Path::new(&setup.config_path))?;
 if native.device_id!=setup.device_id{return Err("portable_identity_mismatch".into())}
 let guard=AllowedRoots::from_config_native_preview(&native)?;
 guard.check_configured_job_root(&native.job_root)?;
 let mut manager=native_jobs::manager_for_service(&native,&guard)?;
 let mut failures=0u32;
 while !stop.load(Ordering::Acquire){
  let t=match token(&setup.token_path){Ok(v)=>v,Err(_)=>{
   pause(stop,Duration::from_secs(5));continue
  }};
  let beat=request(&setup,&t,"/api/daiki2/agent/heartbeat",
                   &json!({"version":AGENT_RELEASE}));
  if beat.as_ref().ok().and_then(|v|v.get("ok")).and_then(Value::as_bool)!=Some(true){
   failures=(failures+1).min(5);
   pause(stop,Duration::from_secs((2u64<<failures).min(60)));
   continue
  }
  failures=0;
  for _ in 0..10 {
   if stop.load(Ordering::Acquire){break}
   let answer=request(&setup,&t,"/api/daiki2/agent/poll",&json!({}));
   match answer {
    Ok(v)=>{
     if v.get("ok").and_then(Value::as_bool)!=Some(true){break}
     if let Some(job)=v.get("job").filter(|v|!v.is_null()){
      let job_id=job.get("id").and_then(Value::as_str).unwrap_or("");
      let (output,error)=perform(job,&mut manager,&native,&guard);
      let r=request(&setup,&t,"/api/daiki2/agent/result",
        &json!({"job_id":job_id,"output":output,"error":error}));
      if r.is_err(){break}
     }
    },
    Err(_)=>break
   }
   pause(stop,Duration::from_secs(2))
  }
 }
 Ok(())
}
/// A nonpersistent, explicitly invoked canary for validating the real native
/// HTTPS path. It does not install/start a service or use an MCP route.
pub(crate) fn probe_once(path:&str,execute_one:bool)->Result<(),String>{
 let setup=settings(path)?;
 let native=AgentConfig::load(Path::new(&setup.config_path))?;
 if native.device_id!=setup.device_id{return Err("portable_identity_mismatch".into())}
 let guard=AllowedRoots::from_config_native_preview(&native)?;
 guard.check_configured_job_root(&native.job_root)?;
 let credential=token(&setup.token_path)?;
 let beat=request(&setup,&credential,"/api/daiki2/agent/heartbeat",
   &json!({"version":AGENT_RELEASE}))?;
 if beat.get("ok").and_then(Value::as_bool)!=Some(true){
  return Err("hub_heartbeat_rejected".into())
 }
 if !execute_one{
  println!("{}",json!({"ok":true,"transport":"native_https_no_mcp",
      "device_id":setup.device_id,"mode":"heartbeat_only"}));
  return Ok(())
 }
 let polled=request(&setup,&credential,"/api/daiki2/agent/poll",&json!({}))?;
 if polled.get("ok").and_then(Value::as_bool)!=Some(true){
  return Err("hub_poll_rejected".into())
 }
 let Some(job)=polled.get("job").filter(|v|!v.is_null())else{
  println!("{}",json!({"ok":true,"transport":"native_https_no_mcp",
      "device_id":setup.device_id,"mode":"no_pending_jobs"}));
  return Ok(())
 };
 let id=job.get("id").and_then(Value::as_str).ok_or("job_id_missing")?;
 let op=job.get("operation").and_then(Value::as_str).unwrap_or("");
 // One-shot probes may only execute nonmutating operations. No mouse,
 // keyboard, service, process launches, file writes or Browser changes.
 let safe=matches!(op,"get_system_metrics"|"get_services"|"list_processes"|
   "get_disk_usage"|"list_directory"|"get_file_info"|"read_file"|
   "read_multiple_files"|"get_policy"|
   "get_active_jobs"|"get_job_status"|"read_process_output");
 let (output,error)=if safe{
  let mut manager=native_jobs::manager_for_service(&native,&guard)?;
  perform(job,&mut manager,&native,&guard)
 }else{(None,Some("one_shot_requires_read_only_job".into()))};
 let receipt=request(&setup,&credential,"/api/daiki2/agent/result",
  &json!({"job_id":id,"output":output,"error":error}))?;
 if receipt.get("ok").and_then(Value::as_bool)!=Some(true){
  return Err("hub_receipt_rejected".into())
 }
 println!("{}",json!({"ok":true,"transport":"native_https_no_mcp",
    "mode":"one_read_only_job","device_id":setup.device_id,
    "job_id":id,"operation":op,"job_error":error}));
 Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn release_heartbeat_not_hardcoded(){
  assert!(!AGENT_RELEASE.is_empty());
  assert!(AGENT_RELEASE.len()<=60);
  assert!(!AGENT_RELEASE.contains(" "));
 }

 #[test]fn http_content_length(){let v=read_response(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}").unwrap();assert_eq!(v["ok"],true);}
 #[test]fn http_chunked(){let v=read_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nB\r\n{\"ok\":true}\r\n0\r\n\r\n").unwrap();assert_eq!(v["ok"],true);}
 #[test]fn deny_redirect(){assert!(read_response(b"HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n").is_err());}
 #[test]fn only_allowed(){assert!(allowed_operation("get_system_metrics"));assert!(!allowed_operation("shutdown"));}
 #[test]fn r41_owner_consent_probe_is_allowlisted_without_tab_mutations(){
  assert!(allowed_operation("chrome_native_probe"));
  assert!(valid_probe_arguments(json!({"op":"status"}).as_object().unwrap()));
  for denied in [json!({"op":"tabs"}),json!({"op":"create_tab","url":"https://example.test"}),json!({})]{
   assert!(!valid_probe_arguments(denied.as_object().unwrap()));
  }
  for op in ["chrome_pair","desktop_authorize","shutdown"] {
   assert!(!allowed_operation(op),"unexpectedly enabled {op}");
  }
 }
 #[test]fn r40_safe_batch_and_policy_are_readonly_and_allowlisted(){
  assert!(allowed_operation("read_multiple_files"));
  assert!(allowed_operation("get_policy"));
  for op in ["get_config","set_config_value","kill_process","write_pdf","chrome_pair","shutdown"]{
   assert!(!allowed_operation(op),"{op} unexpectedly enabled");
  }
 }
 #[test]fn r37_search_and_audit_allowlist(){
  for op in ["start_search","list_searches","get_more_search_results","stop_search",
   "get_recent_tool_calls","get_usage_stats","list_remote_tool_calls",
   "get_tool_result","list_sessions"]{assert!(allowed_operation(op),"not allowed: {op}");}
  for op in ["shutdown","force_terminate","kill_process","set_config_value",
   "chrome_pair","desktop_authorize","write_pdf"]{assert!(!allowed_operation(op),"unexpected: {op}");}
 }
}
