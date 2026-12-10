//! Offline installer for isolated evaluation ONLY.
//! Never changes the production Daiki service, Chrome profile, authorization or startup.
use std::{collections::{BTreeMap,BTreeSet},env,fs::{self,File,OpenOptions},io::{self,Read,Write},path::{Path,PathBuf},process::{Command,Stdio},thread,time::{SystemTime,Duration,Instant,UNIX_EPOCH}};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use zip::ZipArchive;

const A_VERSION:&str="2.0.0-alpha-hp-20261128";
const LEGACY_VERSION:&str="2.0.0-alpha-hp-20261128-r2";
const PRIOR_VERSION:&str="2.0.0-alpha-hp-20261128-r5";
const R8_VERSION:&str="2.0.0-alpha-hp-20261128-r8";
const R20_VERSION:&str="2.0.0-alpha-hp-20261128-r20";
const R21_VERSION:&str="2.0.0-alpha-hp-20261128-r21";
const R22_VERSION:&str="2.0.0-alpha-hp-20261128-r22";
const R23_VERSION:&str="2.0.0-alpha-hp-20261128-r23";
const B_VERSION:&str="2.0.0-alpha-hp-20261128-r24";
const A_HASH:&str="fd202d059d62a7627a41b6ba1695c9911551e464506041d930345cfb364277e0";
const LEGACY_HASH:&str="32f642842d4673b58fe6c6675993113b1853deab44f94797648d6d8f4a6ee188";
const PRIOR_HASH:&str="3c95842a4d826d0712599a3676a1127a15edcad1d9900b4400c9d40bfbdfa8a1";
const R8_HASH:&str="55ede412a9a523d47278aba4c6a0e146823eac65460247fcdb779d4666f1be55";
const R20_HASH:&str="fae4fed05a2ad3fc45c8efe0c5f7cbb42935d34fcb844266ca92767f1510aa71";
const R21_HASH:&str="c2890bcba52f61b276a45018e557dd9da5d5c7865a9cdc33940d762f6e8a5839";
const R22_HASH:&str="e65dde1eba9aaefe723fffb9cb20bc9fbeeec24997e7350ef986562b9f33ab6f";
const R23_HASH:&str="96285811569ab38f24f11c0665271b6652898817bc57da4b78a64becc2dd2034";
const B_HASH:&str="38f7bb2426411de50797f0f40d60fc687d067dae2d2a2978569233f3e2eabbc0";
const A_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_A"));
const LEGACY_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_LEGACY"));
const PRIOR_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_PRIOR"));
const R8_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_R8"));
const R20_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_R20"));
const R21_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_R21"));
const R22_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_R22"));
const R23_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_R23"));
const B_BLOB:&[u8]=include_bytes!(env!("DAIKI_V2_ARCHIVE_B"));
const MAX_FILE:u64=16*1024*1024;
const MAX_SUM:u64=48*1024*1024;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Release{A,Legacy,Prior,R8,R20,R21,R22,R23,B}
impl Release{
 fn version(self)->&'static str{match self{Self::A=>A_VERSION,Self::Legacy=>LEGACY_VERSION,Self::Prior=>PRIOR_VERSION,Self::R8=>R8_VERSION,Self::R20=>R20_VERSION,Self::R21=>R21_VERSION,Self::R22=>R22_VERSION,Self::R23=>R23_VERSION,Self::B=>B_VERSION}}
 fn pin(self)->&'static str{match self{Self::A=>A_HASH,Self::Legacy=>LEGACY_HASH,Self::Prior=>PRIOR_HASH,Self::R8=>R8_HASH,Self::R20=>R20_HASH,Self::R21=>R21_HASH,Self::R22=>R22_HASH,Self::R23=>R23_HASH,Self::B=>B_HASH}}
 fn blob(self)->&'static [u8]{match self{Self::A=>A_BLOB,Self::Legacy=>LEGACY_BLOB,Self::Prior=>PRIOR_BLOB,Self::R8=>R8_BLOB,Self::R20=>R20_BLOB,Self::R21=>R21_BLOB,Self::R22=>R22_BLOB,Self::R23=>R23_BLOB,Self::B=>B_BLOB}}
 fn state(self)->Value{json!({"version":self.version(),"sha256":self.pin()})}
}
fn hash(buf:&[u8])->String{
 Sha256::digest(buf).iter().map(|b|format!("{b:02x}")).collect::<String>()
}
fn safe_path(name:&str, directory:bool)->bool{
 if name.is_empty()||name.len()>220||!name.is_ascii()||name.contains('\\')||name.contains(':'){return false}
 if name.starts_with('/')||name.contains("//"){return false}
 let clean=if directory{name.trim_end_matches('/')}else{name};
 if clean.is_empty()||(!directory&&name.ends_with('/')){return false}
 if clean!="qa-manifest.json"&&!["bin","extension","source"].iter().any(|p|clean==*p||clean.starts_with(&format!("{p}/"))){return false}
 for seg in clean.split('/'){
  if seg.is_empty()||seg=="."||seg==".."||seg.ends_with(['.',' ']){return false}
  if !seg.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'_'|b'-'|b'.')){return false}
  let stem=seg.split('.').next().unwrap_or("").to_ascii_uppercase();
  if ["CON","PRN","AUX","NUL","COM1","COM2","COM3","COM4","COM5","COM6","COM7","COM8","COM9","LPT1","LPT2","LPT3","LPT4","LPT5","LPT6","LPT7","LPT8","LPT9"].contains(&stem.as_str()){return false}
 }
 true
}
fn unpack(r:Release)->Result<BTreeMap<String,Vec<u8>>,String>{
 if hash(r.blob())!=r.pin(){return Err("pinned_archive_hash_mismatch".into())}
 if r.blob().len()>16*1024*1024{return Err("archive_size_limit".into())}
 let mut archive=ZipArchive::new(io::Cursor::new(r.blob())).map_err(|_|"archive_invalid")?;
 if archive.len()>100{return Err("archive_entry_count_limit".into())}
 let mut files=BTreeMap::new();let mut total=0u64;
 for i in 0..archive.len(){
  let mut f=archive.by_index(i).map_err(|_|"archive_entry_invalid")?;
  let name=f.name().replace('\\',"/");
  let is_dir=f.is_dir()||name.ends_with('/');
  if !safe_path(&name,is_dir){return Err(format!("archive_path_rejected:{name}"))}
  if let Some(mode)=f.unix_mode(){let kind=mode&0o170000;
   if kind!=0&&kind!=0o100000&&!(is_dir&&kind==0o040000){return Err("archive_special_entry_rejected".into())}
  }
  if is_dir{continue}
  if f.size()>MAX_FILE{return Err("file_size_limit".into())}
  total=total.checked_add(f.size()).ok_or("archive_total_overflow")?;
  if total>MAX_SUM{return Err("archive_total_size_limit".into())}
  let declared=f.size();let mut buf=Vec::with_capacity(declared as usize);
  f.by_ref().take(declared+1).read_to_end(&mut buf).map_err(|_|"archive_read_failed")?;
  if buf.len()as u64!=f.size(){return Err("archive_entry_size_mismatch".into())}
  if files.insert(name,buf).is_some(){return Err("duplicate_archive_entry".into())}
 }
 let meta=files.get("qa-manifest.json").ok_or("missing_manifest")?;
 let m:Value=serde_json::from_slice(meta).map_err(|_|"manifest_json_invalid")?;
 if m.get("version").and_then(Value::as_str)!=Some(r.version())||
    m.get("status").and_then(Value::as_str)!=Some("QA_ONLY_NOT_DEPLOYED")||
    m.get("chrome").and_then(Value::as_str)!=Some("0.6.30")||
    m.get("production_changed").and_then(Value::as_bool)!=Some(false)||
    m.get("release_signed").and_then(Value::as_bool)!=Some(false)||
    m.get("extension_files").and_then(Value::as_u64)!=Some(18)||
    m.get("native_binaries").and_then(Value::as_u64)!=Some(if matches!(r,Release::R22|Release::R23|Release::B){6}else{5}) {return Err("manifest_release_identity_invalid".into())}
 let list=m.get("files").and_then(Value::as_array).ok_or("manifest_files_missing")?;
 let expected_payload=match r{Release::A|Release::Legacy=>62,Release::Prior|Release::R8|Release::R20|Release::R21=>23,Release::R22|Release::R23|Release::B=>24};
 if list.len()!=expected_payload||m.get("file_count").and_then(Value::as_u64)!=Some(list.len() as u64)||files.len()!=expected_payload+1{return Err("manifest_file_count_mismatch".into())}
 if matches!(r,Release::R8|Release::R20|Release::R21|Release::R22|Release::R23|Release::B)&&m.get("runtime_payload_only").and_then(Value::as_bool)!=Some(true){return Err("runtime_payload_identity_invalid".into())}
 let mut seen=BTreeSet::new();
 for item in list{
  let name=item.get("path").and_then(Value::as_str).ok_or("manifest_entry_path_invalid")?;
  if !safe_path(name,false)||!seen.insert(name){return Err("manifest_duplicate_or_unsafe_path".into())}
  let bytes=files.get(name).ok_or("manifest_payload_missing")?;
  if item.get("size").and_then(Value::as_u64)!=Some(bytes.len()as u64)||
     item.get("sha256").and_then(Value::as_str)!=Some(hash(bytes).as_str()){return Err("manifest_digest_mismatch".into())}
 }
 if !files.keys().all(|name|name=="qa-manifest.json"||seen.contains(name.as_str())){return Err("unexpected_payload_file".into())}
 for name in ["bin/daiki-agent.exe","bin/daiki-readtools.exe","bin/daiki-screenhost.exe","bin/daiki-transfer.exe","bin/DaikiChromeBridge.exe"]{
  if !seen.contains(name){return Err(format!("required_binary_missing:{name}"))}
 }
 if matches!(r,Release::R22|Release::R23|Release::B) && !seen.contains("bin/daiki-desktop-control.exe"){return Err("desktop_controller_missing".into())}
 let flag=std::str::from_utf8(files.get("extension/test-commit-policy.js").ok_or("commit_policy_missing")?).map_err(|_|"commit_policy_invalid")?;
 if flag.trim()!="globalThis.DAIKI_GOOGLE_QA_ENABLED=false;"{return Err("unsafe_qa_commit_policy".into())}
 let chrome:Value=serde_json::from_slice(files.get("extension/manifest.json").ok_or("chrome_manifest_missing")?).map_err(|_|"chrome_manifest_invalid")?;
 if chrome.get("version").and_then(Value::as_str)!=Some("0.6.30")||chrome.get("manifest_version").and_then(Value::as_u64)!=Some(3){return Err("chrome_version_mismatch".into())}
 Ok(files)
}
fn no_reparse(path:&Path)->Result<(),String>{
 for ancestor in path.ancestors(){
  match fs::symlink_metadata(ancestor){
   Ok(m)=>{
    if m.file_type().is_symlink(){return Err("symlink_rejected".into())}
    #[cfg(windows)]{
     use std::os::windows::fs::MetadataExt;
     if m.file_attributes()&0x400!=0{return Err("reparse_point_rejected".into())}
    }
   },
   Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
   Err(_)=>return Err("path_metadata_error".into())
  }
 }
 Ok(())
}
fn root()->Result<PathBuf,String>{
 let base=PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("localappdata_unavailable")?).join("DaikiRemote2-Evaluation");
 no_reparse(&base)?;Ok(base)
}
fn verify_dir(dir:&Path,files:&BTreeMap<String,Vec<u8>>)->Result<(),String>{
 no_reparse(dir)?;
 let mut stack=vec![dir.to_path_buf()];let mut seen=BTreeSet::new();
 while let Some(folder)=stack.pop(){
  for item in fs::read_dir(&folder).map_err(|_|"installed_directory_unreadable")?{
   let item=item.map_err(|_|"installed_entry_unreadable")?;let path=item.path();
   no_reparse(&path)?;
   let rel=path.strip_prefix(dir).map_err(|_|"installed_path_invalid")?;
   let name=rel.to_str().ok_or("installed_unicode_path")?.replace('\\',"/");
   let kind=item.file_type().map_err(|_|"installed_kind_unreadable")?;
   if kind.is_dir(){
    if !safe_path(&name,true){return Err("installed_unexpected_directory".into())}
    stack.push(path);
   }else if kind.is_file(){
    if !safe_path(&name,false)||!seen.insert(name.clone()){return Err("installed_unexpected_file".into())}
    let expected=files.get(&name).ok_or("installed_extra_file")?;
    if item.metadata().map_err(|_|"installed_stat_failed")?.len()!=expected.len() as u64{return Err("installed_size_mismatch".into())}
    if hash(&fs::read(path).map_err(|_|"installed_read_failed")?)!=hash(expected){return Err("installed_digest_mismatch".into())}
   }else{return Err("installed_special_file".into())}
  }
 }
 if seen.len()!=files.len(){return Err("installed_file_count_mismatch".into())}
 Ok(())
}
// Verify the actual staged executable before changing the active pointer.
// The check uses temporary synthetic config, never the user's service identity,
// DPAPI token, browser state, network, or live CareerOps installation.
fn runtime_smoke(base:&Path,r:Release)->Result<(),String>{
 let dest=base.join(r.version());
 no_reparse(&dest)?;
 let exe=dest.join("bin").join("daiki-agent.exe");
 no_reparse(&exe)?;
 let nanos=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock_failed")?.as_nanos();
 let scratch=base.join(format!(".health-{}-{nanos}",std::process::id()));
 no_reparse(&scratch)?;
 fs::create_dir(&scratch).map_err(|_|"health_temp_create_failed")?;
 let test=(||->Result<(),String>{
  let jobs=scratch.join("jobs");
  fs::create_dir(&jobs).map_err(|_|"health_jobs_create_failed")?;
  let cfg=scratch.join("check.json");
  let body=json!({
   "Server":"https://qa.example.test",
   "DeviceId":"rust-640-native-qa",
   "AllowedRoots":[scratch.to_string_lossy()],
   "AllowedExecutables":[],
   "JobRoot":jobs.to_string_lossy(),
   "FileAccessMode":"workdir_only"
  });
  let data=serde_json::to_vec(&body).map_err(|_|"health_config_encode_failed")?;
  fs::write(&cfg,&data).map_err(|_|"health_config_write_failed")?;
  let mut child=Command::new(&exe).arg("--check-config").arg(&cfg)
    .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
    .spawn().map_err(|_|"health_process_launch_failed")?;
  let started=Instant::now();
  let status=loop{
   if let Some(status)=child.try_wait().map_err(|_|"health_process_status_failed")?{break status;}
   if started.elapsed()>Duration::from_secs(5){
    let _=child.kill();let _=child.wait();
    return Err("health_process_timeout".into());
   }
   thread::sleep(Duration::from_millis(40));
  };
  if !status.success(){return Err("health_process_failed".into())}
  let mut answer=Vec::new();
  let stdout=child.stdout.take().ok_or("health_stdout_missing")?;
  stdout.take(2049).read_to_end(&mut answer).map_err(|_|"health_stdout_failed")?;
  if answer.len()>2048||!std::str::from_utf8(&answer).is_ok_and(|s|s.starts_with("CONFIG_OK;")){
   return Err("health_unexpected_response".into());
  }
  Ok(())
 })();
 let cleanup=fs::remove_dir_all(&scratch);
 if test.is_ok()&&cleanup.is_err(){return Err("health_cleanup_failed".into())}
 test
}

