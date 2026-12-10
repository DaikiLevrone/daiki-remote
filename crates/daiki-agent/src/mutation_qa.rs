//! Local QA file mutations. Never registered in the production service.
use daiki_contract::{AgentConfig,AllowedRoots};
use serde_json::Value;
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf,Component},sync::atomic::{AtomicU64,Ordering},os::windows::{io::AsRawHandle,ffi::OsStrExt}};
use windows_sys::Win32::{Foundation::HANDLE,Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION,MoveFileExW,MOVEFILE_REPLACE_EXISTING,MOVEFILE_WRITE_THROUGH}};
const COPY_LIMIT:u64=64*1024*1024;
fn str_arg<'a>(a:&'a Value,k:&str)->Result<&'a str,String>{a.get(k).and_then(Value::as_str).ok_or_else(||format!("missing_{k}"))}
pub(super) fn human(p:&Path)->String{let s=p.to_string_lossy();s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()}
fn within(p:&Path,r:&Path)->bool{let a=human(p).to_lowercase();let b=human(r).to_lowercase();a==b||a.strip_prefix(&b).is_some_and(|x|x.starts_with('\\'))}
fn safe_name(n:&str)->bool{
 let base=n.split('.').next().unwrap_or("").to_ascii_uppercase();
 !n.is_empty()&&!n.ends_with(['.',' '])&&!n.contains([':', '\\','/','\0','*','?','"','<','>','|'])&&
 !["CON","PRN","AUX","NUL","COM1","COM2","COM3","COM4","COM5","COM6","COM7","COM8","COM9","LPT1","LPT2","LPT3","LPT4","LPT5","LPT6","LPT7","LPT8","LPT9"].contains(&base.as_str())
}
pub(super) fn path_check(cfg:&AgentConfig,guard:&AllowedRoots,input:&str,allow_missing:bool)->Result<PathBuf,String>{
 let p=Path::new(input);
 if !p.is_absolute()||input.starts_with(r"\\")||input.contains('/')||input.split('\\').any(|x|x==".."||x=="."){return Err("invalid_mutation_path".into());}
 for c in p.components(){if let Component::Normal(n)=c{if !n.to_str().is_some_and(safe_name){return Err("invalid_mutation_path".into());}}}
 let target=match fs::symlink_metadata(p){
  Ok(_)=>guard.check_existing(p)?,
  Err(e) if e.kind()==std::io::ErrorKind::NotFound&&allow_missing=>{
   let parent=p.parent().ok_or("invalid_parent")?;
   let safe=guard.check_existing(parent)?;
   if !safe.is_dir(){return Err("invalid_parent".into());}
   safe.join(p.file_name().ok_or("invalid_filename")?)
  },
  Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Err("file_not_found".into()),
  Err(_)=>return Err("mutation_metadata_failed".into())
 };
 let jobs=fs::canonicalize(&cfg.job_root).map_err(|_|"job_root_unavailable")?;
 // QA mutation must never affect internal job state or configured roots.
 if within(&target,&jobs)||guard.roots().iter().any(|r|human(r).eq_ignore_ascii_case(&human(&target))){return Err("protected_mutation_path".into());}
 Ok(target)
}
pub(super) fn regular(p:&Path)->Result<File,String>{
 let f=File::open(p).map_err(|_|"file_open_failed")?;
 if !f.metadata().map_err(|_|"file_metadata_failed")?.is_file(){return Err("regular_file_required".into());}
 let mut info=BY_HANDLE_FILE_INFORMATION::default();
 if unsafe{GetFileInformationByHandle(f.as_raw_handle() as HANDLE,&mut info)}==0{return Err("file_identity_failed".into());}
 if info.nNumberOfLinks!=1{return Err("hardlink_rejected".into());}
 if info.dwFileAttributes&0x400!=0{return Err("reparse_point_rejected".into());}
 Ok(f)
}
fn wide(p:&Path)->Vec<u16>{p.as_os_str().encode_wide().chain(Some(0)).collect()}
pub(super) fn rename(a:&Path,b:&Path,replace:bool)->Result<(),String>{
 let flags=MOVEFILE_WRITE_THROUGH|if replace{MOVEFILE_REPLACE_EXISTING}else{0};
 if unsafe{MoveFileExW(wide(a).as_ptr(),wide(b).as_ptr(),flags)}==0{return Err("atomic_move_failed".into());}
 Ok(())
}
pub(super) fn temp(p:&Path)->Result<(PathBuf,File),String>{
 static NEXT:AtomicU64=AtomicU64::new(0);
 let parent=p.parent().ok_or("invalid_parent")?;
 for _ in 0..32{
  let t=parent.join(format!(".daiki-qa-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
  match OpenOptions::new().create_new(true).write(true).open(&t){Ok(f)=>return Ok((t,f)),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(_)=>return Err("temp_create_failed".into())}
 }
 Err("temp_name_exhausted".into())
}
fn atomic_write(p:&Path,bytes:&[u8])->Result<(),String>{
 let(t,mut f)=temp(p)?;
 let result=(||->Result<(),String>{f.write_all(bytes).map_err(|_|"write_failed")?;f.sync_all().map_err(|_|"sync_failed")?;drop(f);rename(&t,p,true)})();
 if result.is_err(){let _=fs::remove_file(&t);}result
}
fn text_extension(p:&Path)->bool{!["docx","xlsx","xlsm","xls","pdf"].contains(&p.extension().and_then(|v|v.to_str()).unwrap_or("").to_ascii_lowercase().as_str())}
fn read_limited(p:&Path,limit:u64)->Result<Vec<u8>,String>{
 let f=regular(p)?;if f.metadata().map_err(|_|"file_metadata_failed")?.len()>limit{return Err("file_size_limit".into());}
 let mut b=Vec::new();f.take(limit+1).read_to_end(&mut b).map_err(|_|"file_read_failed")?;
 if b.len() as u64>limit{return Err("file_size_limit".into());}Ok(b)
}
pub(crate) fn dispatch(cfg:&AgentConfig,g:&AllowedRoots,op:&str,a:&Value)->Result<String,String>{
 match op{
 "create_directory"=>{
  let p=path_check(cfg,g,str_arg(a,"path")?,true)?;
  match fs::create_dir(&p){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists&&p.is_dir()=>{},Err(_)=>return Err("directory_create_failed".into())}
  Ok(human(&p))
 },
 "write_file"=>{
  let p=path_check(cfg,g,str_arg(a,"path")?,true)?;
  if !text_extension(&p){
   if matches!(p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),"docx"|"xlsx"){return super::office_qa::dispatch(cfg,g,op,a);}
   return Err("office_write_not_yet_migrated".into());
  }
  let c=str_arg(a,"content")?;if c.len()>65536{return Err("write_size_limit".into());}
  let mode=a.get("mode").and_then(Value::as_str).unwrap_or("rewrite");
  if p.exists(){regular(&p)?;}
  match mode{
   "rewrite"=>atomic_write(&p,c.as_bytes())?,
   "append"=>{
    // Preserve the existing file on failure; append remains bounded in QA.
    let(t,mut out)=temp(&p)?;
    let result=(||->Result<(),String>{
     if p.exists(){
      let mut f=regular(&p)?;
      let limit=COPY_LIMIT-c.len() as u64;
      if f.metadata().map_err(|_|"file_metadata_failed")?.len()>limit{return Err("file_size_limit".into());}
      let n=std::io::copy(&mut Read::by_ref(&mut f).take(limit+1),&mut out).map_err(|_|"copy_failed")?;
      if n>limit{return Err("file_size_limit".into());}
     }
     out.write_all(c.as_bytes()).map_err(|_|"write_failed")?;
     out.sync_all().map_err(|_|"sync_failed")?;drop(out);rename(&t,&p,true)
    })();
    if result.is_err(){let _=fs::remove_file(&t);}result?;
   },
   _=>return Err("invalid_write_mode".into())
  }
  Ok(format!("written={};mode={mode};bytes={}",human(&p),c.len()))
 },
 "edit_block"=>{
  let p=path_check(cfg,g,a.get("file_path").or_else(||a.get("path")).and_then(Value::as_str).ok_or("missing_file_path")?,false)?;
  if !text_extension(&p){
   if matches!(p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),"docx"|"xlsx"|"xlsm"){return super::office_qa::dispatch(cfg,g,op,a);}
   return Err("office_edit_not_yet_migrated".into());
  }
  let old=str_arg(a,"old_string")?;let new=str_arg(a,"new_string")?;
  if old.is_empty()||old.len()>50000||new.len()>50000{return Err("invalid_edit".into());}
  let count=a.get("expected_replacements").map(|v|v.as_u64().filter(|n|(1..=100).contains(n)).ok_or("invalid_expected_replacements")).transpose()?.unwrap_or(1);
  let bytes=read_limited(&p,1048576)?;
  let had_bom=bytes.starts_with(&[0xef,0xbb,0xbf]);
  let original=std::str::from_utf8(if had_bom{&bytes[3..]}else{&bytes}).map_err(|_|"invalid_utf8")?;
  let found=original.matches(old).take(count as usize+1).count();
  if found!=count as usize{return Err(format!("expected_{count}_found_{found}"));}
  let size=original.len().saturating_sub(found*old.len()).saturating_add(found*new.len());
  if size>8*1024*1024{return Err("edit_output_limit".into());}
  let replacement=if count==1 && original.len()<=daiki_contract::text_patch_v2::MAX_PATCH_BYTES{
   daiki_contract::text_patch_v2::plan_patch(original,original,&[daiki_contract::text_patch_v2::Edit{old,new}])
     .map_err(|e|e.code().to_string())?
  }else{original.replace(old,new)};
  let mut updated=Vec::with_capacity(replacement.len()+if had_bom{3}else{0});
  if had_bom{updated.extend_from_slice(&[0xef,0xbb,0xbf]);}
  updated.extend_from_slice(replacement.as_bytes());
  if read_limited(&p,1048576)?!=bytes{return Err("stale_snapshot".into());}
  atomic_write(&p,&updated)?;
  Ok(format!("edit_ok={}",human(&p)))
 },
 "copy_file"|"move_file"=>{
  let src=path_check(cfg,g,str_arg(a,"source")?,false)?;
  let dst=path_check(cfg,g,str_arg(a,"destination")?,true)?;
  if dst.exists(){return Err("destination_exists".into());}
  let mut f=regular(&src)?;
  if op=="move_file"{drop(f);rename(&src,&dst,false)?;return Ok(format!("moved={}",human(&dst)));}
  if f.metadata().map_err(|_|"file_metadata_failed")?.len()>COPY_LIMIT{return Err("copy_size_limit".into());}
  let(t,mut out)=temp(&dst)?;
  let result=(||->Result<(),String>{
   let n=std::io::copy(&mut Read::by_ref(&mut f).take(COPY_LIMIT+1),&mut out).map_err(|_|"copy_failed")?;
   if n>COPY_LIMIT{return Err("copy_size_limit".into());}
   out.sync_all().map_err(|_|"sync_failed")?;drop(out);rename(&t,&dst,false)
  })();
  if result.is_err(){let _=fs::remove_file(&t);}result?;
  Ok(format!("copied={}",human(&dst)))
 },
 "delete_file"=>{
  let p=path_check(cfg,g,str_arg(a,"path")?,false)?;let f=regular(&p)?;drop(f);
  fs::remove_file(&p).map_err(|_|"delete_failed")?;Ok(format!("deleted={}",human(&p)))
 },
 _=>Err("unknown_or_disabled_operation".into())
 }
}

