//! Experimental native owned-process manager, local QA only.
//! Existing production relay and process policy are not changed.
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::{json,Value};
use std::{collections::BTreeMap,fs::{self,File,OpenOptions},io::{self,Read,Write,BufRead,Seek,SeekFrom},
 path::{Path,PathBuf},process::{Child,Command,Stdio},sync::{Arc,Mutex,mpsc::{self,SyncSender,TrySendError},atomic::{AtomicU64,Ordering}},
 thread,time::{Duration,SystemTime,UNIX_EPOCH},os::windows::{io::AsRawHandle,process::CommandExt,fs::MetadataExt}};
use windows_sys::Win32::{Foundation::{CloseHandle,HANDLE},System::JobObjects::{
 AssignProcessToJobObject,CreateJobObjectW,SetInformationJobObject,TerminateJobObject,
 JobObjectExtendedLimitInformation,JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
 JOB_OBJECT_LIMIT_ACTIVE_PROCESS,JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE}};
const CAP:usize=16*1024*1024;
const FRAME:usize=256*1024;
const LIMIT:usize=4;
const RETAIN:usize=128;
const BLOCKED:&[&str]=&["cmd","powershell","pwsh","wscript","cscript","mshta","rundll32","regsvr32","msiexec","schtasks","wmic","mkfs","format","mount","umount","fdisk","dd","parted","diskpart","sudo","su","passwd","adduser","useradd","usermod","groupadd","chsh","visudo","shutdown","reboot","halt","poweroff","init","iptables","firewall","netsh","sfc","bcdedit","reg","net","sc","runas","cipher","takeown"];
struct JobHandle(usize);
impl JobHandle{
 fn new()->Result<Self,String>{
  let h=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
  if h.is_null(){return Err("job_create_failed".into());}
  let j=Self(h as usize);let mut info=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
  info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_ACTIVE_PROCESS|JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
  info.BasicLimitInformation.ActiveProcessLimit=8;
  if unsafe{SetInformationJobObject(j.0 as HANDLE,JobObjectExtendedLimitInformation,
      (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
      std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)}==0{
   return Err("job_limits_failed".into());
  }
  Ok(j)
 }
 fn attach(&self,p:&Child)->Result<(),String>{
  if unsafe{AssignProcessToJobObject(self.0 as HANDLE,p.as_raw_handle() as HANDLE)}==0{return Err("job_attach_failed".into());}
  Ok(())
 }
 fn terminate(&self)->Result<(),String>{
  if unsafe{TerminateJobObject(self.0 as HANDLE,1)}==0{return Err("job_terminate_failed".into());}
  Ok(())
 }
}
impl Drop for JobHandle{fn drop(&mut self){unsafe{CloseHandle(self.0 as HANDLE);}}}
#[derive(Default)]
struct Slots{normal:usize}
struct Permit(Arc<Mutex<Slots>>);
impl Drop for Permit{fn drop(&mut self){self.0.lock().unwrap().normal-=1;}}
struct State{job:Option<JobHandle>,exit:Option<i32>,pid:u32}
struct Owned{state:Arc<Mutex<State>>,tracker:Option<thread::JoinHandle<()>>,working_directory:PathBuf,interactive:Option<SyncSender<Vec<u8>>>,shell:bool}
impl Drop for Owned{
 fn drop(&mut self){
  {let s=self.state.lock().unwrap();if let Some(j)=&s.job{let _=j.terminate();}}
  if let Some(t)=self.tracker.take(){let _=t.join();}
 }
}
pub(crate) struct Manager{root:PathBuf,slots:Arc<Mutex<Slots>>,jobs:BTreeMap<String,Owned>,searches:super::search_qa::Searches,control:super::control_qa::Control,screen:super::screen::Screen}
fn reparse(p:&Path)->Result<(),String>{
 for component in p.ancestors(){
  let m=fs::symlink_metadata(component).map_err(|_|"path_metadata_failed")?;
  if m.file_attributes()&0x400!=0{return Err("reparse_point_rejected".into());}
 }
 Ok(())
}
fn shell_name(s:&str)->Option<&'static str>{match s.to_ascii_lowercase().as_str(){"cmd"|"cmd.exe"=>Some("cmd.exe"),"powershell"|"powershell.exe"=>Some("powershell.exe"),_=>None}}
fn shell_path(name:&str)->Result<PathBuf,String>{
 let root=PathBuf::from(std::env::var_os("SystemRoot").ok_or("system_root_missing")?);
 Ok(if name=="cmd.exe"{root.join("System32").join(name)}else{root.join("System32").join("WindowsPowerShell").join("v1.0").join(name)})
}
fn same_path(a:&Path,b:&Path)->bool{
 reparse(a).is_ok()&&reparse(b).is_ok()&&fs::canonicalize(a).ok().zip(fs::canonicalize(b).ok()).is_some_and(|(a,b)|a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()))
}
fn basename_allowed(cfg:&AgentConfig,n:&str)->bool{cfg.allowed_executables.iter().any(|v|!Path::new(v).is_absolute()&&v.eq_ignore_ascii_case(n))}
fn explicitly_allowed(cfg:&AgentConfig,p:&Path)->bool{cfg.allowed_executables.iter().any(|v|Path::new(v).is_absolute()&&same_path(Path::new(v),p))}
fn trusted_named_paths(name:&str)->Vec<PathBuf>{
 let mut v=Vec::new();
 if let Some(shell)=shell_name(name){if let Ok(p)=shell_path(shell){v.push(p);}return v;}
 for key in ["ProgramFiles","ProgramFiles(x86)"]{
  if let Some(root)=std::env::var_os(key).map(PathBuf::from){
   if name.eq_ignore_ascii_case("node.exe"){v.push(root.join("nodejs").join(name));}
   if name.eq_ignore_ascii_case("git.exe"){v.push(root.join("Git").join("cmd").join(name));v.push(root.join("Git").join("bin").join(name));}
  }
 }
 if ["DaikiReadTools.exe","DaikiFileTransfer.exe"].iter().any(|n|n.eq_ignore_ascii_case(name)){
  if let Ok(exe)=std::env::current_exe(){if let Some(dir)=exe.parent(){v.push(dir.join(name));}}
  // The existing Cloudflare relay invokes its installed read helper using
  // this fixed absolute path. Admit it only when the local config already
  // authorizes this exact helper filename, never an arbitrary PATH match.
  if let Some(program_files)=std::env::var_os("ProgramFiles"){
   v.push(PathBuf::from(program_files).join("DaikiRemoteMCP").join(name));
  }
 }
 v
}
fn shell_policy(guard:&AllowedRoots,command:&str)->Result<(),String>{
 if command.trim().is_empty()||command.len()>16384||command.contains(['\0','\r','\n','^'])||command.contains(char::from(96)){return Err("shell_command_invalid".into());}
 let lower=command.to_ascii_lowercase();
 for token in ["-encodedcommand","-enc ","invoke-expression","iex ","start-process","invoke-command","scriptblock","$(","%comspec%","cmd.exe","powershell.exe","-file ","--%"]{
  if lower.contains(token){return Err("indirect_shell_command_denied".into());}
 }
 let custom:Vec<String>=guard.setting("blockedCommands")?.map(|s|serde_json::from_str(&s).map_err(|_|"invalid_blocked_commands")).transpose()?.unwrap_or_default();
 for segment in command.split([';','&','|']){
  let head=segment.trim_matches(|c:char|c.is_whitespace()||matches!(c,'"'|'\''|'('|')')).split_whitespace().next().unwrap_or("");
  let stem=Path::new(head).file_stem().and_then(|v|v.to_str()).unwrap_or("");
  if BLOCKED.iter().any(|b|b.eq_ignore_ascii_case(stem))||custom.iter().any(|b|b.eq_ignore_ascii_case(stem)){return Err("blocked_system_command".into());}
 }
 Ok(())
}
fn direct_executable(cfg:&AgentConfig,guard:&AllowedRoots,args:&Value,interactive:bool)->Result<(PathBuf,Vec<String>,PathBuf),String>{
 let mut argv=Vec::new();let mut bytes=0usize;
 if let Some(v)=args.get("args"){
  let list=v.as_array().ok_or("args_array_required")?;
  if list.len()>64{return Err("args_limit".into());}
  for v in list{let s=v.as_str().ok_or("args_string_required")?;bytes=bytes.saturating_add(s.len());if bytes>16384||s.contains(['\0','\r','\n']){return Err("args_limit".into());}argv.push(s.to_owned());}
 }
 let command_mode=args.get("command").is_some()||args.get("shell").is_some();
 let raw=if command_mode{
  // Cloudflare normalizes shell commands and leaves the original
  // "command" alongside the verified executable/args tuple. Accept only
  // when both representations are exactly equivalent.
  let supplied_exe=args.get("executable").and_then(Value::as_str);
  let shell=args.get("shell").and_then(Value::as_str).and_then(shell_name)
     .or_else(||supplied_exe.and_then(shell_name)).ok_or("shell_not_yet_migrated")?;
  let path=shell_path(shell)?;
  if !basename_allowed(cfg,shell)&&!explicitly_allowed(cfg,&path){return Err("shell_not_yet_migrated".into());}
  if interactive{return Err("ambiguous_shell_request".into());}
  let command=args.get("command").and_then(Value::as_str).ok_or("shell_command_required")?;
  shell_policy(guard,command)?;
  let expected=if shell=="cmd.exe"{vec!["/d".to_owned(),"/s".to_owned(),"/c".to_owned(),command.to_owned()]}else{vec!["-NoProfile".to_owned(),"-NonInteractive".to_owned(),"-Command".to_owned(),command.to_owned()]};
  if let Some(provided)=supplied_exe{
   if !provided.eq_ignore_ascii_case(shell)||argv!=expected{return Err("ambiguous_shell_request".into());}
  }else if !argv.is_empty(){return Err("ambiguous_shell_request".into());}
  argv=expected;
  path
 }else{PathBuf::from(args.get("executable").and_then(Value::as_str).ok_or("executable_required")?)};
 let name=raw.file_name().and_then(|x|x.to_str()).filter(|n|n.to_ascii_lowercase().ends_with(".exe")).ok_or("absolute_executable_required")?;
 let path=if raw.is_absolute(){raw.clone()}else{
  if raw.components().count()!=1||!basename_allowed(cfg,name){return Err("absolute_executable_required".into());}
  trusted_named_paths(name).into_iter().find(|p|p.is_file()&&reparse(p).is_ok()).ok_or("executable_unavailable")?
 };
 reparse(&path)?;let canonical=fs::canonicalize(&path).map_err(|_|"executable_unavailable")?;
 if !canonical.is_file(){return Err("executable_unavailable".into());}
 let stem=path.file_stem().and_then(|x|x.to_str()).ok_or("invalid_executable")?;
 let authorized=explicitly_allowed(cfg,&canonical)||(basename_allowed(cfg,name)&&trusted_named_paths(name).iter().any(|p|same_path(p,&canonical)));
 if !authorized{return Err("executable_not_explicitly_allowed".into());}
 let custom:Vec<String>=guard.setting("blockedCommands")?.map(|s|serde_json::from_str(&s).map_err(|_|"invalid_blocked_commands")).transpose()?.unwrap_or_default();
 if custom.iter().any(|s|s.eq_ignore_ascii_case(stem)||s.eq_ignore_ascii_case(name)){return Err("blocked_system_command".into());}
 if let Some(shell)=shell_name(name){
  if !command_mode{
   if interactive{
    if argv.iter().any(|v|!["-noprofile","-nologo","/d","/q"].contains(&v.to_ascii_lowercase().as_str())){return Err("shell_arguments_denied".into());}
   }else{
    let flag=if shell=="cmd.exe"{"/c"}else{"-command"};
    let index=argv.iter().position(|v|v.eq_ignore_ascii_case(flag)).ok_or("shell_command_required")?;
    if index+2!=argv.len()||argv[..index].iter().any(|v|!["/d","/s","/q","-noprofile","-nologo","-noninteractive"].contains(&v.to_ascii_lowercase().as_str())){return Err("shell_arguments_denied".into());}
    shell_policy(guard,&argv[index+1])?;
    let command=argv[index+1].clone();
    argv=if shell=="cmd.exe"{vec!["/d".into(),"/s".into(),"/c".into(),command]}else{vec!["-NoProfile".into(),"-NonInteractive".into(),"-Command".into(),command]};
   }
  }
 }else if BLOCKED.iter().any(|b|b.eq_ignore_ascii_case(stem)){return Err("blocked_system_command".into());}
 let wd=guard.check_existing(Path::new(args.get("working_directory").and_then(Value::as_str).ok_or("working_directory_required")?))?;
 if !wd.is_dir(){return Err("working_directory_invalid".into());}
 Ok((canonical,argv,wd))
}
fn drain(mut from:impl Read,mut to:File){
 let mut buf=[0u8;8192];let mut stored=0usize;let mut failed=false;
 loop{
  let n=match from.read(&mut buf){Ok(0)=>break,Ok(n)=>n,Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,Err(_)=>break};
  let keep=n.min(CAP.saturating_sub(stored));
  if !failed&&keep>0{if to.write_all(&buf[..keep]).is_ok(){stored+=keep;}else{failed=true;}}
 }
}
pub(crate) fn new_id()->String{
 static SEQ:AtomicU64=AtomicU64::new(0);
 let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
 format!("{:032x}",(n<<32)^((std::process::id() as u128)<<16)^SEQ.fetch_add(1,Ordering::Relaxed) as u128)
}
fn create(path:&Path)->Result<File,String>{OpenOptions::new().create_new(true).write(true).open(path).map_err(|_|"job_artifact_create_failed".into())}
fn atomic_exit(root:&Path,id:&str,code:i32)->Result<(),String>{
 let tmp=root.join(format!("{id}.exit.tmp"));let end=root.join(format!("{id}.exit"));
 let result=(||->Result<(),String>{let mut f=create(&tmp)?;write!(f,"{code}").map_err(|_|"marker_write_failed")?;f.sync_all().map_err(|_|"marker_sync_failed")?;drop(f);
 fs::rename(&tmp,&end).map_err(|_|"marker_rename_failed".to_owned())})();
 if result.is_err(){let _=fs::remove_file(tmp);}result
}
impl Manager{
 fn new(cfg:&AgentConfig,guard:&AllowedRoots)->Result<Self,String>{
  let root=guard.check_configured_job_root(&cfg.job_root)?;
  if !root.is_dir(){return Err("invalid_job_root".into());}
  Ok(Self{root,slots:Arc::new(Mutex::new(Slots::default())),jobs:BTreeMap::new(),searches:super::search_qa::Searches::new(cfg,guard)?,control:super::control_qa::Control::new(cfg,guard)?,screen:super::screen::Screen::default()})
 }
 // The internal root was established by the immutable local configuration.
 // Revalidate it against its original canonical location, never a caller path.
 fn internal_root(&self)->Result<(),String>{
  reparse(&self.root)?;
  if !self.root.is_dir()||fs::canonicalize(&self.root).map_err(|_|"job_root_unavailable")?!=self.root{return Err("invalid_job_root".into());}
  Ok(())
 }
 fn owned_control(&self,guard:&AllowedRoots,op:&str,args:&Value)->Result<String,String>{
  self.internal_root()?;
  if matches!(op,"get_active_jobs"|"list_sessions"){
   return Ok(self.jobs.iter().map(|(id,j)|format!("{id} {}",if j.state.lock().unwrap().exit.is_some(){"finished"}else{"pending_or_running"})).collect::<Vec<_>>().join("\n"));
  }
  let id=args.get("job_id").and_then(Value::as_str).ok_or("invalid_job_id")?;
  if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){return Err("invalid_job_id".into());}
  let Some(j)=self.jobs.get(id)else{return Ok(if op=="get_job_status"{"job_not_found"}else{"output_pending_or_not_found"}.into());};
  let state=j.state.lock().unwrap();
  if op=="get_job_status"{return Ok(state.exit.map(|n|format!("finished;exit_code={n}")).unwrap_or_else(||"pending_or_running".into()));}
  drop(state);
  // Output may contain former data. Do not disclose it if the job's original
  // directory is no longer authorized by the current scope.
  guard.check_existing(&j.working_directory)?;
  let stream=args.get("stream").and_then(Value::as_str).unwrap_or("out");
  if !matches!(stream,"out"|"err"){return Err("invalid_stream".into());}
  let path=self.root.join(format!("{id}.{stream}"));reparse(&path)?;
  let mut f=super::mutation_qa::regular(&path)?;
  let offset=args.get("offset").and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
  let length=if op=="get_tool_result"{65536}else{args.get("length").and_then(Value::as_i64).unwrap_or(65536).clamp(1,65536)};
  let pos=offset.min(f.metadata().map_err(|_|"output_stat_failed")?.len());
  f.seek(SeekFrom::Start(pos)).map_err(|_|"output_seek_failed")?;
  let mut bytes=Vec::new();f.take(length as u64).read_to_end(&mut bytes).map_err(|_|"output_read_failed")?;
  let next=pos+bytes.len() as u64;let value=String::from_utf8_lossy(&bytes);
  if op=="get_tool_result"{return Ok(format!("next_offset={next}\n{value}"));}
  let state=j.state.lock().unwrap();
  let status=state.exit.map(|n|format!("finished;exit_code={n}")).unwrap_or_else(||"running".into());
  Ok(format!("status={status};next_offset={next};output:\n{value}"))
 }
 fn start(&mut self,cfg:&AgentConfig,guard:&AllowedRoots,args:&Value,interactive:bool)->Result<String,String>{
  let (exe,argv,wd)=direct_executable(cfg,guard,args,interactive)?;
  let shell=exe.file_name().and_then(|n|n.to_str()).and_then(shell_name).is_some();
  // Bounded retention of completed records, not a lifetime launch quota.
  // Only remove records/artifacts created by this manager, never foreign jobs.
  while self.jobs.len()>=RETAIN{
   let completed=self.jobs.iter().find(|(_,j)|j.state.lock().unwrap().exit.is_some()).map(|(id,_)|id.clone());
   let id=completed.ok_or("qa_session_job_limit")?;
   self.internal_root()?;
   self.jobs.remove(&id);
   for extension in ["out","err","exit"]{
    let path=self.root.join(format!("{id}.{extension}"));
    match fs::symlink_metadata(&path){
     Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
     Err(_)=>return Err("job_retention_metadata_failed".into()),
     Ok(meta)=>{
      if !meta.is_file()||meta.file_attributes()&0x400!=0{return Err("job_retention_artifact_invalid".into());}
      reparse(&path)?;super::mutation_qa::regular(&path)?;
      fs::remove_file(&path).map_err(|_|"job_retention_cleanup_failed")?;
     }
    }
   }
  }
  let permit={let mut s=self.slots.lock().unwrap();if s.normal>=LIMIT{return Err("capacity_busy".into());}s.normal+=1;Permit(self.slots.clone())};
  self.internal_root()?;
  let id=if interactive{
   match args.get("sessionId"){
    Some(v)=>{let id=v.as_str().filter(|id|id.len()==32&&id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))).ok_or("invalid_session_id")?;
     if self.jobs.contains_key(id){return Err("duplicate_session_id".into());}id.to_owned()},
    None=>new_id()
   }
  }else{new_id()};
  let outpath=self.root.join(format!("{id}.out"));let errpath=self.root.join(format!("{id}.err"));
  let mut cleanup=vec![];
  let result=(||->Result<Owned,String>{
   let out=create(&outpath)?;cleanup.push(outpath.clone());
   let err=create(&errpath)?;cleanup.push(errpath.clone());
   let job=JobHandle::new()?;
   let mut c=Command::new(std::env::current_exe().map_err(|_|"worker_path_failed")?);
   c.arg(if interactive{"--native-interactive-worker"}else{"--native-job-worker"}).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x08000000);
   // Forward a small allowlist of ordinary Windows runtime variables only.
   // Never inherit the agent credential or arbitrary service secrets.
   for key in ["SystemRoot","WINDIR","TEMP","TMP","ProgramData",
       "LOCALAPPDATA","APPDATA","USERPROFILE","HOMEDRIVE","HOMEPATH",
       "ProgramFiles","ProgramFiles(x86)","ProgramW6432","COMPUTERNAME",
       "USERNAME","SYSTEMDRIVE","PATH","PATHEXT"]{
    if let Some(v)=std::env::var_os(key){c.env(key,v);}
   }
   let mut child=c.spawn().map_err(|_|"worker_spawn_failed")?;
   if let Err(e)=job.attach(&child){let _=child.kill();let _=child.wait();return Err(e);}
   let payload=serde_json::to_vec(&json!({"executable":exe,"args":argv,"working_directory":&wd})).map_err(|_|"worker_request_encode")?;
   let mut input=child.stdin.take().unwrap();
   if (interactive&&input.write_all(&(payload.len() as u32).to_le_bytes()).is_err())||input.write_all(&payload).is_err(){drop(input);drop(job);let _=child.wait();return Err("worker_request_failed".into());}
   let input=if interactive{Some(input)}else{drop(input);None};
   let stdout=child.stdout.take().unwrap();let stderr=child.stderr.take().unwrap();
   let pid=child.id();
   let state=Arc::new(Mutex::new(State{job:Some(job),exit:None,pid}));
   let watcher=state.clone();let root=self.root.clone();let marker=id.clone();
   let (sender,writer)=if let Some(mut input)=input{
    let(tx,rx)=mpsc::sync_channel::<Vec<u8>>(4);
    let state=state.clone();
    let writer=thread::spawn(move||loop{
     if state.lock().unwrap().job.is_none(){break;}
     match rx.recv_timeout(Duration::from_millis(100)){
      Ok(bytes)=>{if input.write_all(&bytes).and_then(|_|input.flush()).is_err(){break;}},
      Err(mpsc::RecvTimeoutError::Timeout)=>continue,
      Err(mpsc::RecvTimeoutError::Disconnected)=>break
     }
    });
    (Some(tx),Some(writer))
   }else{(None,None)};
   let ot=thread::spawn(move||drain(stdout,out));let et=thread::spawn(move||drain(stderr,err));
   let tracker=thread::spawn(move||{
    let code=loop{match child.try_wait(){
      Ok(Some(s))=>break s.code().unwrap_or(-1),
      Ok(None)=>thread::sleep(Duration::from_millis(10)),
      Err(_)=>thread::sleep(Duration::from_millis(100)),
    }};
    // Kill descendants before joining pipes; no breakaway is enabled.
    {let mut s=watcher.lock().unwrap();s.job.take();}
    drop(permit);
    let _=ot.join();let _=et.join();if let Some(w)=writer{let _=w.join();}
    let _=atomic_exit(&root,&marker,code);
    watcher.lock().unwrap().exit=Some(code);
   });
   Ok(Owned{state,tracker:Some(tracker),working_directory:wd,interactive:sender,shell})
  })();
  match result{
   Ok(owned)=>{let pid=owned.state.lock().unwrap().pid;self.jobs.insert(id.clone(),owned);
    Ok(if interactive{format!("session_id={id};host_pid={pid};state=starting")}else{format!("job_id={id};pid={pid};status=running")})},
   Err(e)=>{for p in cleanup{let _=fs::remove_file(p);}Err(e)}
  }
 }
 fn interact(&self,guard:&AllowedRoots,args:&Value)->Result<String,String>{
  self.internal_root()?;
  let id=if let Some(v)=args.get("sessionId").or_else(||args.get("session_id")){
   v.as_str().ok_or("invalid_session_id")?.to_owned()
  }else{
   let pid=args.get("pid").and_then(Value::as_u64).ok_or("invalid_session_id")?;
   self.jobs.iter().rev().find(|(_,j)|j.interactive.is_some()&&j.state.lock().unwrap().pid as u64==pid).map(|(id,_)|id.clone()).ok_or("session_not_found")?
  };
  if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){return Err("invalid_session_id".into());}
  let Some(j)=self.jobs.get(&id).filter(|j|j.interactive.is_some())else{return Ok("session_not_ready_or_not_found".into());};
  guard.check_existing(&j.working_directory)?;
  let input=args.get("input").and_then(Value::as_str).ok_or("input_string_required")?;
  if input.len()>4096||input.contains('\0'){return Err("interactive_input_limit".into());}
  let stream=args.get("stream").and_then(Value::as_str).unwrap_or("out");
  if !matches!(stream,"out"|"err"){return Err("invalid_stream".into());}
  let path=self.root.join(format!("{id}.{stream}"));reparse(&path)?;
  let mut f=super::mutation_qa::regular(&path)?;
  let baseline=f.metadata().map_err(|_|"output_stat_failed")?.len();
  let offset=args.get("offset").and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
  if !input.is_empty(){
   if j.shell{shell_policy(guard,input)?;}
   if j.state.lock().unwrap().job.is_none(){return Err("session_finished".into());}
   let custom:Vec<String>=guard.setting("blockedCommands")?.map(|s|serde_json::from_str(&s).map_err(|_|"invalid_blocked_commands")).transpose()?.unwrap_or_default();
   for segment in input.split([';','&','|','\r','\n']){
    let head=segment.trim_matches(|c:char|c.is_whitespace()||matches!(c,'"'|'\''|'('|')')).split_whitespace().next().unwrap_or("");
    let stem=Path::new(head).file_stem().and_then(|s|s.to_str()).unwrap_or("");
    if BLOCKED.iter().any(|b|b.eq_ignore_ascii_case(stem))||custom.iter().any(|b|b.eq_ignore_ascii_case(stem)){return Err("blocked_interactive_command".into());}
   }
   let mut bytes=input.as_bytes().to_vec();bytes.push(b'\n');
   match j.interactive.as_ref().unwrap().try_send(bytes){
    Ok(())=>{},Err(TrySendError::Full(_))=>return Err("interactive_input_busy".into()),
    Err(TrySendError::Disconnected(_))=>return Err("session_finished".into())
   }
  }
  let wait_prompt=args.get("wait_for_prompt").and_then(Value::as_bool).unwrap_or(false);
  let timeout=args.get("timeout_ms").and_then(Value::as_u64).unwrap_or(if wait_prompt{3000}else{250}).min(3000);
  let start=std::time::Instant::now();let marker=if input.is_empty(){offset}else{baseline};
  let prompt=regex::Regex::new(r"(?m)(?:^|[\r\n])(?:PS [^\r\n]+>|[A-Za-z]:\\[^\r\n]*>|>>> ?)[ \t]*$").map_err(|_|"prompt_pattern_failed")?;
  let mut detected=false;
  loop{
   let size=f.metadata().map_err(|_|"output_stat_failed")?.len();
   if wait_prompt&&stream=="out"&&size>marker{
    let pos=marker.max(size.saturating_sub(65536));f.seek(SeekFrom::Start(pos)).map_err(|_|"output_seek_failed")?;
    let mut b=Vec::new();(&mut f).take(65536).read_to_end(&mut b).map_err(|_|"output_read_failed")?;
    detected=prompt.is_match(&String::from_utf8_lossy(&b));
   }
   if detected||j.state.lock().unwrap().exit.is_some()||start.elapsed()>=Duration::from_millis(timeout){break;}
   if !wait_prompt&&size>baseline{break;}
   thread::sleep(Duration::from_millis(50));
  }
  let pos=offset.min(f.metadata().map_err(|_|"output_stat_failed")?.len());f.seek(SeekFrom::Start(pos)).map_err(|_|"output_seek_failed")?;
  let mut b=Vec::new();f.take(65536).read_to_end(&mut b).map_err(|_|"output_read_failed")?;
  let state=j.state.lock().unwrap();let status=state.exit.map(|n|format!("finished;exit_code={n}")).unwrap_or_else(||"running".into());
  Ok(format!("session_id={id};pid={};next_offset={};state={status}{}\n{}",state.pid,pos+b.len() as u64,if wait_prompt{format!(";prompt_detected={detected}")}else{String::new()},String::from_utf8_lossy(&b)))
 }
 fn run(&mut self,cfg:&AgentConfig,guard:&AllowedRoots,op:&str,args:&Value)->Result<String,String>{
  match op{
   "shutdown"=>{
    let exact=args.as_object().is_some_and(|o|o.len()==1&&o.get("confirmation").and_then(Value::as_str)==Some("disconnect_this_device"));
    if !exact{return Err("confirmation_required".into());}
    Ok("disconnect_requested".into())
   },
   "desktop_action"=>super::desktop_action::dispatch(&cfg.device_id,args),
   "screen_start"=>self.screen.start(cfg,args),
   "screen_stop"=>self.screen.stop(args),
   "start_process"=>self.start(cfg,guard,args,false),
   "start_interactive_process"=>self.start(cfg,guard,args,true),
   "interact_with_process"=>self.interact(guard,args),
   "kill_process"|"force_terminate"=>{
    let pid=args.get("pid").and_then(Value::as_u64).and_then(|n|u32::try_from(n).ok()).filter(|n|*n>0).ok_or("invalid_pid")?;
    if args.get("confirm_pid").and_then(Value::as_u64)!=Some(pid as u64){return Err("confirmation_required".into());}
    let mut historical=false;
    for owned in self.jobs.values(){
     let state=owned.state.lock().unwrap();
     if state.pid!=pid{continue;}
     historical=true;
     // Windows can recycle a PID after an earlier owned worker exits.
     // A historical record must never hide a currently owned job handle.
     if let Some(job)=&state.job{job.terminate()?;return Ok(format!("termination_requested={pid}"));}
    }
    Err(if historical{"job_not_running"}else{"not_owned_job"}.into())
   },
   "get_active_jobs"|"list_sessions"|"get_job_status"|"get_tool_result"|"read_process_output" if guard.check_existing(&self.root).is_err()=>self.owned_control(guard,op,args),
   "read_process_output"=>{
    let mut answer=daiki_agent::operations::dispatch(guard,cfg,op,args)?;
    if let Some(id)=args.get("job_id").and_then(Value::as_str){
     if self.jobs.get(id).is_some_and(|j|j.state.lock().unwrap().job.is_some()){
      if let Some(s)=answer.strip_prefix("status=unknown"){answer=format!("status=running{s}");}
     }
    }
    Ok(answer)
   },
   "qa_native_counts"=>Ok(format!("normal={}",self.slots.lock().unwrap().normal)),
   "qa_native_retained"=>Ok(format!("records={}",self.jobs.len())),
   "write_file"|"create_directory"|"edit_block"|"copy_file"|"move_file"|"delete_file"=>super::mutation_qa::dispatch(cfg,guard,op,args),
   "start_search"|"list_searches"|"get_more_search_results"|"stop_search"=>self.searches.run(guard,op,args),
   "get_recent_tool_calls"|"get_usage_stats"|"list_remote_tool_calls"|"set_config_value"=>self.control.run(guard,op,args),
   "get_disk_usage"=>super::inventory_qa::disks(),
   "list_processes"=>super::inventory_qa::list_processes(args),
   "get_services"=>super::inventory_qa::services(args),
   "list_sessions"=>super::dispatch_operation(cfg,guard,"get_active_jobs",args),
   #[cfg(feature="isolated-pdf")]
   "write_pdf"|"write_pdf_operations"=>super::pdf_mutation_qa::dispatch(cfg,guard,args),
   _=>super::dispatch_operation(cfg,guard,op,args)
  }
 }
}
pub(crate) fn interactive_worker()->Result<i32,String>{
 let mut input=io::stdin().lock();let mut len=[0u8;4];input.read_exact(&mut len).map_err(|_|"worker_input")?;
 let n=u32::from_le_bytes(len) as usize;if n==0||n>32768{return Err("worker_input_limit".into());}
 let mut bytes=vec![0u8;n];input.read_exact(&mut bytes).map_err(|_|"worker_input")?;drop(input);
 let req:Value=serde_json::from_slice(&bytes).map_err(|_|"worker_request_invalid")?;
 let exe=req.get("executable").and_then(Value::as_str).ok_or("worker_executable")?;
 let wd=req.get("working_directory").and_then(Value::as_str).ok_or("worker_directory")?;
 let argv=req.get("args").and_then(Value::as_array).ok_or("worker_args")?.iter().map(|v|v.as_str().ok_or("worker_arg")).collect::<Result<Vec<_>,_>>()?;
 let mut child=Command::new(exe).args(argv).current_dir(wd).stdin(Stdio::piped()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).creation_flags(0x08000000).spawn().map_err(|_|"worker_child_launch_failed")?;
 let mut sink=child.stdin.take().ok_or("worker_child_input_failed")?;
 // The wrapper exits after the child; the enclosing Windows job owns all
 // descendants, and parent cancellation closes pipes and input writer.
 thread::spawn(move||{let _=io::copy(&mut io::stdin().lock(),&mut sink);});
 let status=child.wait().map_err(|_|"worker_child_wait_failed")?;
 Ok(status.code().unwrap_or(-1))
}
pub(crate) fn worker()->Result<i32,String>{
 let mut bytes=Vec::new();io::stdin().lock().take(32769).read_to_end(&mut bytes).map_err(|_|"worker_input")?;
 if bytes.len()>32768{return Err("worker_input_limit".into());}
 let req:Value=serde_json::from_slice(&bytes).map_err(|_|"worker_request_invalid")?;
 let exe=req.get("executable").and_then(Value::as_str).ok_or("worker_executable")?;
 let wd=req.get("working_directory").and_then(Value::as_str).ok_or("worker_directory")?;
 let argv=req.get("args").and_then(Value::as_array).ok_or("worker_args")?;
 let argv=argv.iter().map(|v|v.as_str().ok_or("worker_arg")).collect::<Result<Vec<_>,_>>()?;
 // Same OS identity; this mode does not elevate or establish a remote connection.
 let status=Command::new(exe).args(argv).current_dir(wd).stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).creation_flags(0x08000000).status().map_err(|_|"worker_child_launch_failed")?;
 Ok(status.code().unwrap_or(-1))
}
fn qa_manager(cfg:&AgentConfig,guard:&AllowedRoots)->Result<Manager,String>{
 if cfg.device_id!="rust-640-native-qa"||cfg.server!="https://example.test"||cfg.file_access_mode!="workdir_only"||guard.roots().len()!=1{return Err("synthetic_config_required".into());}
 let root=guard.check_configured_job_root(&cfg.job_root)?;
 let temp=fs::canonicalize(std::env::temp_dir()).map_err(|_|"temp_root")?;
 if !root.starts_with(temp){return Err("synthetic_temp_root_required".into());}
 Manager::new(cfg,guard)
}
pub(crate) fn manager_for_service(cfg:&AgentConfig,guard:&AllowedRoots)->Result<Manager,String>{Manager::new(cfg,guard)}
pub(crate) fn handle_production(manager:&mut Manager,cfg:&AgentConfig,guard:&AllowedRoots,input:&[u8])->Result<Option<Vec<u8>>,String>{
    handle(manager,cfg,guard,input)
}
fn handle(manager:&mut Manager,cfg:&AgentConfig,guard:&AllowedRoots,input:&[u8])->Result<Option<Vec<u8>>,String>{
 let Some(inv)=daiki_agent::parse_invoke(input).map_err(str::to_owned)? else{return Ok(None)};
 let result=manager.run(cfg,guard,&inv.operation,&inv.arguments);
 if let Err(e)=manager.control.record(guard,&inv.operation,result.is_ok()){eprintln!("QA audit: {e}");}
 let wire=match result{Ok(s)=>daiki_agent::reply(&inv.request_id,Some(&s),None),Err(e)=>daiki_agent::reply(&inv.request_id,None,Some(&e))}.map_err(str::to_owned)?;
 Ok(Some(wire))
}
pub(crate) fn session(cfg:&AgentConfig,guard:&AllowedRoots)->Result<(),String>{
 let mut manager=qa_manager(cfg,guard)?;
 let mut input=io::stdin().lock();let mut output=io::stdout().lock();
 for _ in 0..1024{
  let mut line=Vec::new();let n=(&mut input).take((FRAME+1) as u64).read_until(b'\n',&mut line).map_err(|_|"session_input")?;
  if n==0{return Ok(());}
  if n>FRAME||line.last()!=Some(&b'\n'){return Err("frame_limit".into());}
  let wire=handle(&mut manager,cfg,guard,&line)?.ok_or("not_invoke")?;
  output.write_all(&wire).and_then(|_|output.write_all(b"\n")).and_then(|_|output.flush()).map_err(|_|"session_output")?;
 }
 Err("session_request_limit".into())
}

