//! Daiki Remote 2 Personal — independent local HTTP control.
#![cfg(all(windows,feature="native-jobs-qa"))]
//! This Windows service does not connect to any MCP server or Cloudflare relay.
//! Tailscale Serve supplies tailnet-only HTTPS while this service listens solely
//! on 127.0.0.1. All actionable requests require a random 256-bit bearer token.
use crate::native_jobs;
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::{json,Value};
use std::{
 collections::BTreeMap,fs,io::{Read,Write},net::{TcpListener,TcpStream},
 path::Path,sync::atomic::{AtomicBool,AtomicU64,Ordering},thread,
 time::Duration
};
const ADDR:&str="127.0.0.1:48884";
const KEY_FILE:&str=r"C:\ProgramData\DaikiRemote2\personal-operator-key.txt";
const UI_HTML:&str=include_str!("../../../../personal-relay/index.html");
const UI_JS:&str=include_str!("../../../../personal-relay/app.js");
const MAX_BODY:usize=32_768;
const MAX_HEADER:usize=8_192;
const MAX_RESULT:usize=120_000;
static COUNTER:AtomicU64=AtomicU64::new(1);
struct Request{method:String,path:String,headers:BTreeMap<String,String>,body:Vec<u8>}
fn key()->Result<String,String>{
 let secret=fs::read_to_string(KEY_FILE).map_err(|_|"operator_key_missing")?;
 let s=secret.trim();
 if s.len()!=64||!s.bytes().all(|b|b.is_ascii_hexdigit()){return Err("operator_key_invalid".into())}
 Ok(s.to_owned())
}
fn auth(header:Option<&String>,secret:&str)->bool{
 let Some(s)=header.and_then(|h|h.strip_prefix("Bearer "))else{return false};
 if s.len()!=secret.len(){return false}
 let mut n=0u8;
 for (a,b) in s.bytes().zip(secret.bytes()){n|=a^b}
 n==0
}
fn find_header_end(data:&[u8])->Option<usize>{
 data.windows(4).position(|x|x==b"\r\n\r\n").map(|n|n+4)
}
fn read_request(stream:&mut TcpStream)->Result<Request,String>{
 stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|_|"socket_timeout_failed")?;
 stream.set_write_timeout(Some(Duration::from_secs(8))).map_err(|_|"socket_timeout_failed")?;
 let mut data=Vec::with_capacity(2048);
 let mut chunk=[0u8;4096];
 let end=loop{
  if let Some(end)=find_header_end(&data){break end}
  if data.len()>MAX_HEADER{return Err("headers_too_large".into())}
  let size=stream.read(&mut chunk).map_err(|_|"request_read_failed")?;
  if size==0{return Err("request_incomplete".into())}
  data.extend_from_slice(&chunk[..size]);
  if data.len()>MAX_HEADER+MAX_BODY{return Err("request_too_large".into())}
 };
 if end>MAX_HEADER{return Err("headers_too_large".into())}
 let text=std::str::from_utf8(&data[..end]).map_err(|_|"headers_invalid_utf8")?;
 let mut lines=text.split("\r\n");
 let first=lines.next().ok_or("missing_request_line")?;
 let parts=first.split(' ').collect::<Vec<_>>();
 if parts.len()!=3||parts[2]!="HTTP/1.1"||!matches!(parts[0],"GET"|"POST"){
  return Err("request_method_invalid".into())
 }
 let method=parts[0].to_owned();
 let path=parts[1].to_owned();
 if path.len()>128||!path.starts_with('/')||path.contains("..")||path.contains('%'){
  return Err("request_path_invalid".into())
 }
 let mut headers=BTreeMap::new();
 for line in lines{
  if line.is_empty(){continue}
  let (name,value)=line.split_once(':').ok_or("header_invalid")?;
  let name=name.trim().to_ascii_lowercase();
  if name.is_empty()||!name.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'){
   return Err("header_name_invalid".into())
  }
  if headers.insert(name,value.trim().to_owned()).is_some(){return Err("duplicate_header".into())}
 }
 if headers.contains_key("transfer-encoding"){return Err("transfer_encoding_denied".into())}
 let len=match headers.get("content-length"){
  Some(v)=>v.parse::<usize>().map_err(|_|"invalid_length")?,
  None=>0
 };
 if len>MAX_BODY{return Err("body_too_large".into())}
 if method=="POST"&&(!headers.contains_key("content-length")||
    !headers.get("content-type").is_some_and(|s|s.starts_with("application/json"))){
   return Err("invalid_post_headers".into())
 }
 if method=="GET"&&len!=0{return Err("get_body_denied".into())}
 let mut body=data[end..].to_vec();
 if body.len()>len{return Err("http_pipelining_denied".into())}
 while body.len()<len{
  let n=stream.read(&mut chunk).map_err(|_|"body_read_failed")?;
  if n==0||body.len()+n>len{return Err("body_size_mismatch".into())}
  body.extend_from_slice(&chunk[..n]);
 }
 Ok(Request{method,path,headers,body})
}
fn origin_allowed(req:&Request)->bool{
 let h=req.headers.get("host").map(String::as_str).unwrap_or("");
 const ALLOWED_HOSTS:[&str;2]=[
  "127.0.0.1:48884","localhost:48884"
 ];
 if !ALLOWED_HOSTS.iter().any(|v|h.eq_ignore_ascii_case(v)){return false}
 let Some(origin)=req.headers.get("origin")else{return true};
 const ALLOWED_ORIGINS:[&str;2]=[
  "http://127.0.0.1:48884","http://localhost:48884"
 ];
 ALLOWED_ORIGINS.iter().any(|v|origin.eq_ignore_ascii_case(v))
}
fn write_response(stream:&mut TcpStream,code:u16,mime:&str,body:&[u8]){
 let reason=match code{200=>"OK",400=>"Bad Request",401=>"Unauthorized",403=>"Forbidden",
 404=>"Not Found",405=>"Method Not Allowed",413=>"Payload Too Large",
 429=>"Too Many Requests",500=>"Internal Server Error",_=>"Error"};
 let mut header=format!(
  "HTTP/1.1 {code} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n",
  body.len()
 );
 if mime.starts_with("text/html"){
  header.push_str("Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'\r\n");
 }
 header.push_str("\r\n");
 let _=stream.write_all(header.as_bytes());
 let _=stream.write_all(body);
 let _=stream.flush();
}
fn response_json(stream:&mut TcpStream,status:u16,value:Value){
 let mut data=value.to_string().into_bytes();
 if data.len()>MAX_RESULT{data=json!({"ok":false,"error":"result_too_large"}).to_string().into_bytes();}
 write_response(stream,status,"application/json; charset=utf-8",&data)
}
fn permitted(operation:&str)->bool{
 matches!(operation,
  "get_system_metrics"|"get_services"|"list_processes"|"list_directory"|
  "get_file_info"|"get_disk_usage"|"read_file"|"get_active_jobs"|
  "list_sessions"|"get_job_status"|"read_process_output"|"start_process"|
  "start_interactive_process"|"interact_with_process"|"write_file"|
  "edit_block"|"create_directory"|"move_file"|"copy_file"|"delete_file"|
  "desktop_action"|"get_recent_tool_calls"|"get_usage_stats"|"start_search"|
  "get_more_search_results"|"list_searches"|"stop_search")
}
fn command(value:Value,manager:&mut native_jobs::Manager,cfg:&AgentConfig,guard:&AllowedRoots)->Value{
 let Some(object)=value.as_object()else{return json!({"ok":false,"error":"invalid_request"})};
 if object.len()!=2{return json!({"ok":false,"error":"invalid_fields"})}
 let Some(op)=object.get("operation").and_then(Value::as_str)else{return json!({"ok":false,"error":"missing_operation"})};
 let Some(args)=object.get("arguments").and_then(Value::as_object)else{return json!({"ok":false,"error":"invalid_arguments"})};
 if !permitted(op){return json!({"ok":false,"error":"operation_not_allowed"})}
 if op=="desktop_action"{
  let allowed=["status","monitors","windows","snapshot","stop","claim","pointer",
   "virtual_click","virtual_right_click","virtual_double_click","virtual_drag",
   "virtual_window_drag","virtual_hold","virtual_wheel","type_text","scroll",
   "press","uia_inspect","uia_control","blender_control","resolve_control"];
  if !args.get("op").and_then(Value::as_str).is_some_and(|s|allowed.contains(&s)){
   return json!({"ok":false,"error":"desktop_action_denied"})
  }
 }
 let id=format!("personal{}",COUNTER.fetch_add(1,Ordering::Relaxed));
 let invocation=json!({"kind":"invoke","request_id":id,"operation":op,"arguments":args});
 match native_jobs::handle_production(manager,cfg,guard,invocation.to_string().as_bytes()){
  Ok(Some(wire))=>match serde_json::from_slice::<Value>(&wire){
   Ok(reply)=>{
    let out=reply.get("result").cloned().unwrap_or(Value::Null);
    let error=reply.get("error").cloned().unwrap_or(Value::Null);
    json!({"ok":error.is_null(),"operation":op,"output":out,"error":error})
   },
   Err(_)=>json!({"ok":false,"error":"result_invalid"})
  },
  Ok(None)=>json!({"ok":false,"error":"result_absent"}),
  Err(_)=>json!({"ok":false,"error":"dispatch_error"})
 }
}
fn handle(stream:&mut TcpStream,secret:&str,manager:&mut native_jobs::Manager,cfg:&AgentConfig,guard:&AllowedRoots){
 let req=match read_request(stream){
  Ok(req)=>req,
  Err(_)=>{response_json(stream,400,json!({"ok":false,"error":"bad_request"}));return}
 };
 if !origin_allowed(&req){
  response_json(stream,403,json!({"ok":false,"error":"origin_denied"}));return
 }
 if req.method=="GET"&&req.path=="/health"{
  response_json(stream,200,json!({"ok":true,"engine":"DaikiRemote2Personal","mcp_required":false}));
  return
 }
 if req.method=="GET"&&req.path=="/"{
  write_response(stream,200,"text/html; charset=utf-8",UI_HTML.as_bytes());return
 }
 if req.method=="GET"&&req.path=="/app.js"{
  write_response(stream,200,"application/javascript; charset=utf-8",UI_JS.as_bytes());return
 }
 if !auth(req.headers.get("authorization"),secret){
  response_json(stream,401,json!({"ok":false,"error":"unauthorized"}));return
 }
 if req.method=="GET"&&req.path=="/api/status"{
  response_json(stream,200,json!({"ok":true,"engine":"RustNativePersonal","mcp_required":false,
    "connected":true,"service_pid":std::process::id(),"desktop_control_requires_local_consent":true}));
  return
 }
 if req.method=="POST"&&req.path=="/api/command"{
  if req.headers.get("x-daiki-command").map(String::as_str)!=Some("1"){
   response_json(stream,403,json!({"ok":false,"error":"command_header_required"}));return
  }
  match serde_json::from_slice::<Value>(&req.body){
   Ok(value)=>response_json(stream,200,command(value,manager,cfg,guard)),
   Err(_)=>response_json(stream,400,json!({"ok":false,"error":"invalid_json"}))
  }
  return
 }
 response_json(stream,404,json!({"ok":false,"error":"not_found"}));
}
pub(crate) fn service_worker(config_file:&str,stop:&AtomicBool)->Result<(),String>{
 let cfg=AgentConfig::load(Path::new(config_file))?;
 let guard=AllowedRoots::from_config_native_preview(&cfg)?;
 guard.check_configured_job_root(&cfg.job_root)?;
 let mut manager=native_jobs::manager_for_service(&cfg,&guard)?;
 let secret=key()?;
 let listener=TcpListener::bind(ADDR).map_err(|_|"personal_port_unavailable")?;
 listener.set_nonblocking(true).map_err(|_|"personal_socket_nonblocking")?;
 while !stop.load(Ordering::Acquire){
  match listener.accept(){
   Ok((mut stream,peer))=>{
    if peer.ip().is_loopback(){handle(&mut stream,&secret,&mut manager,&cfg,&guard)}
   },
   Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(100)),
   Err(_)=>thread::sleep(Duration::from_millis(250))
  }
 }
 Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn header_detection(){assert_eq!(find_header_end(b"GET / HTTP/1.1\r\n\r\n"),Some(18));}
 #[test]fn authorization_denies_invalid(){assert!(!auth(None,&"a".repeat(64)));assert!(!auth(Some(&"Bearer b".to_string()),&"a".repeat(64)));}
 #[test]fn exact_op_allowlist(){assert!(permitted("read_file"));assert!(!permitted("shutdown"));assert!(!permitted("set_config_value"));}
}
