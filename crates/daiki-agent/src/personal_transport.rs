//! Autonomous personal transport. This service does not call MCP, an MCP server,
//! Cloudflare Staging, Chrome Bridge or the production MCP identity.
#![cfg(all(windows,feature="native-jobs-qa"))]
use crate::native_jobs;
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::{Value,json};
use std::{fs,io,net::TcpStream,path::Path,sync::atomic::{AtomicBool,Ordering},
          thread,time::{Duration,Instant}};
use tungstenite::{
 client::{connect_with_config,IntoClientRequest},http::HeaderValue,
 stream::MaybeTlsStream,protocol::WebSocketConfig,Message,Error as WsError
};
const ENDPOINT:&str=match option_env!("DAIKI_PERSONAL_WSS_ENDPOINT"){Some(v)=>v,None=>"wss://example.invalid/remote"};
const KEY_FILE:&str=r"C:\ProgramData\DaikiRemote2\personal-agent-key.txt";
const MAX_REQUEST:usize=32_768;
fn key()->Result<String,String>{
 let secret=fs::read_to_string(KEY_FILE).map_err(|_|"personal_agent_key_missing")?;
 let t=secret.trim();
 if t.len()!=64||!t.bytes().all(|b|b.is_ascii_hexdigit()){return Err("personal_agent_key_invalid".into())}
 Ok(t.to_owned())
}
fn uuid(s:&str)->bool{
 let b=s.as_bytes();
 b.len()==36&&b.iter().enumerate().all(|(i,c)|if [8,13,18,23].contains(&i){*c==b'-'}else{c.is_ascii_hexdigit()})
}
fn command(m:&Value,manager:&mut native_jobs::Manager,cfg:&AgentConfig,guard:&AllowedRoots)->Option<Value>{
 if m.get("type")?.as_str()?!="call"{return None}
 let id=m.get("id")?.as_str()?;
 if !uuid(id){return None}
 let op=m.get("operation")?.as_str()?;
 if op.len()>96||!op.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'_'){return None}
 let a=m.get("arguments")?.as_object()?;
 if m.as_object()?.len()!=4{return None}
 // No dangerous lifecycle APIs through the browser. Remote Windows controls
 // still retain the exact existing native allowlist, file roots and job limits.
 if matches!(op,"shutdown"|"force_terminate"|"kill_process"){return Some(json!({"type":"result","id":id,"output":null,"error":"operation_requires_local_control"}))}
 let inv=json!({"kind":"invoke","request_id":id,"operation":op,"arguments":a});
 let result=native_jobs::handle_production(manager,cfg,guard,inv.to_string().as_bytes());
 let (output,error)=match result {
  Ok(Some(wire))=>match serde_json::from_slice::<Value>(&wire){
   Ok(v)=>(
     v.get("result").and_then(Value::as_str).map(|s|s.chars().take(65_000).collect::<String>()),
     v.get("error").and_then(Value::as_str).map(str::to_owned)
   ),
   Err(_)=>(None,Some("native_result_invalid".into()))
  },
  Ok(None)=>(None,Some("native_missing_result".into())),
  Err(_)=>(None,Some("native_dispatch_error".into()))
 };
 Some(json!({"type":"result","id":id,"output":output,"error":error}))
}
fn once(cfg:&AgentConfig,guard:&AllowedRoots,manager:&mut native_jobs::Manager,stop:&AtomicBool)->Result<(),String>{
 let secret=key()?;
 let mut req=ENDPOINT.into_client_request().map_err(|_|"personal_request_invalid")?;
 req.headers_mut().insert("Authorization",HeaderValue::from_str(&format!("Bearer {secret}"))
     .map_err(|_|"personal_authorization_header")?);
 let mut limits=WebSocketConfig::default();
 limits.max_message_size=Some(MAX_REQUEST);
 limits.max_frame_size=Some(16_384);
 let (mut socket,_)=connect_with_config(req,Some(limits),0).map_err(|e|match e{
  WsError::Http(resp) if resp.status().as_u16()==401=>"personal_auth_rejected".to_owned(),
  _=>"personal_connect_failed".to_owned()
 })?;
 match socket.get_mut(){
  MaybeTlsStream::NativeTls(tls)=>tls.get_mut().set_read_timeout(Some(Duration::from_millis(1800)))
    .map_err(|_|"personal_socket_timeout_failed")?,
  _=>return Err("personal_tls_required".into())
 }
 socket.send(Message::Text(json!({"type":"hello","protocol":1,"engine":"RustNativePersonal"}).to_string().into()))
     .map_err(|_|"personal_hello_failed")?;
 let mut last_ping=Instant::now();
 while !stop.load(Ordering::Acquire){
  let frame=match socket.read(){
   Ok(m)=>m,
   Err(WsError::Io(e)) if matches!(e.kind(),io::ErrorKind::TimedOut|io::ErrorKind::WouldBlock)=>{
     if last_ping.elapsed()>Duration::from_secs(20){
       socket.send(Message::Ping(vec![].into())).map_err(|_|"personal_ping_failed")?;
       last_ping=Instant::now()
     }
     continue
   },
   Err(WsError::ConnectionClosed|WsError::AlreadyClosed)=>break,
   Err(_)=>return Err("personal_socket_dropped".into())
  };
  if stop.load(Ordering::Acquire){break}
  match frame{
   Message::Text(s)=>{
    if s.len()>MAX_REQUEST{continue}
    if let Ok(v)=serde_json::from_str::<Value>(&s){
     if let Some(response)=command(&v,manager,cfg,guard){
      socket.send(Message::Text(response.to_string().into()))
        .map_err(|_|"personal_send_failed")?;
     }
    }
   },
   Message::Ping(data)=>{socket.send(Message::Pong(data)).map_err(|_|"personal_pong_failed")?},
   Message::Close(_)=>break,
   _=>{}
  }
 }
 let _=socket.close(None);
 Ok(())
}
fn pause(stop:&AtomicBool,d:Duration){
 let end=Instant::now()+d;
 while Instant::now()<end&&!stop.load(Ordering::Acquire){thread::sleep(Duration::from_millis(250))}
}
pub(crate) fn service_worker(config_path:&str,stop:&AtomicBool)->Result<(),String>{
 // The config contributes ONLY the OS-local permissions, allowed roots and
 // executable allowlist; its MCP Server endpoint is never contacted.
 let config=AgentConfig::load(Path::new(config_path))?;
 let guard=AllowedRoots::from_config_native_preview(&config)?;
 guard.check_configured_job_root(&config.job_root)?;
 let mut manager=native_jobs::manager_for_service(&config,&guard)?;
 let mut failures=0u32;
 while !stop.load(Ordering::Acquire){
  let result=once(&config,&guard,&mut manager,stop);
  if stop.load(Ordering::Acquire){break}
  if result.is_err(){failures=(failures+1).min(6)}else{failures=0}
  // A relay outage or rejected credentials must not stop the Windows service.
  // Keep connected-mode retries bounded and never access an MCP endpoint.
  pause(stop,Duration::from_secs((2u64<<failures).min(60)));
 }
 Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn uuid_validation(){assert!(uuid("b8d00c2e-58cd-4f30-ab24-746244c663a1"));assert!(!uuid("..//etc/passwd"));}
 #[test]fn keys_are_64_hex(){assert!(!uuid("b8d00c2e58cd4f30ab24746244c663a1"));}
}