// Local authenticated TLS QA, using the same frame-processing loop as the
// existing candidate. Only localhost and a synthetic identity are accepted.
// Trust is restricted to the test CA; no system trust settings are changed.
pub(crate) fn wss_session(cfg:&AgentConfig,guard:&AllowedRoots,port:u16,cert_path:&Path)->Result<(),String>{
 wss_session_with_stop(cfg,guard,port,cert_path,&super::CLI_STOP)
}
pub(crate) fn wss_service_production_preview(cfg:&AgentConfig,guard:&AllowedRoots,port:u16,cert_path:&Path,stop:&std::sync::atomic::AtomicBool)->Result<(),String>{
 wss_session_with_stop_mode(cfg,guard,port,cert_path,stop,true)
}
pub(crate) fn wss_session_with_stop(cfg:&AgentConfig,guard:&AllowedRoots,port:u16,cert_path:&Path,stop:&std::sync::atomic::AtomicBool)->Result<(),String>{
 wss_session_with_stop_mode(cfg,guard,port,cert_path,stop,false)
}
fn wss_session_with_stop_mode(cfg:&AgentConfig,guard:&AllowedRoots,port:u16,cert_path:&Path,stop:&std::sync::atomic::AtomicBool,production:bool)->Result<(),String>{
 use tungstenite::{client::IntoClientRequest,http::HeaderValue,protocol::WebSocketConfig,Connector,client_tls_with_config};
 if port==0{return Err("invalid_loopback_port".into());}
 let mut manager=if production{manager_for_service(cfg,guard)?}else{qa_manager(cfg,guard)?};
 let path=guard.check_existing(cert_path)?;
 let mut ca=Vec::new();
 File::open(path).map_err(|_|"qa_ca_open")?.take(65537).read_to_end(&mut ca).map_err(|_|"qa_ca_read")?;
 if ca.len()>65536{return Err("qa_ca_size".into());}
 let cert=native_tls::Certificate::from_pem(&ca).map_err(|_|"qa_ca_invalid")?;
 let mut builder=native_tls::TlsConnector::builder();
 builder.disable_built_in_roots(true).add_root_certificate(cert);
 let tls=builder.build().map_err(|_|"qa_tls_config")?;
 let stream=std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127,0,0,1],port)),Duration::from_secs(5)).map_err(|_|"qa_loopback_connect")?;
 stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|_|"qa_socket_timeout")?;
 stream.set_write_timeout(Some(Duration::from_secs(5))).map_err(|_|"qa_socket_timeout")?;
 let mut request=format!("wss://localhost:{port}/qa/native").into_client_request().map_err(|_|"qa_ws_request")?;
 let bearer=std::env::var("DAIKI_NATIVE_JOBS_BEARER").map_err(|_|"Missing local bridge credential".to_string())?;
  if bearer.len()<32 || !bearer.is_ascii(){return Err("Invalid local bridge credential".into());}
  request.headers_mut().insert("Authorization",HeaderValue::from_str(&format!("Bearer {}",bearer)).map_err(|e|e.to_string())?);
 let mut config=WebSocketConfig::default();config.max_message_size=Some(daiki_agent::MAX_INBOUND_BYTES);config.max_frame_size=Some(65536);
 let (mut ws,_)=client_tls_with_config(request,stream,Some(config),Some(Connector::NativeTls(tls))).map_err(|_|"qa_tls_connect_failed")?;
 match ws.get_mut(){
  tungstenite::stream::MaybeTlsStream::NativeTls(t)=>t.get_mut().set_read_timeout(Some(Duration::from_millis(1500))).map_err(|_|"qa_socket_timeout")?,
  _=>return Err("qa_tls_required".into())
 }
 super::serve_ws(&mut ws,stop,|input|handle(&mut manager,cfg,guard,input))
}
