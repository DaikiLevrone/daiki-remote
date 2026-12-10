//! Native screen-operation bridge: consent-bound visible host, single session, and local Stop.
#![cfg(windows)]
use std::{ffi::{c_void,OsStr},os::windows::ffi::OsStrExt,ptr};
use serde_json::Value;
use daiki_contract::AgentConfig;
type H=*mut c_void;
#[repr(C)] struct WtsSession{id:u32,station:*mut u16,state:i32}
#[repr(C)] struct Startup{cb:u32,reserved:*mut u16,desktop:*mut u16,title:*mut u16,x:u32,y:u32,xsize:u32,ysize:u32,xcount:u32,ycount:u32,fill:u32,flags:u32,show:u16,cbres:u16,res2:*mut u8,input:H,output:H,error:H}
#[repr(C)] struct ProcInfo{process:H,thread:H,pid:u32,tid:u32}
#[link(name="wtsapi32")] unsafe extern "system"{
 fn WTSEnumerateSessionsW(server:H,reserved:u32,version:u32,entries:*mut *mut WtsSession,count:*mut u32)->i32;
 fn WTSFreeMemory(memory:H);
 fn WTSQueryUserToken(session:u32,token:*mut H)->i32;
}
#[link(name="advapi32")] unsafe extern "system"{
 fn CreateProcessAsUserW(token:H,app:*const u16,command:*mut u16,process_attr:H,thread_attr:H,inherit:i32,flags:u32,environment:H,cwd:*const u16,startup:*mut Startup,info:*mut ProcInfo)->i32;
}
#[link(name="kernel32")] unsafe extern "system"{
 fn CloseHandle(handle:H)->i32;
 fn GetExitCodeProcess(handle:H,code:*mut u32)->i32;
 fn TerminateProcess(handle:H,exit:u32)->i32;
}
fn wide(s:&OsStr)->Vec<u16>{s.encode_wide().chain(Some(0)).collect()}
fn hex(s:&str,n:usize)->bool{s.len()==n&&s.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c))}
fn arg<'a>(v:&'a Value,k:&str)->Result<&'a str,String>{v.get(k).and_then(Value::as_str).ok_or_else(||format!("missing_{k}"))}
fn active_session()->Result<u32,String>{
 let mut entries:*mut WtsSession=ptr::null_mut();let mut count=0u32;
 if unsafe{WTSEnumerateSessionsW(ptr::null_mut(),0,1,&mut entries,&mut count)}==0{return Err("interactive_session_unavailable".into());}
 let found=if entries.is_null(){None}else{unsafe{std::slice::from_raw_parts(entries,count.min(256) as usize)}.iter().find(|s|s.id>0&&s.state==0).map(|s|s.id)};
 if !entries.is_null(){unsafe{WTSFreeMemory(entries.cast())};}
 found.ok_or_else(||"active_interactive_session_required".into())
}
fn origin(cfg:&AgentConfig)->Result<String,String>{
 let url=url::Url::parse(&cfg.server).map_err(|_|"invalid_screen_origin")?;
 let host=url.host_str().ok_or("invalid_screen_origin")?;
 if url.scheme()!="https"||!host.ends_with(option_env!("DAIKI_SCREEN_RELAY_DOMAIN").unwrap_or(".example.invalid"))||url.port().is_some_and(|p|p!=443){return Err("screen_relay_not_authorized".into());}
 Ok(format!("wss://{host}"))
}
#[derive(Default)] pub(crate) struct Screen{active:Option<(String,H)>}
impl Drop for Screen{fn drop(&mut self){if let Some((_,h))=self.active.take(){unsafe{TerminateProcess(h,0);CloseHandle(h);}}}}
impl Screen{
 fn refresh(&mut self){
  if let Some((_,h))=self.active.as_ref(){let mut exit=0u32;
   if unsafe{GetExitCodeProcess(*h,&mut exit)}==0||exit!=259{
    unsafe{CloseHandle(*h);};self.active=None;
   }
  }
 }
 pub(crate) fn start(&mut self,cfg:&AgentConfig,args:&Value)->Result<String,String>{
  let room=arg(args,"room_id")?;let token=arg(args,"host_token")?;
  if !hex(room,32)||!hex(token,64){return Err("invalid_authorized_screen_session".into());}
  let host=origin(cfg)?;
  self.refresh();if self.active.is_some(){return Err("screen_session_already_active".into());}
  let session=active_session()?;
  if !crate::dpapi::has_screen_consent(&cfg.device_id){return Err("screen_consent_required_during_installer".into());}
  let exe=std::env::current_exe().map_err(|_|"agent_path_unavailable")?.parent().ok_or("agent_path_unavailable")?.join("DaikiScreenHost.exe");
  if !exe.is_file(){return Err("screen_host_not_installed".into());}
  let mut user:H=ptr::null_mut();
  if unsafe{WTSQueryUserToken(session,&mut user)}==0{return Err("screen_session_token_unavailable".into());}
  let exe_w=wide(exe.as_os_str());
  let command=format!("\"{}\" --host \"{}\" {} {}",exe.display(),host,room,token);
  let mut command_w=wide(OsStr::new(&command));
  let mut desktop=wide(OsStr::new(r"winsta0\default"));
  let mut startup:Startup=unsafe{std::mem::zeroed()};startup.cb=std::mem::size_of::<Startup>() as u32;startup.desktop=desktop.as_mut_ptr();
  let mut pi:ProcInfo=unsafe{std::mem::zeroed()};
  let ok=unsafe{CreateProcessAsUserW(user,exe_w.as_ptr(),command_w.as_mut_ptr(),ptr::null_mut(),ptr::null_mut(),0,0x10,ptr::null_mut(),ptr::null(),&mut startup,&mut pi)};
  unsafe{CloseHandle(user);};
  if ok==0{return Err("screen_host_interactive_launch_failed".into());}
  unsafe{CloseHandle(pi.thread);};
  self.active=Some((room.to_owned(),pi.process));
  Ok(format!("screen_start_accepted;session={session};indicator=visible;timeout_seconds=1800"))
 }
 pub(crate) fn stop(&mut self,args:&Value)->Result<String,String>{
  let room=arg(args,"room_id")?;if !hex(room,32){return Err("invalid_screen_session".into());}
  self.refresh();
  if self.active.as_ref().is_none_or(|(active,_)|active!=room){return Ok("screen_not_active".into());}
  if let Some((_,h))=self.active.take(){unsafe{TerminateProcess(h,0);CloseHandle(h);}}
  Ok("screen_stopped".into())
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn screen_rejects_invalid_identifiers(){assert!(!hex("A",32));assert!(!hex(&"A".repeat(32),32));assert!(hex(&"a".repeat(32),32));assert!(hex(&"9".repeat(64),64));}
 #[test]fn stopping_unknown_session_does_not_touch_process(){let mut s=Screen::default();assert_eq!(s.stop(&serde_json::json!({"room_id":"a".repeat(32)})).unwrap(),"screen_not_active");}
}
