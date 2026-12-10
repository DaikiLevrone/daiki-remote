//! Synthetic QA control-plane settings and durable local audit.
use super::mutation_qa::{regular,temp,rename,human};
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::Value;
use std::{collections::{BTreeMap,VecDeque},fs::{self,OpenOptions},io::{Read,Write},path::{Path,PathBuf},hash::{Hash,Hasher},os::windows::fs::MetadataExt};
use time::{OffsetDateTime,format_description::well_known::Rfc3339};
use windows_sys::Win32::{Foundation::{CloseHandle,HANDLE},System::Threading::{CreateMutexW,WaitForSingleObject,ReleaseMutex}};
const LOG_CAP:u64=1024*1024;
const READ_CAP:u64=2*1024*1024;
const KNOWN:&[&str]=&["get_system_metrics","list_directory","read_file","write_file","start_process","read_process_output","who_am_i","get_agent_version","get_config","get_policy","read_document","create_document","get_disk_usage","get_file_info","read_multiple_files","start_search","create_directory","edit_block","copy_file","move_file","delete_file","list_processes","get_services","get_more_search_results","stop_search","list_searches","get_recent_tool_calls","get_usage_stats","get_tool_result","get_job_status","get_active_jobs","list_sessions","list_remote_tool_calls","set_config_value","shutdown","force_terminate","kill_process","write_pdf","write_pdf_operations","start_interactive_process","interact_with_process"];
struct Lock(HANDLE);
impl Drop for Lock{fn drop(&mut self){unsafe{ReleaseMutex(self.0);CloseHandle(self.0);}}}
fn lock(root:&Path)->Result<Lock,String>{
 let mut hash=std::collections::hash_map::DefaultHasher::new();human(root).to_lowercase().hash(&mut hash);
 let name=format!("Local\\DaikiRustQaLedger{:016x}",hash.finish()).encode_utf16().chain(Some(0)).collect::<Vec<_>>();
 let h=unsafe{CreateMutexW(std::ptr::null(),0,name.as_ptr())};
 if h.is_null(){return Err("audit_mutex_failed".into());}
 let result=unsafe{WaitForSingleObject(h,4000)};
 if result!=0&&result!=0x80{unsafe{CloseHandle(h);}return Err("audit_mutex_busy".into());}
 Ok(Lock(h))
}
fn utc(s:&str)->Result<OffsetDateTime,String>{OffsetDateTime::parse(s,&Rfc3339).map_err(|_|"invalid_audit_timestamp".into())}
fn stamp(t:OffsetDateTime)->String{let t=t.to_offset(time::UtcOffset::UTC);format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:07}+00:00",t.year(),u8::from(t.month()),t.day(),t.hour(),t.minute(),t.second(),t.nanosecond()/100)}
fn safe_internal(root:&Path,name:&str)->Result<PathBuf,String>{
 let p=root.join(name);
 let m=fs::symlink_metadata(root).map_err(|_|"audit_root_missing")?;
 if !m.is_dir()||m.file_attributes()&0x400!=0||fs::canonicalize(root).map_err(|_|"audit_root_missing")?!=root{return Err("audit_root_invalid".into());}
 match fs::symlink_metadata(&p){
  Ok(_)=>{regular(&p)?;},
  Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
  Err(_)=>return Err("audit_metadata_failed".into())
 }
 Ok(p)
}
fn read_optional(root:&Path,name:&str,cap:u64)->Result<Option<String>,String>{
 let p=safe_internal(root,name)?;if !p.exists(){return Ok(None);}
 let f=regular(&p)?;if f.metadata().map_err(|_|"audit_metadata_failed")?.len()>cap{return Err("audit_size_limit".into());}
 let mut b=Vec::new();f.take(cap+1).read_to_end(&mut b).map_err(|_|"audit_read_failed")?;
 if b.len() as u64>cap{return Err("audit_size_limit".into());}
 let s=String::from_utf8(b).map_err(|_|"audit_invalid_utf8")?;
 Ok(Some(s.trim_start_matches('\u{feff}').to_owned()))
}
fn write_atomic(root:&Path,name:&str,text:&str)->Result<(),String>{
 let p=safe_internal(root,name)?;let(t,mut f)=temp(&p)?;
 let result=(||->Result<(),String>{f.write_all(text.as_bytes()).map_err(|_|"audit_write_failed")?;f.sync_all().map_err(|_|"audit_sync_failed")?;drop(f);rename(&t,&p,true)})();
 if result.is_err(){let _=fs::remove_file(&t);}result
}
#[derive(Default)]
struct Counts{first:Option<OffsetDateTime>,last:Option<OffsetDateTime>,calls:u64,success:u64,errors:u64,tools:BTreeMap<String,u64>}
impl Counts{
 fn add(&mut self,t:OffsetDateTime,tool:&str,ok:bool){
  self.first=Some(self.first.map_or(t,|v|v.min(t)));self.last=Some(self.last.map_or(t,|v|v.max(t)));
  self.calls+=1;if ok{self.success+=1}else{self.errors+=1};*self.tools.entry(tool.to_owned()).or_default()+=1;
 }
 fn parse(s:&str)->Result<Self,String>{
  let mut c=Self::default();
  for row in s.lines(){let f=row.split('\t').collect::<Vec<_>>();if f.len()<2{continue;}
   let n=||f[1].parse::<u64>().map_err(|_|"audit_invalid_counter");
   match f[0]{
    "first"=>c.first=Some(utc(f[1])?),"last"=>c.last=Some(utc(f[1])?),
    "calls"=>c.calls=n()?,"success"=>c.success=n()?,"errors"=>c.errors=n()?,
    "tool" if f.len()==3&&KNOWN.contains(&f[1])=>{c.tools.insert(f[1].to_owned(),f[2].parse().map_err(|_|"audit_invalid_counter")?);},
    _=>{}
   }
  }
  if c.success.checked_add(c.errors)!=Some(c.calls)||c.tools.values().try_fold(0u64,|a,b|a.checked_add(*b))!=Some(c.calls){return Err("audit_inconsistent_ledger".into());}
  Ok(c)
 }
 fn tsv(&self)->String{
  let mut s=String::from("#DAIKI_USAGE_V1\n");
  if let Some(t)=self.first{s.push_str(&format!("first\t{}\n",stamp(t)));}
  if let Some(t)=self.last{s.push_str(&format!("last\t{}\n",stamp(t)));}
  s.push_str(&format!("calls\t{}\nsuccess\t{}\nerrors\t{}\n",self.calls,self.success,self.errors));
  for(n,v)in &self.tools{s.push_str(&format!("tool\t{n}\t{v}\n"));}s
 }
}
fn event(row:&str)->Option<(OffsetDateTime,&str,bool)>{
 let mut it=row.split('\t');let t=utc(it.next()?).ok()?;let n=it.next()?;if !KNOWN.contains(&n){return None;}
 let ok=match it.next()?{"ok"=>true,"error"=>false,_=>return None};if it.next().is_some(){return None;}
 Some((t,n,ok))
}
fn load(root:&Path)->Result<Counts,String>{
 let ledger=read_optional(root,"usage-cumulative.tsv",65536)?;
 let mut c=if let Some(s)=ledger{Counts::parse(&s)?}else{Counts::default()};
 let checkpoint=c.last;
 for n in ["calls.log.old","calls.log"]{
  if let Some(s)=read_optional(root,n,READ_CAP)?{for row in s.lines(){
   if let Some((t,tool,ok))=event(row){if checkpoint.is_none_or(|v|t>v){c.add(t,tool,ok);}}
  }}
 }
 Ok(c)
}
pub(crate) struct Control{root:PathBuf}
impl Control{
 pub(crate) fn new(cfg:&AgentConfig,g:&AllowedRoots)->Result<Self,String>{Ok(Self{root:g.check_configured_job_root(&cfg.job_root)?})}
 pub(crate) fn record(&self,g:&AllowedRoots,tool:&str,ok:bool)->Result<(),String>{
  if !KNOWN.contains(&tool){return Ok(());}
  if g.setting("telemetryEnabled")?.is_some_and(|s|s.trim()=="false"){return Ok(());}
  let _l=lock(&self.root)?;let mut c=load(&self.root)?;
  let now=OffsetDateTime::now_utc();let now=now.replace_nanosecond(now.nanosecond()/100*100).map_err(|_|"audit_clock_invalid")?;
  // Monotonic distinct timestamps prevent a crash-recovery checkpoint from
  // accidentally dropping calls with the same clock timestamp.
  let t=if c.last.is_some_and(|x|now<=x){c.last.unwrap()+time::Duration::nanoseconds(100)}else{now};
  let log=safe_internal(&self.root,"calls.log")?;
  if log.exists()&&fs::metadata(&log).map_err(|_|"audit_metadata_failed")?.len()>LOG_CAP{
   let old=safe_internal(&self.root,"calls.log.old")?;rename(&log,&old,true)?;
  }
  let mut f=OpenOptions::new().create(true).append(true).open(&log).map_err(|_|"audit_log_open_failed")?;
  writeln!(f,"{}\t{}\t{}",stamp(t),tool,if ok{"ok"}else{"error"}).map_err(|_|"audit_log_write_failed")?;
  f.sync_all().map_err(|_|"audit_log_sync_failed")?;drop(f);
  c.add(t,tool,ok);write_atomic(&self.root,"usage-cumulative.tsv",&c.tsv())
 }
 pub(crate) fn run(&self,g:&AllowedRoots,op:&str,a:&Value)->Result<String,String>{
  match op{
   "set_config_value"=>self.setting(g,a),
   "get_recent_tool_calls"|"list_remote_tool_calls"=>self.recent(op,a),
   "get_usage_stats"=>self.report(),
   _=>Err("unknown_or_disabled_operation".into())
  }
 }
 fn setting(&self,g:&AllowedRoots,a:&Value)->Result<String,String>{
  let key=a.get("key").and_then(Value::as_str).ok_or("setting_not_permitted")?;
  let v=a.get("value").ok_or("value_required")?;
  let number=|min,max|v.as_u64().filter(|n|(min..=max).contains(n)).map(|n|n.to_string()).ok_or("invalid_setting_value".to_owned());
  let text=match key{
   "searchMaxResults"=>number(10,500)?,
   "fileReadLineLimit"|"fileWriteLineLimit"=>number(10,100000)?,
   "telemetryEnabled"=>v.as_bool().map(|v|v.to_string()).ok_or("boolean_required")?,
   "defaultShell"=>v.as_str().filter(|s|["cmd.exe","powershell.exe"].iter().any(|x|x.eq_ignore_ascii_case(s))).ok_or("invalid_default_shell")?.to_owned(),
   "blockedCommands"=>{
    let list=v.as_array().filter(|a|a.len()<=64).ok_or("invalid_blocked_commands")?;
    if list.iter().any(|v|v.as_str().is_none_or(|s|s.is_empty()||s.len()>100||s.contains(['\r','\n','\0']))){return Err("invalid_blocked_commands".into());}
    serde_json::to_string(v).map_err(|_|"setting_encode_failed")?
   },
   "allowedDirectories"=>{
    let list=v.as_array().filter(|a|a.len()<=16).ok_or("invalid_allowed_directories")?;
    if list.is_empty()&&!g.directory_restrictions()?.is_empty(){return Err("scope_widening_requires_owner".into());}
    let mut paths=Vec::new();
    for item in list{let p=g.check_existing(Path::new(item.as_str().ok_or("invalid_allowed_directories")?))?;if !p.is_dir(){return Err("invalid_allowed_directories".into());}paths.push(human(&p));}
    serde_json::to_string(&paths).map_err(|_|"setting_encode_failed")?
   },
   _=>return Err("setting_not_permitted".into())
  };
  let _l=lock(&self.root)?;
  write_atomic(&self.root,&format!("setting_{key}.txt"),&text)?;
  Ok(format!("saved={key};value={text}"))
 }
 fn recent(&self,op:&str,a:&Value)->Result<String,String>{
  let _l=lock(&self.root)?;
  let max=if op=="list_remote_tool_calls"{50}else{1000};
  let limit=a.get("maxResults").or_else(||a.get("limit")).and_then(Value::as_u64).unwrap_or(100).clamp(1,max) as usize;
  let tool=a.get("toolName").and_then(Value::as_str).unwrap_or("");
  let since=a.get("since").and_then(Value::as_str).map(utc).transpose()?;
  let mut results=VecDeque::new();
  for n in ["calls.log.old","calls.log"]{
   if let Some(s)=read_optional(&self.root,n,READ_CAP)?{for row in s.lines(){
    if let Some((t,name,_))=event(row){
     if (!tool.is_empty()&&!name.eq_ignore_ascii_case(tool))||since.is_some_and(|v|t<v){continue;}
     if results.len()==limit{results.pop_front();}results.push_back(row.to_owned());
    }
   }}
  }
  if results.is_empty(){return Ok("no_calls".into());}
  let mut out=results.into_iter().collect::<Vec<_>>().join("\n");if out.len()>60000{return Err("audit_response_limit".into());}out.shrink_to_fit();Ok(out)
 }
 fn report(&self)->Result<String,String>{
  let _l=lock(&self.root)?;let c=load(&self.root)?;
  let rate=if c.calls==0{0.0}else{100.0*c.success as f64/c.calls as f64};
  let epoch=|t:Option<OffsetDateTime>|t.map(|v|v.unix_timestamp_nanos()/1000000).unwrap_or(0);
  let days=match(c.first,c.last){(Some(a),Some(b))=>(b.date()-a.date()).whole_days().max(0)+1,_=>0};
  let counts=c.tools.iter().map(|(n,v)|format!("{n}={v}")).collect::<Vec<_>>().join(", ");
  let mut top=c.tools.iter().collect::<Vec<_>>();top.sort_by(|a,b|b.1.cmp(a.1).then_with(||a.0.cmp(b.0)));
  let top=top.into_iter().take(8).map(|(n,v)|format!("{n}: {v}")).collect::<Vec<_>>().join(", ");
  let group=|names:&[&str]|names.iter().map(|n|c.tools.get(*n).copied().unwrap_or(0)).sum::<u64>();
  let jobs=fs::read_dir(&self.root).map_err(|_|"audit_job_list_failed")?.take(10000).flatten().filter(|e|e.path().extension().and_then(|x|x.to_str())==Some("out")).count();
  Ok(format!("Usage Summary\nTotal calls: {} ({} successful, {} failed)\nSuccess rate: {rate:.1}%\nDays using: {days}\nLocal job output files: {jobs}\nUnique tools: {}\nMost used: {}\nFirst used (Unix ms): {}\nLast used (Unix ms): {}\nBy Category:\nFilesystem: {}\nTerminal: {}\nEditing: {}\nSearch: {}\nConfig: {}\nProcess operations: {}\nTool counts: {counts}\nScope: synthetic local QA; provider usage excluded.\ntotalToolCalls={}; successfulCalls={}; failedCalls={}; success_rate={rate:.1}%; unique_tools={}",
   c.calls,c.success,c.errors,c.tools.len(),if top.is_empty(){"none"}else{&top},epoch(c.first),epoch(c.last),
   group(&["get_file_info","read_file","write_file","read_multiple_files","list_directory","create_directory","copy_file","move_file","delete_file"]),
   group(&["start_process","read_process_output","start_interactive_process","interact_with_process","force_terminate","kill_process","get_job_status","get_active_jobs","get_tool_result"]),
   group(&["edit_block","write_pdf","write_pdf_operations"]),group(&["start_search","get_more_search_results","stop_search","list_searches"]),
   group(&["get_config","get_policy","set_config_value"]),group(&["start_process","start_interactive_process","interact_with_process","force_terminate","kill_process"]),
   c.calls,c.success,c.errors,c.tools.len()))
 }
}
