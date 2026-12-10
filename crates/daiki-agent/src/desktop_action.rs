//! Fixed-destination owner desktop bridge; no shell, no activation, no physical fallback.
use serde_json::{json,Value};
use std::{fs::File,io::{Read,Write},net::{SocketAddr,TcpStream},time::Duration};
const ADDR:SocketAddr=SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::new(127,0,0,1)),48882);
const TOKEN_FILE:&str=r"C:\ProgramData\DaikiRemote2\desktop-token-local.dat";
const MAX_IMAGE:usize=750_000;
fn validate(args:&Value)->Result<(&str,&serde_json::Map<String,Value>),String>{
 let o=args.as_object().ok_or("desktop_invalid_arguments")?;
 if o.len()!=2{return Err("desktop_invalid_arguments".into())}
 let op=o.get("op").and_then(Value::as_str).ok_or("desktop_invalid_operation")?;
 let p=o.get("params").and_then(Value::as_object).ok_or("desktop_invalid_params")?;
 let fields:&[&str]=match op {
  "status"|"monitors"|"windows"|"snapshot"|"stop"=>&[],
  "claim"|"move"|"uia_inspect"=>&["pid","hwnd"],
  "pointer"=>&["x","y"],
  "virtual_click"|"virtual_right_click"|"virtual_double_click"=>&["pid","hwnd","x","y"],
  "virtual_drag"|"virtual_window_drag"=>&["pid","hwnd","x","y","x2","y2","duration_ms"],
  "virtual_hold"=>&["pid","hwnd","x","y","duration_ms"],
  "virtual_wheel"=>&["pid","hwnd","x","y","steps"],
  "blender_control"|"resolve_control"=>&["pid","hwnd","app_action","app_params"],
  "scroll"=>&["pid","hwnd","x","y","steps"],
  "type_text"=>&["pid","hwnd","text"],
  "press"=>&["pid","hwnd","key"],
  "launch"=>&["executable"],
  "uia_control"=>&["pid","hwnd","uia_action","element_name","element_id","element_type","text"],
  _=>return Err("desktop_operation_not_allowed".into())
 };
 if p.keys().any(|k|!fields.contains(&k.as_str()))||fields.iter().any(|k|*k!="text"||op!="uia_control")&&fields.iter().filter(|k|**k!="text"||op!="uia_control").any(|k|!p.contains_key(*k)){return Err("desktop_invalid_fields".into())}
 for(k,v) in p {
  let ok=match k.as_str(){
   "pid"|"hwnd"|"to_hwnd"=>v.as_u64().is_some_and(|n|n>0&&n<=9_007_199_254_740_991),
   "x"|"y"|"x2"|"y2"=>v.as_u64().is_some_and(|n|n<=32767),
   "steps"=>v.as_i64().is_some_and(|n|n!=0&&(-5..=5).contains(&n)),
   "duration_ms"=>v.as_u64().is_some_and(|n|(80..=1800).contains(&n)),
   "text"=>v.as_str().is_some_and(|s|s.chars().count()<=180),
   "key"=>v.as_str().is_some_and(|s|s.chars().count()<=35),
   "executable"=>v.as_str().is_some_and(|s|!s.is_empty()&&s.chars().count()<=500),
   "element_name"=>v.as_str().is_some_and(|s|s.chars().count()<=120),
   "element_id"=>v.as_str().is_some_and(|s|s.chars().count()<=100),
   "uia_action"=>v.as_str().is_some_and(|s|["invoke","set_value","toggle","set_range"].contains(&s)),
   "element_type"=>v.as_str().is_some_and(|s|["ControlType.Button","ControlType.Edit","ControlType.CheckBox","ControlType.Slider"].contains(&s)),
   "app_action"=>v.as_str().is_some_and(|s|s.len()<=40 && !s.is_empty()),
   "app_params"=>v.as_object().is_some()&&serde_json::to_vec(v).is_ok_and(|b|b.len()<=1024),
   _=>false
  };if !ok{return Err("desktop_invalid_field".into())}
 }
 if serde_json::to_vec(p).map_err(|_|"desktop_json")?.len()>2048{return Err("desktop_invalid_size".into())}
 Ok((op,p))
}
fn token()->Result<String,String>{
 let mut b=String::new();
 File::open(TOKEN_FILE).map_err(|_|"desktop_token_unavailable")?.take(100).read_to_string(&mut b).map_err(|_|"desktop_token_unavailable")?;
 let t=b.trim();
 if t.len()!=64||!t.bytes().all(|x|x.is_ascii_hexdigit()&&!x.is_ascii_uppercase()){return Err("desktop_token_invalid".into())}
 Ok(t.into())
}
fn parse_response(raw:&[u8],image:bool)->Result<Vec<u8>,String>{
 let split=raw.windows(4).position(|w|w==b"\r\n\r\n").ok_or("desktop_http_header")?;
 if split>8192{return Err("desktop_http_header_limit".into())}
 let h=std::str::from_utf8(&raw[..split]).map_err(|_|"desktop_http_header")?;
 let mut lines=h.split("\r\n");
 let status=lines.next().and_then(|s|s.split_whitespace().nth(1)).and_then(|s|s.parse::<u16>().ok()).ok_or("desktop_http_status")?;
 let mut len=None;let mut kind=None;
 for line in lines {if let Some((k,v))=line.split_once(':'){match k.to_ascii_lowercase().as_str(){
  "content-length"=>{if len.is_some(){return Err("desktop_http_length".into())}len=v.trim().parse::<usize>().ok()},
  "content-type"=>kind=Some(v.trim().to_ascii_lowercase()),
  "transfer-encoding"=>return Err("desktop_http_encoding".into()),
  _=>()
 }}}
 let body=&raw[split+4..];
 if len!=Some(body.len())||body.len()>MAX_IMAGE{return Err("desktop_response_size".into())}
 if status!=200{return Err("desktop_request_rejected".into())}
 let expected=if image{"image/jpeg"}else{"application/json"};
 if !kind.as_deref().is_some_and(|s|s.starts_with(expected)){return Err("desktop_response_type".into())}
 if image&&!body.starts_with(&[255,216]){return Err("desktop_image_invalid".into())}
 Ok(body.to_vec())
}
fn fetch(path:&str,body:Option<&Value>,image:bool)->Result<Vec<u8>,String>{
 let payload=body.map(serde_json::to_vec).transpose().map_err(|_|"desktop_json")?.unwrap_or_default();
 if payload.len()>2300{return Err("desktop_request_size".into())}
 let t=token()?;
 let mut socket=TcpStream::connect_timeout(&ADDR,Duration::from_secs(3)).map_err(|_|"desktop_connection_unavailable")?;
 socket.set_read_timeout(Some(Duration::from_secs(11))).map_err(|_|"desktop_timeout")?;
 socket.set_write_timeout(Some(Duration::from_secs(3))).map_err(|_|"desktop_timeout")?;
 let method=if body.is_some(){"POST"}else{"GET"};
 let header=format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:48882\r\nAuthorization: Bearer {t}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",payload.len());
 socket.write_all(header.as_bytes()).and_then(|_|socket.write_all(&payload)).map_err(|_|"desktop_request_failed")?;
 let mut raw=Vec::new();socket.take((MAX_IMAGE+8193) as u64).read_to_end(&mut raw).map_err(|_|"desktop_response_failed")?;
 parse_response(&raw,image)
}
fn fetch_json(path:&str,body:Option<&Value>)->Result<Value,String>{
 let data=fetch(path,body,false)?;
 let v:Value=serde_json::from_slice(&data).map_err(|_|"desktop_json_invalid")?;
 if v.get("ok").and_then(Value::as_bool)!=Some(true){return Err("desktop_request_rejected".into())}
 Ok(v)
}
fn authorized(v:&Value)->bool{
 matches!(v.get("mode").and_then(Value::as_str),Some("shared_asus"|"shared_rdp"|"exclusive"|"full_pc"))&&
 v.get("watchdog_healthy").and_then(Value::as_bool)==Some(true)&&
 v.get("indicator_visible").and_then(Value::as_bool)==Some(true)&&
 v.get("physical_input_allowed").and_then(Value::as_bool)==Some(false)&&
 v.get("input_policy").and_then(Value::as_str)==Some("no_physical_fallback")
}
fn base64(b:&[u8])->String{
 let a=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
 let mut out=String::with_capacity((b.len()+2)/3*4);
 for c in b.chunks(3){let x=((c[0]as u32)<<16)|((c.get(1).copied().unwrap_or(0)as u32)<<8)|(c.get(2).copied().unwrap_or(0)as u32);
 for i in 0..4 {out.push(if (i==2&&c.len()<2)||(i==3&&c.len()<3){'='}else{a[((x>>(18-6*i))&63)as usize]as char});}}
 out
}
pub fn dispatch(device:&str,args:&Value)->Result<String,String>{
 // The device ID comes from the locally loaded, ACL-protected AgentConfig,
 // not from the remote request. The central worker already requires the
 // authenticated enrollment ID to match that config. Never hardcode HP paths.
 let enrolled=device.strip_prefix("daiki2-").is_some_and(|uuid|{
  uuid.len()==36 && uuid.bytes().enumerate().all(|(i,c)|
   if [8,13,18,23].contains(&i){c==b'-'}else{c.is_ascii_hexdigit()})
 });
 if !enrolled {
  return Err("desktop_device_not_authorized".into())
 }
 let(op,p)=validate(args)?;
 if op=="status" {return Ok(fetch_json("/status",None)?.to_string())}
 if op=="stop" {let v=fetch_json("/mode",Some(&json!({"mode":"off"})))?;if v.get("mode").and_then(Value::as_str)!=Some("off"){return Err("desktop_stop_not_confirmed".into())}return Ok(v.to_string())}
 let status=fetch_json("/status",None)?;
 if !authorized(&status){return Err("desktop_session_not_authorized".into())}
 let mut body=p.clone();body.insert("op".into(),json!(op));
 let v=fetch_json("/action",Some(&Value::Object(body)))?;
 let mut result=v.get("result").and_then(Value::as_object).cloned().ok_or("desktop_result_invalid")?;
 if op=="snapshot" {
  let id=result.get("frame").and_then(Value::as_str).ok_or("desktop_frame_invalid")?;
  if id.len()!=32||!id.bytes().all(|x|x.is_ascii_hexdigit()&&!x.is_ascii_uppercase()){return Err("desktop_frame_invalid".into())}
  let jpeg=fetch(&format!("/frame/{id}"),None,true)?;
  if !authorized(&fetch_json("/status",None)?){return Err("desktop_session_revoked".into())}
  result.insert("image_base64".into(),json!(base64(&jpeg)));
 }
 result.insert("ok".into(),json!(true));result.insert("action".into(),json!(op));
 Ok(Value::Object(result).to_string())
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn rejects_activation_shell_and_extra(){for op in ["activate","shell","click","full_pc"]{assert!(validate(&json!({"op":op,"params":{}})).is_err())}assert!(validate(&json!({"op":"pointer","params":{"x":1,"y":2,"physical":true}})).is_err())}
 #[test]fn strict_coordinates_and_window(){assert!(validate(&json!({"op":"virtual_click","params":{"pid":1,"hwnd":2,"x":0,"y":0}})).is_ok());assert!(validate(&json!({"op":"virtual_click","params":{"pid":0,"hwnd":2,"x":0,"y":0}})).is_err());assert!(validate(&json!({"op":"virtual_click","params":{"pid":1,"hwnd":2,"x":0}})).is_err())}
 #[test]fn consent_gate(){let mut v=json!({"mode":"shared_asus","watchdog_healthy":true,"indicator_visible":true,"physical_input_allowed":false,"input_policy":"no_physical_fallback"});assert!(authorized(&v));v["indicator_visible"]=json!(false);assert!(!authorized(&v));v["indicator_visible"]=json!(true);v["mode"]=json!("off");assert!(!authorized(&v))}
 #[test]fn rejects_other_devices(){assert_eq!(dispatch("other",&json!({})).unwrap_err(),"desktop_device_not_authorized")}
 #[test]fn response_and_encoding(){assert_eq!(parse_response(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",false).unwrap(),b"{}");assert!(parse_response(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1\r\n\r\n{}",false).is_err());assert_eq!(base64(b"abc"),"YWJj");assert_eq!(base64(b"a"),"YQ==");assert_eq!(base64(b"ab"),"YWI=")}
}
