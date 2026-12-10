//! Owner-consent handshake manager for Chrome's WebSocket-only debugging.
//! Connecting is explicit, asynchronous and requires Chrome's own approval UI.
//! The native agent never accepts the consent on the owner's behalf.
use super::{connect_browser,endpoint,state};
use serde_json::{json,Value};
use std::{sync::{Mutex,OnceLock},thread,time::{Duration,Instant}};

enum Stage {
 Idle,
 Pending { uri:String, since:Instant, attempt:u64 },
 Connected { uri:String },
 Failed { uri:String, at:Instant, diagnostic:String },
}
struct Approval { stage:Stage, next:u64 }
impl Default for Approval {
 fn default()->Self{Self{stage:Stage::Idle,next:0}}
}
static APPROVAL:OnceLock<Mutex<Approval>>=OnceLock::new();
fn registry()->&'static Mutex<Approval>{
 APPROVAL.get_or_init(||Mutex::new(Approval::default()))
}
const RETRY_COOLDOWN:Duration=Duration::from_secs(25);
const PENDING_LIMIT:Duration=Duration::from_secs(120);

pub(super) fn status(port:u16)->Value {
 let uri=match endpoint(port) {
  Ok(v)=>v,
  Err(e)=>return json!({"ok":true,"enabled":false,"connected":false,
   "extension_required":false,"requires_owner_consent":true,"diagnostic":e}),
 };
 let mut a=match registry().lock(){
  Ok(v)=>v,
  Err(_)=>return json!({"ok":false,"enabled":true,"connected":false,
   "diagnostic":"chrome_consent_lock_failed"}),
 };
 match &a.stage {
  Stage::Connected{uri:old} if old==&uri=>{
   return json!({"ok":true,"enabled":true,"connected":true,
    "owner_approved":true,"extension_required":false,"mcp_count":1})
  }
  Stage::Pending{uri:old,since,..} if old==&uri && since.elapsed()<PENDING_LIMIT=>{
   return json!({"ok":true,"enabled":true,"connected":false,
    "approval":"pending","owner_action":"Approve Chrome remote debugging on the HP display",
    "extension_required":false,"requires_owner_consent":true})
  }
  Stage::Failed{uri:old,at,diagnostic} if old==&uri && at.elapsed()<RETRY_COOLDOWN=>{
   return json!({"ok":true,"enabled":true,"connected":false,
    "approval":"not_granted","diagnostic":diagnostic,
    "retry_after_s":RETRY_COOLDOWN.saturating_sub(at.elapsed()).as_secs(),
    "extension_required":false,"requires_owner_consent":true})
  }
  _=>{}
 }
 a.next=a.next.saturating_add(1);
 let attempt=a.next;
 a.stage=Stage::Pending{uri:uri.clone(),since:Instant::now(),attempt};
 let target=uri.clone();
 let thread_result=thread::Builder::new()
  .name("daiki-owner-chrome-consent".to_string())
  .spawn(move || {
   // A single 70-second handshake keeps the owner's approval dialog available.
   // It does not retry and never alters the owner's browser configuration.
   let result=connect_browser(&target,port);
   if let Ok(mut approval)=registry().lock(){
    let expected=matches!(&approval.stage,
     Stage::Pending{uri,attempt:current,..} if uri==&target && *current==attempt);
    if !expected{return}
    match result {
     Ok(broker)=>{
      // Release the consent mutex before taking the broker lock.
      drop(approval);
      if let Ok(mut locked)=state().lock(){
       *locked=Some(broker);
      }else{
       if let Ok(mut approval)=registry().lock(){
        approval.stage=Stage::Failed{uri:target.clone(),at:Instant::now(),
         diagnostic:"chrome_broker_lock_failed".to_owned()};
       }
       return
      }
      if let Ok(mut approval)=registry().lock(){
       if matches!(&approval.stage,Stage::Pending{uri,attempt:current,..}
        if uri==&target && *current==attempt){
        approval.stage=Stage::Connected{uri:target};
       }
      }
     }
     Err(err)=>approval.stage=Stage::Failed{uri:target,at:Instant::now(),diagnostic:err}
    }
   }
  });
 if thread_result.is_err(){
  a.stage=Stage::Failed{uri,at:Instant::now(),
   diagnostic:"chrome_consent_worker_start_failed".to_owned()};
  return json!({"ok":false,"enabled":true,"connected":false,
   "diagnostic":"chrome_consent_worker_start_failed"})
 }
 json!({"ok":true,"enabled":true,"connected":false,
  "approval":"pending","owner_action":"Approve Chrome remote debugging on the HP display",
  "extension_required":false,"requires_owner_consent":true})
}
pub(super) fn is_pending_or_denied(uri:&str)->bool{
 registry().lock().map(|a|match &a.stage {
  Stage::Pending{uri:old,..} if old==uri=>true,
  Stage::Failed{uri:old,..} if old==uri=>true,
  _=>false,
 }).unwrap_or(true)
}
pub(super) fn mark_disconnected(uri:&str){
 if let Ok(mut a)=registry().lock(){
  if matches!(&a.stage,Stage::Connected{uri:old} if old==uri){
   a.stage=Stage::Idle;
  }
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn invalid_port_never_starts_background_connection(){
  let v=status(0);
  assert_eq!(v["enabled"],false);
  assert_eq!(v["connected"],false);
  assert_eq!(v["requires_owner_consent"],true);
 }
}