#[cfg(test)]
mod v2_edit_integration_tests{
 use super::*;
 use serde_json::json;
 fn fixture()->(AgentConfig,AllowedRoots,PathBuf){
  let id=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root=std::env::temp_dir().join(format!("daiki-v2-mutation-{}-{}",std::process::id(),id));
  let jobs=root.join("jobs");
  fs::create_dir_all(&jobs).unwrap();
  let cfg=AgentConfig{
   server:"https://qa.example.test".into(),device_id:"hp-v2-qa".into(),
   allowed_roots:vec![root.clone()],allowed_executables:vec![],
   job_root:jobs,file_access_mode:"workdir_only".into()
  };
  let guard=AllowedRoots::from_config(&cfg).unwrap();
  (cfg,guard,root)
 }
 #[test]
 fn preserves_utf8_bom_on_authorized_edit(){
  let (cfg,guard,root)=fixture();let file=root.join("fixture.txt");
  fs::write(&file,b"\xef\xbb\xbfline=1\r\n").unwrap();
  let reply=dispatch(&cfg,&guard,"edit_block",&json!({"file_path":file.to_str().unwrap(),"old_string":"line=1","new_string":"line=42"}));
  assert!(reply.is_ok(),"{reply:?}");
  assert_eq!(fs::read(&file).unwrap(),b"\xef\xbb\xbfline=42\r\n");
  fs::remove_dir_all(root).unwrap();
 }
 #[test]
 fn ambiguous_match_never_mutates_the_file(){
  let (cfg,guard,root)=fixture();let file=root.join("fixture.txt");
  fs::write(&file,b"aaa").unwrap();
  let reply=dispatch(&cfg,&guard,"edit_block",&json!({"file_path":file.to_str().unwrap(),"old_string":"aa","new_string":"x"}));
  assert_eq!(reply.unwrap_err(),"patch_ambiguous_match");
  assert_eq!(fs::read(&file).unwrap(),b"aaa");
  fs::remove_dir_all(root).unwrap();
 }
 #[test]
 fn large_file_retains_legacy_edit_support(){
  let (cfg,guard,root)=fixture();let file=root.join("fixture.txt");
  let input=format!("{}NEEDLE","x".repeat(65_537));fs::write(&file,&input).unwrap();
  let reply=dispatch(&cfg,&guard,"edit_block",&json!({"file_path":file.to_str().unwrap(),"old_string":"NEEDLE","new_string":"PATCHED"}));
  assert!(reply.is_ok(),"{reply:?}");
  let result=fs::read_to_string(&file).unwrap();
  assert!(result.ends_with("PATCHED"));assert_eq!(result.len(),65_537+7);
  fs::remove_dir_all(root).unwrap();
 }
}
