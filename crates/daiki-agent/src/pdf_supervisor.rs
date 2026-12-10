//! Opt-in PDF candidate: same authorized read_file route, isolated parser process.
//! No general execution interface, no file paths or credentials in worker input.
use daiki_contract::AllowedRoots;
use serde_json::{json,Value};
use std::{fs::File,io::{self,Read,Write},mem::size_of,os::windows::{io::AsRawHandle,process::CommandExt},
 path::Path,process::{Child,Command,Stdio},thread,time::{Duration,Instant}};
use windows_sys::Win32::{Foundation::{CloseHandle,HANDLE},System::JobObjects::{
 AssignProcessToJobObject,CreateJobObjectW,SetInformationJobObject,
 JobObjectExtendedLimitInformation,JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
 JOB_OBJECT_LIMIT_ACTIVE_PROCESS,JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,JOB_OBJECT_LIMIT_PROCESS_MEMORY}};
const INPUT_LIMIT:u64=16*1024*1024;
const HEADER_LIMIT:usize=8192;
const TEXT_LIMIT:usize=60000;
const WIRE_LIMIT:u64=400000;
const WORKER_MEMORY:usize=128*1024*1024;
const DEADLINE:Duration=Duration::from_secs(10);
pub(super) struct Job(HANDLE);
impl Job{
pub(super) fn new()->Result<Self,String>{
  let handle=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
  if handle.is_null(){return Err("pdf_job_create_failed".into());}
  let job=Self(handle);
  let mut info=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
  info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_ACTIVE_PROCESS|JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE|JOB_OBJECT_LIMIT_PROCESS_MEMORY;
  info.BasicLimitInformation.ActiveProcessLimit=1;
  info.ProcessMemoryLimit=WORKER_MEMORY;
  if unsafe{SetInformationJobObject(job.0,JobObjectExtendedLimitInformation,
     (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)}==0{
   return Err("pdf_job_limits_failed".into());
  }
  Ok(job)
 }
pub(super) fn attach(&self,child:&Child)->Result<(),String>{
  if unsafe{AssignProcessToJobObject(self.0,child.as_raw_handle() as HANDLE)}==0{return Err("pdf_job_attach_failed".into());}
  Ok(())
 }
}
impl Drop for Job{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
fn page_options(args:&Value)->Result<(i64,usize),String>{
 if !args.is_object(){return Err("invalid_arguments".into());}
 let offset=args.get("offset").map(|v|v.as_i64().ok_or("invalid_offset")).transpose()?.unwrap_or(0);
 let length=args.get("length").map(|v|v.as_u64().filter(|v|(1..=25).contains(v)).ok_or("invalid_length")).transpose()?.unwrap_or(25) as usize;
 Ok((offset,length))
}
pub fn read_authorized(guard:&AllowedRoots,args:&Value)->Result<String,String>{
 let (offset,length)=page_options(args)?;
 let input=args.get("path").and_then(Value::as_str).ok_or("missing_path")?;
 let path=guard.check_existing(Path::new(input))?;
 let name=path.file_name().and_then(|v|v.to_str()).ok_or("invalid_pdf_name")?;
 if name.len()>512{return Err("invalid_pdf_name".into());}
 let file=File::open(&path).map_err(|_|"pdf_open_failed")?;
 let meta=file.metadata().map_err(|_|"pdf_stat_failed")?;
 if !meta.is_file()||meta.len()>INPUT_LIMIT{return Err("pdf_input_limit".into());}
 let mut data=Vec::new();
 file.take(INPUT_LIMIT+1).read_to_end(&mut data).map_err(|_|"pdf_read_failed")?;
 if data.len() as u64>INPUT_LIMIT{return Err("pdf_input_limit".into());}
 if !data.starts_with(b"%PDF-"){return Err("pdf_invalid_header".into());}
 let header=serde_json::to_vec(&json!({"name":name,"offset":offset,"length":length})).map_err(|_|"pdf_header_encode")?;
 if header.len()>HEADER_LIMIT{return Err("pdf_header_limit".into());}
 let job=Job::new()?;
 let exe=std::env::current_exe().map_err(|_|"pdf_worker_path")?;
 let mut command=Command::new(exe);
 command.arg("--pdf-worker").env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x08000000);
 if let Some(root)=std::env::var_os("SystemRoot"){command.env("SystemRoot",root);}
 let mut child=command.spawn().map_err(|_|"pdf_worker_spawn")?;
 // Worker blocks on its stdin header; no document bytes are sent before
 // all resource limits are applied. Refuse parsing if job attachment fails.
 if let Err(e)=job.attach(&child){let _=child.kill();let _=child.wait();return Err(e);}
 let mut stdin=child.stdin.take().unwrap();
 let stdout=child.stdout.take().unwrap();
 let writer=thread::spawn(move||->io::Result<()>{
  stdin.write_all(&(header.len() as u32).to_le_bytes())?;
  stdin.write_all(&header)?;stdin.write_all(&data)?;Ok(())
 });
 let reader=thread::spawn(move||->io::Result<Vec<u8>>{
  let mut data=Vec::new();stdout.take(WIRE_LIMIT+1).read_to_end(&mut data)?;Ok(data)
 });
 let started=Instant::now();
 let status=loop{
  match child.try_wait(){
   Ok(Some(status))=>break Ok(status),
   Ok(None) if started.elapsed()<DEADLINE=>thread::sleep(Duration::from_millis(20)),
   Ok(None)=>break Err("pdf_worker_timeout"),
   Err(_)=>break Err("pdf_worker_wait_failed"),
  }
 };
 // Close job before joining pipes so a timed-out or failed worker cannot
 // leave an inherited pipe or process running. No extra child is permitted.
 drop(job);
 let _=child.wait();
 let written=writer.join().map_err(|_|"pdf_writer_thread")?;
 let bytes=reader.join().map_err(|_|"pdf_reader_thread")?.map_err(|_|"pdf_worker_read")?;
 let status=status.map_err(str::to_owned)?;
 if !status.success(){return Err("pdf_worker_failed_or_resource_limit".into());}
 written.map_err(|_|"pdf_worker_write")?;
 if bytes.len() as u64>WIRE_LIMIT{return Err("pdf_worker_output_limit".into());}
 let result:Value=serde_json::from_slice(&bytes).map_err(|_|"pdf_worker_invalid_response")?;
 match (result.get("result").and_then(Value::as_str),result.get("error").and_then(Value::as_str)){
  (Some(text),None) if text.len()<=TEXT_LIMIT=>Ok(text.to_owned()),
  (None,Some(error)) if error.len()<=128=>Err(error.to_owned()),
  _=>Err("pdf_worker_invalid_response".into())
 }
}
fn parse(bytes:&[u8],name:&str,offset:i64,length:usize)->Result<String,String>{
 if !bytes.starts_with(b"%PDF-"){return Err("pdf_invalid_header".into());}
 let doc=lopdf::Document::load_mem(bytes).map_err(|_|"pdf_parse_failed")?;
 if doc.is_encrypted(){return Err("pdf_encrypted".into());}
 let pages=doc.get_pages();let total=pages.len();
 if total>10000{return Err("pdf_page_limit".into());}
 let from=if offset<0{total.saturating_sub(offset.unsigned_abs().min(total as u64) as usize)}else{(offset as u64).min(total as u64) as usize};
 let mut output=format!("PDF file: {name} ({total} pages)\n");
 let marker="\n[Output truncated at 60 KiB; narrow offset/length]\n";
 for (&page,_) in pages.iter().skip(from).take(length){
  let text=doc.extract_text(&[page]).map_err(|_|"pdf_text_extract_failed")?;
  let text=text.trim();
  let content=if text.is_empty(){"[No extractable text on this page; it may be scanned or image-only.]"}else{text};
  let section=format!("\n<!-- Page: {page} -->\n{content}\n");
  if output.len().saturating_add(section.len()).saturating_add(marker.len())>TEXT_LIMIT{
   output.push_str(marker);break;
  }
  output.push_str(&section);
 }
 Ok(output)
}
pub fn worker()->Result<(),String>{
 let mut input=io::stdin().lock();
 let mut size=[0u8;4];input.read_exact(&mut size).map_err(|_|"pdf_worker_header")?;
 let n=u32::from_le_bytes(size) as usize;
 if n==0||n>HEADER_LIMIT{return Err("pdf_header_limit".into());}
 let mut header=vec![0u8;n];input.read_exact(&mut header).map_err(|_|"pdf_worker_header")?;
 let args:Value=serde_json::from_slice(&header).map_err(|_|"pdf_header_invalid")?;
 let name=args.get("name").and_then(Value::as_str).filter(|v|!v.is_empty()&&v.len()<=512&&!v.contains(['\\','/','\r','\n'])).ok_or("invalid_pdf_name")?;
 let (offset,length)=page_options(&args)?;
 let mut bytes=Vec::new();
 input.take(INPUT_LIMIT+1).read_to_end(&mut bytes).map_err(|_|"pdf_worker_input")?;
 let result=if bytes.len() as u64>INPUT_LIMIT{Err("pdf_input_limit".into())}else{parse(&bytes,name,offset,length)};
 let response=match result{Ok(result)=>json!({"result":result,"error":null}),Err(error)=>json!({"result":null,"error":error})};
 let wire=serde_json::to_vec(&response).map_err(|_|"pdf_worker_encode")?;
 if wire.len() as u64>WIRE_LIMIT{return Err("pdf_worker_output_limit".into());}
 io::stdout().write_all(&wire).map_err(|_|"pdf_worker_output")?;
 Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn job_limits_are_accepted_by_windows(){
  use windows_sys::Win32::System::JobObjects::QueryInformationJobObject;
  let job=Job::new().unwrap();let mut info=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
  let ok=unsafe{QueryInformationJobObject(job.0,JobObjectExtendedLimitInformation,
   (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,std::ptr::null_mut())};
  assert_ne!(ok,0);
  assert_eq!(info.ProcessMemoryLimit,WORKER_MEMORY);
  assert_eq!(info.BasicLimitInformation.ActiveProcessLimit,1);
  assert_ne!(info.BasicLimitInformation.LimitFlags&JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,0);
 }
 #[test]fn closing_job_terminates_owned_child(){
  let sys=std::env::var_os("SystemRoot").unwrap();
  let exe=std::path::PathBuf::from(sys).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
  let mut child=Command::new(exe).args(["-NoProfile","-NonInteractive","-Command","Start-Sleep -Seconds 30"]).creation_flags(0x08000000).spawn().unwrap();
  let job=Job::new().unwrap();
  if let Err(e)=job.attach(&child){let _=child.kill();let _=child.wait();panic!("{e}");}
  drop(job);
  let start=Instant::now();
  loop{
   if child.try_wait().unwrap().is_some(){break;}
   if start.elapsed()>Duration::from_secs(5){let _=child.kill();let _=child.wait();panic!("job did not terminate child");}
   thread::sleep(Duration::from_millis(20));
  }
 }
}