fn install(base:&Path,r:Release)->Result<(),String>{
 let files=unpack(r)?;let dest=base.join(r.version());no_reparse(&dest)?;
 if dest.exists(){return verify_dir(&dest,&files)}
 let nanos=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock_failed")?.as_nanos();
 let temp=base.join(format!(".stage-{}-{nanos}",std::process::id()));
 no_reparse(&temp)?;
 fs::create_dir(&temp).map_err(|_|"stage_create_failed")?;
 let result=(||->Result<(),String>{
  for (name,bytes) in &files{
   let p=temp.join(name.replace('/',"\\"));
   let parent=p.parent().ok_or("stage_path_invalid")?;
   fs::create_dir_all(parent).map_err(|_|"stage_parent_failed")?;
   let mut f=OpenOptions::new().write(true).create_new(true).open(p).map_err(|_|"stage_file_create_failed")?;
   f.write_all(bytes).and_then(|_|f.sync_all()).map_err(|_|"stage_write_failed")?;
  }
  verify_dir(&temp,&files)?;
  fs::rename(&temp,&dest).map_err(|_|"stage_atomic_rename_failed")?;
  verify_dir(&dest,&files)
 })();
 if result.is_err(){let _=fs::remove_dir_all(&temp); }
 result
}
struct Lock{file:File}
impl Lock{
 fn new(base:&Path)->Result<Self,String>{
  let p=base.join(".install.lock");no_reparse(&p)?;
  // A persistent lock-file plus an OS-owned exclusive lock survives crashes safely:
  // abnormal process termination releases the OS lock, not the filesystem name.
  let f=OpenOptions::new().create(true).read(true).write(true).open(&p).map_err(|_|"update_lock_open_failed")?;
  f.try_lock().map_err(|_|"update_lock_busy")?;
  Ok(Self{file:f})
 }
}
impl Drop for Lock{fn drop(&mut self){let _=self.file.unlock();}}
fn decode_pointer(bytes:&[u8])->Result<Release,String>{
 let data:Value=serde_json::from_slice(bytes).map_err(|_|"pointer_invalid")?;
 for r in [Release::A,Release::Legacy,Release::Prior,Release::R8,Release::R20,Release::R21,Release::R22,Release::R23,Release::B]{if data==r.state(){return Ok(r)}}
 Err("pointer_untrusted".into())
}
fn read_pointer(base:&Path,name:&str)->Result<Option<Release>,String>{
 let p=base.join(name);no_reparse(&p)?;
 if !p.exists(){return Ok(None)}
 let f=File::open(p).map_err(|_|"pointer_open_failed")?;
 let mut bytes=Vec::new();f.take(1025).read_to_end(&mut bytes).map_err(|_|"pointer_read_failed")?;
 if bytes.len()>1024{return Err("pointer_size_limit".into())}
 decode_pointer(&bytes).map(Some)
}
fn replace_atomically(src:&Path,dest:&Path)->Result<(),String>{
 #[cfg(windows)]{
  use std::os::windows::ffi::OsStrExt;
  use windows_sys::Win32::Storage::FileSystem::{MoveFileExW,MOVEFILE_REPLACE_EXISTING,MOVEFILE_WRITE_THROUGH};
  let a:Vec<u16>=src.as_os_str().encode_wide().chain(Some(0)).collect();
  let b:Vec<u16>=dest.as_os_str().encode_wide().chain(Some(0)).collect();
  let ok=unsafe{MoveFileExW(a.as_ptr(),b.as_ptr(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)};
  if ok==0{return Err("atomic_activation_failed".into())}
  Ok(())
 }
 #[cfg(not(windows))]{fs::rename(src,dest).map_err(|_|"atomic_activation_failed".into())}
}
fn write_pointer(base:&Path,name:&str,r:Release)->Result<(),String>{
 let dest=base.join(name);no_reparse(&dest)?;
 let nanos=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock_failed")?.as_nanos();
 let temp=base.join(format!(".pointer-{}-{nanos}.tmp",std::process::id()));
 let mut f=OpenOptions::new().create_new(true).write(true).open(&temp).map_err(|_|"pointer_temp_failed")?;
 let data=serde_json::to_vec(&r.state()).map_err(|_|"pointer_serialization_failed")?;
 f.write_all(&data).and_then(|_|f.sync_all()).map_err(|_|"pointer_write_failed")?;drop(f);
 let result=replace_atomically(&temp,&dest);
 if result.is_err(){let _=fs::remove_file(&temp); }
 result
}
fn activate(base:&Path,r:Release)->Result<(),String>{
 no_reparse(base)?;fs::create_dir_all(base).map_err(|_|"evaluation_root_failed")?;
 let _lock=Lock::new(base)?;
 let current=read_pointer(base,"active.json")?;
 if let Some(current)=current{verify_dir(&base.join(current.version()),&unpack(current)?)?}
 install(base,r)?;
 runtime_smoke(base,r)?;
 if current==Some(r){return Ok(())}
 if let Some(c)=current{write_pointer(base,"previous.json",c)?}
 write_pointer(base,"active.json",r)
}
// Automatic preview update only: target B is embedded and SHA-256 pinned.
// Missing or tampered active installations fail closed; no network, SCM, or browser access.
fn update_preview(base:&Path)->Result<bool,String>{
 let current=status(base)?;
 if current==Release::B{return Ok(false)}
 if !matches!(current,Release::A|Release::Legacy|Release::Prior|Release::R8|Release::R20|Release::R21|Release::R22|Release::R23){return Err("update_from_unknown_release".into())}
 activate(base,Release::B)?;
 if status(base)?!=Release::B{return Err("update_verification_failed".into())}
 Ok(true)
}
fn rollback(base:&Path)->Result<(),String>{
 no_reparse(base)?;let _lock=Lock::new(base)?;
 let current=read_pointer(base,"active.json")?.ok_or("active_release_missing")?;
 let prev=read_pointer(base,"previous.json")?.ok_or("previous_release_missing")?;
 if current==prev{return Err("already_on_predecessor".into())}
 verify_dir(&base.join(current.version()),&unpack(current)?)?;
 verify_dir(&base.join(prev.version()),&unpack(prev)?)?;
 write_pointer(base,"active.json",prev)?;
 write_pointer(base,"previous.json",current)
}
fn status(base:&Path)->Result<Release,String>{
 no_reparse(base)?;
 let active=read_pointer(base,"active.json")?.ok_or("active_release_missing")?;
 verify_dir(&base.join(active.version()),&unpack(active)?)?;
 Ok(active)
}
fn selftest()->Result<(),String>{
 let nanos=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock_failed")?.as_nanos();
 let base=env::temp_dir().join(format!("daiki-v2-installer-qa-{}-{nanos}",std::process::id()));
 no_reparse(&base)?;
 fs::create_dir(&base).map_err(|_|"qa_root_create_failed")?;
 let result=(||->Result<(),String>{
  activate(&base,Release::A)?;if status(&base)?!=Release::A{return Err("qa_initial_activation_failed".into())}
  activate(&base,Release::A)?;if status(&base)?!=Release::A{return Err("qa_idempotent_activation_failed".into())}
  if !update_preview(&base)?||status(&base)?!=Release::B{return Err("qa_auto_update_failed".into())}
  if update_preview(&base)?||status(&base)?!=Release::B{return Err("qa_repeated_update_not_idempotent".into())}
  rollback(&base)?;if status(&base)?!=Release::A{return Err("qa_rollback_failed".into())}
  rollback(&base)?;if status(&base)?!=Release::B{return Err("qa_reverse_rollback_failed".into())}
  let file=base.join(B_VERSION).join("bin").join("daiki-agent.exe");
  let original=fs::read(&file).map_err(|_|"qa_fixture_read_failed")?;
  fs::write(&file,b"tampered").map_err(|_|"qa_fixture_tamper_failed")?;
  if status(&base).is_ok()||activate(&base,Release::A).is_ok()||update_preview(&base).is_ok(){return Err("qa_tamper_not_rejected".into())}
  fs::write(&file,original).map_err(|_|"qa_fixture_restore_failed")?;
  if status(&base)?!=Release::B{return Err("qa_restore_verification_failed".into())}
  fs::write(base.join(B_VERSION).join("unexpected.txt"),b"unexpected").map_err(|_|"qa_extra_file_failed")?;
  if status(&base).is_ok(){return Err("qa_extra_file_accepted".into())}
  fs::remove_file(base.join(B_VERSION).join("unexpected.txt")).map_err(|_|"qa_extra_cleanup_failed")?;
  let guard=Lock::new(&base)?;
  if activate(&base,Release::B).is_ok(){return Err("qa_reentrant_lock_not_rejected".into())}
  drop(guard);
  // Reopening an existing lock-file must succeed after release or process crash.
  // File presence is not itself a lock, unlike the previous create_new design.
  if !base.join(".install.lock").is_file(){return Err("qa_lock_file_not_persistent".into())}
  let repeat=Lock::new(&base)?;
  if Lock::new(&base).is_ok(){return Err("qa_reacquired_lock_not_exclusive".into())}
  drop(repeat);
  let recovered=Lock::new(&base)?;
  drop(recovered);
  if !safe_path("bin/daiki-agent.exe",false)||safe_path("bin/../malware.exe",false)||safe_path("C:\\evil",false)||safe_path("source/CON.rs",false){return Err("qa_path_validation_failed".into())}
  // Exercise migration from the already installed R2 preview without touching production.
  let previous=base.join("qa-legacy-preview");fs::create_dir(&previous).map_err(|_|"qa_legacy_root_failed")?;
  activate(&previous,Release::Legacy)?;
  if !update_preview(&previous)?||status(&previous)?!=Release::B{return Err("qa_legacy_update_failed".into())}
  rollback(&previous)?;
  if status(&previous)?!=Release::Legacy{return Err("qa_legacy_rollback_failed".into())}
  // The real HP evaluation pointer is R5. Verify upgrading and rolling back
  // its exact SHA-256-pinned archive, not a guessed or untrusted version.
  let r5=base.join("qa-r5-preview");fs::create_dir(&r5).map_err(|_|"qa_prior_root_failed")?;
  activate(&r5,Release::Prior)?;
  if !update_preview(&r5)?||status(&r5)?!=Release::B{return Err("qa_prior_update_failed".into())}
  runtime_smoke(&r5,Release::B)?;
  rollback(&r5)?;
  if status(&r5)?!=Release::Prior{return Err("qa_prior_rollback_failed".into())}
  runtime_smoke(&r5,Release::Prior)?;
  // R8 is the current HP evaluation release. Preserve exact upgrade/rollback compatibility.
  let r8=base.join("qa-r8-preview");fs::create_dir(&r8).map_err(|_|"qa_r8_root_failed")?;
  activate(&r8,Release::R8)?;
  if !update_preview(&r8)?||status(&r8)?!=Release::B{return Err("qa_r8_update_failed".into())}
  runtime_smoke(&r8,Release::B)?;
  rollback(&r8)?;
  if status(&r8)?!=Release::R8{return Err("qa_r8_rollback_failed".into())}
  runtime_smoke(&r8,Release::R8)?;
  let r20=base.join("qa-r20-preview");fs::create_dir(&r20).map_err(|_|"qa_r20_root_failed")?;
  activate(&r20,Release::R20)?;
  if !update_preview(&r20)?||status(&r20)?!=Release::B{return Err("qa_r20_update_failed".into())}
  runtime_smoke(&r20,Release::B)?;
  rollback(&r20)?;
  if status(&r20)?!=Release::R20{return Err("qa_r20_rollback_failed".into())}
  runtime_smoke(&r20,Release::R20)?;
  let r21=base.join("qa-r21-preview");fs::create_dir(&r21).map_err(|_|"qa_r21_root_failed")?;
  activate(&r21,Release::R21)?;
  if !update_preview(&r21)?||status(&r21)?!=Release::B{return Err("qa_r21_update_failed".into())}
  runtime_smoke(&r21,Release::B)?;
  rollback(&r21)?;
  if status(&r21)?!=Release::R21{return Err("qa_r21_rollback_failed".into())}
  runtime_smoke(&r21,Release::R21)?;
  let r22=base.join("qa-r22-preview");fs::create_dir(&r22).map_err(|_|"qa_r22_root_failed")?;
  activate(&r22,Release::R22)?;
  if !update_preview(&r22)?||status(&r22)?!=Release::B{return Err("qa_r22_update_failed".into())}
  runtime_smoke(&r22,Release::B)?;
  rollback(&r22)?;
  if status(&r22)?!=Release::R22{return Err("qa_r22_rollback_failed".into())}
  runtime_smoke(&r22,Release::R22)?;
  let r23=base.join("qa-r23-preview");fs::create_dir(&r23).map_err(|_|"qa_r23_root_failed")?;
  activate(&r23,Release::R23)?;
  if !update_preview(&r23)?||status(&r23)?!=Release::B{return Err("qa_r23_update_failed".into())}
  runtime_smoke(&r23,Release::B)?;
  rollback(&r23)?;
  if status(&r23)?!=Release::R23{return Err("qa_r23_rollback_failed".into())}
  runtime_smoke(&r23,Release::R23)?;
  Ok(())
 })();
 let _=fs::remove_dir_all(&base);
 result?;
 println!("SELFTEST_PASS upgrade=true rollback=true reverse_rollback=true tamper_rejected=true extra_file_rejected=true concurrent_activation_rejected=true auto_update=true idempotent=true");
 Ok(())
}
fn run()->Result<(),String>{
 let args:Vec<String>=env::args().skip(1).collect();
 match args.as_slice(){
  [arg] if arg=="--verify"=>{
   for r in [Release::A,Release::Legacy,Release::Prior,Release::R8,Release::R20,Release::R21,Release::R22,Release::R23,Release::B]{let files=unpack(r)?;println!("ARCHIVE_VERIFIED {} files={} sha256={}",r.version(),files.len(),r.pin())}
  }
  [arg] if arg=="--selftest"=>selftest()?,
  [arg,version] if arg=="--install-preview"=>{
   let r=if version==A_VERSION{Release::A}else if version==LEGACY_VERSION{Release::Legacy}else if version==PRIOR_VERSION{Release::Prior}else if version==R8_VERSION{Release::R8}else if version==R20_VERSION{Release::R20}else if version==R21_VERSION{Release::R21}else if version==R22_VERSION{Release::R22}else if version==R23_VERSION{Release::R23}else if version==B_VERSION{Release::B}else{return Err("version_not_pinned".into())};
   let base=root()?;activate(&base,r)?;
   println!("PREVIEW_ACTIVE {} root={} production_changed=false",r.version(),base.display());
  }
  [arg] if arg=="--update-preview"=>{
   let base=root()?;
   let changed=update_preview(&base)?;
   println!("PREVIEW_AUTO_UPDATE_VERIFIED {} updated={} root={} production_changed=false",B_VERSION,changed,base.display());
  }
  [arg] if arg=="--healthcheck-preview"=>{
   let base=root()?;let r=status(&base)?;
   runtime_smoke(&base,r)?;
   println!("PREVIEW_RUNTIME_HEALTH_PASS {} root={} production_changed=false",r.version(),base.display());
  }
  [arg] if arg=="--status"=>{
   let base=root()?;let r=status(&base)?;
   let previous=read_pointer(&base,"previous.json")?.map(|p|p.version()).unwrap_or("none");
   println!("PREVIEW_VERIFIED {} previous={} root={}",r.version(),previous,base.display());
  }
  [arg] if arg=="--rollback-preview"=>{
   let base=root()?;rollback(&base)?;let r=status(&base)?;
   println!("PREVIEW_ROLLBACK_VERIFIED {} root={}",r.version(),base.display());
  }
  _=>return Err("Usage: --verify | --selftest | --install-preview RELEASE | --update-preview | --healthcheck-preview | --status | --rollback-preview".into())
 }
 Ok(())
}
fn main(){if let Err(e)=run(){eprintln!("DAIKI_INSTALLER_ERROR {e}");std::process::exit(1)}}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn malicious_paths_denied(){for n in ["../x","bin/../x","bin//x","C:\\abs","bin/CON.txt","/absolute","bin/aux","source/x."]{assert!(!safe_path(n,false),"{n}")}}
 #[test]fn normal_paths_accepted(){for n in ["bin/DaikiChromeBridge.exe","source/crates/daiki-agent/src/main.rs","extension/manifest.json","qa-manifest.json"]{assert!(safe_path(n,false),"{n}")}}
 #[test]fn current_archives_pinned(){assert_eq!(unpack(Release::A).unwrap().len(),63);assert_eq!(unpack(Release::Legacy).unwrap().len(),63);assert_eq!(unpack(Release::Prior).unwrap().len(),24);assert_eq!(unpack(Release::R8).unwrap().len(),24);assert_eq!(unpack(Release::R20).unwrap().len(),24);assert_eq!(unpack(Release::R21).unwrap().len(),24);assert_eq!(unpack(Release::R22).unwrap().len(),25);assert_eq!(unpack(Release::R23).unwrap().len(),25);assert_eq!(unpack(Release::B).unwrap().len(),25)}
}