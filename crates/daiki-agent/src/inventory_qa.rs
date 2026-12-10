//! Read-only Win32 inventory for the native QA dispatcher.
use serde_json::Value;
use std::{collections::BTreeMap,mem::size_of,time::{Instant,Duration}};
use windows_sys::Win32::{
 Foundation::{CloseHandle,HANDLE,INVALID_HANDLE_VALUE,FILETIME,GetLastError},
 Storage::FileSystem::{GetLogicalDrives,GetDiskFreeSpaceExW},
 System::{
  Diagnostics::ToolHelp::{CreateToolhelp32Snapshot,Process32FirstW,Process32NextW,PROCESSENTRY32W,TH32CS_SNAPPROCESS},
  ProcessStatus::{GetProcessMemoryInfo,PROCESS_MEMORY_COUNTERS,PROCESS_MEMORY_COUNTERS_EX},
  Threading::{OpenProcess,GetProcessTimes,PROCESS_QUERY_LIMITED_INFORMATION},
  Services::{OpenSCManagerW,CloseServiceHandle,EnumServicesStatusExW,ENUM_SERVICE_STATUS_PROCESSW,SC_HANDLE,SC_MANAGER_ENUMERATE_SERVICE,SC_ENUM_PROCESS_INFO,SERVICE_WIN32,SERVICE_STATE_ALL}
 }
};
struct Handle(HANDLE);impl Drop for Handle{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
struct ServiceHandle(SC_HANDLE);impl Drop for ServiceHandle{fn drop(&mut self){unsafe{CloseServiceHandle(self.0);}}}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn ticks(t:FILETIME)->u64{((t.dwHighDateTime as u64)<<32)|t.dwLowDateTime as u64}
fn inventory_page(args:&Value,default_limit:u64)->Result<(usize,usize),String>{
 let offset=args.get("offset").map(|v|v.as_u64().ok_or("invalid_inventory_offset")).transpose()?.unwrap_or(0);
 let limit=args.get("limit").map(|v|v.as_u64().ok_or("invalid_inventory_limit")).transpose()?.unwrap_or(default_limit);
 if offset>10000||limit==0||limit>100{return Err("inventory_page_out_of_range".into());}
 Ok((offset as usize,limit as usize))
}
fn page_header(offset:usize,limit:usize,total:usize)->String{
 let end=offset.saturating_add(limit).min(total);
 let next=if end<total{end.to_string()}else{"none".to_owned()};
 format!("offset={offset};limit={limit};total={total};next_offset={next}\n")
}
pub(crate) fn disks()->Result<String,String>{
 let mask=unsafe{GetLogicalDrives()};if mask==0{return Err("disk_list_failed".into());}
 let mut out=Vec::new();
 for i in 0..26{if mask&(1<<i)==0{continue;}let root=format!("{}:\\",(b'A'+i as u8)as char);
 let(mut avail,mut total,mut free)=(0,0,0);
 let ok=unsafe{GetDiskFreeSpaceExW(wide(&root).as_ptr(),&mut avail,&mut total,&mut free)};
 out.push(if ok!=0{format!("{root}: free={avail} total={total}")}else{format!("{root}: unavailable")});}
 Ok(out.join("\n"))
}
struct Proc{pid:u32,name:String,created:u64,cpu:u64,private:usize,ws:usize}
fn processes()->Result<Vec<Proc>,String>{
 let raw=unsafe{CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0)};
 if raw==INVALID_HANDLE_VALUE{return Err("process_snapshot_failed".into());}
 let snap=Handle(raw);let mut entry=PROCESSENTRY32W::default();entry.dwSize=size_of::<PROCESSENTRY32W>() as u32;
 let mut result=Vec::new();let mut ok=unsafe{Process32FirstW(snap.0,&mut entry)};
 for _ in 0..1000{
  if ok==0||result.len()>=500{break;}
  let pid=entry.th32ProcessID;
  let h=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid)};
  if !h.is_null(){
   let h=Handle(h);let(mut c,mut e,mut k,mut u)=(FILETIME::default(),FILETIME::default(),FILETIME::default(),FILETIME::default());
   let mut m=PROCESS_MEMORY_COUNTERS_EX::default();m.cb=size_of::<PROCESS_MEMORY_COUNTERS_EX>()as u32;
   if unsafe{GetProcessTimes(h.0,&mut c,&mut e,&mut k,&mut u)}!=0&&unsafe{GetProcessMemoryInfo(h.0,(&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),m.cb)}!=0{
    let n=entry.szExeFile.iter().position(|x|*x==0).unwrap_or(entry.szExeFile.len());
    let name=String::from_utf16_lossy(&entry.szExeFile[..n]);let name=name.strip_suffix(".exe").unwrap_or(&name).replace(['\r','\n','\t']," ");
    result.push(Proc{pid,name,created:ticks(c),cpu:ticks(k).saturating_add(ticks(u)),private:m.PrivateUsage,ws:m.WorkingSetSize});
   }
  }
  ok=unsafe{Process32NextW(snap.0,&mut entry)};
 }
 Ok(result)
}
pub(crate) fn list_processes(args:&Value)->Result<String,String>{
 let (offset,limit)=inventory_page(args,40)?;
 let before=processes()?.into_iter().map(|p|((p.pid,p.created),p.cpu)).collect::<BTreeMap<_,_>>();
 let start=Instant::now();std::thread::sleep(Duration::from_millis(220));
 let after=processes()?;let elapsed=start.elapsed().as_secs_f64().max(0.001);
 let cpus=std::thread::available_parallelism().map(|v|v.get()).unwrap_or(1) as f64;
 let total=after.len();
 let mut output=page_header(offset,limit,total);
 for p in after.into_iter().skip(offset).take(limit){
  let rate=before.get(&(p.pid,p.created)).map(|v|100.0*p.cpu.saturating_sub(*v)as f64/10_000_000.0/elapsed/cpus).unwrap_or(0.0).clamp(0.0,100.0);
  let line=format!("{}\t{}\tcpu_percent={rate:.1}\tprivate_mb={:.1}\tworking_set_mb={:.1}\n",p.pid,p.name,p.private as f64/1048576.0,p.ws as f64/1048576.0);
  if output.len()+line.len()>60000{break;}output.push_str(&line);
 }
 Ok(output.trim_end_matches('\n').to_owned())
}
unsafe fn string_in_buffer(p:*const u16,start:usize,end:usize)->Result<String,String>{
 let address=p as usize;if p.is_null()||address<start||address>=end||address%2!=0{return Err("service_string_invalid".into());}
 let length=((end-address)/2).min(2048);
 let slice=unsafe{std::slice::from_raw_parts(p,length)};
 let n=slice.iter().position(|c|*c==0).ok_or("service_string_invalid")?;
 Ok(String::from_utf16_lossy(&slice[..n]).replace(['\r','\n','\t']," "))
}
pub(crate) fn services(args:&Value)->Result<String,String>{
 let (offset,limit)=inventory_page(args,30)?;
 let h=unsafe{OpenSCManagerW(std::ptr::null(),std::ptr::null(),SC_MANAGER_ENUMERATE_SERVICE)};
 if h.is_null(){return Err("service_manager_open_failed".into());}let h=ServiceHandle(h);
 let mut lines:Vec<String>=Vec::new();let mut resume=0u32;let mut count=0usize;
 for _ in 0..16{
  // DWORD-aligned buffer; the system supplies pointers into this allocation.
  let mut buffer=vec![0usize;256*1024/size_of::<usize>()];
  let bytes=buffer.len()*size_of::<usize>();
  let(mut needed,mut returned)=(0u32,0u32);
  let success=unsafe{EnumServicesStatusExW(h.0,SC_ENUM_PROCESS_INFO,SERVICE_WIN32,SERVICE_STATE_ALL,buffer.as_mut_ptr().cast(),bytes as u32,&mut needed,&mut returned,&mut resume,std::ptr::null())};
  if success==0&&unsafe{GetLastError()}!=234{return Err("service_enumeration_failed".into());}
  if returned as usize>bytes/size_of::<ENUM_SERVICE_STATUS_PROCESSW>(){return Err("service_buffer_invalid".into());}
  let start=buffer.as_ptr() as usize;let end=start+bytes;
  let rows=unsafe{std::slice::from_raw_parts(buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),returned as usize)};
  for row in rows{
   let name=unsafe{string_in_buffer(row.lpServiceName,start,end)}?;
   let display=unsafe{string_in_buffer(row.lpDisplayName,start,end)}?;
   let state=match row.ServiceStatusProcess.dwCurrentState{1=>"STOPPED",2=>"START_PENDING",3=>"STOP_PENDING",4=>"RUNNING",5=>"CONTINUE_PENDING",6=>"PAUSE_PENDING",7=>"PAUSED",_=>"UNKNOWN"};
   let line=format!("SERVICE_NAME: {name}\nDISPLAY_NAME: {display}\n        STATE              : {}  {state}\n",row.ServiceStatusProcess.dwCurrentState);
   if count>=offset && count<offset.saturating_add(limit){lines.push(line);}
   count+=1;
   if count>=2000{break;}
  }
  if success!=0||resume==0||count>=2000{break;}
 }
 let mut output=page_header(offset,limit,count);
 for line in lines{output.push_str(&line);}
 Ok(output.trim_end_matches('\n').to_owned())
}
#[cfg(test)]
mod pagination_tests{
 use super::*;
 #[test]
 fn validates_inventory_windows(){
  assert_eq!(inventory_page(&serde_json::json!({}),40).unwrap(),(0,40));
  assert_eq!(inventory_page(&serde_json::json!({"offset":5,"limit":100}),40).unwrap(),(5,100));
  assert!(inventory_page(&serde_json::json!({"limit":0}),40).is_err());
  assert!(inventory_page(&serde_json::json!({"limit":101}),40).is_err());
  assert!(inventory_page(&serde_json::json!({"offset":-1}),40).is_err());
  assert_eq!(page_header(40,40,93),"offset=40;limit=40;total=93;next_offset=80\n");
 }
 #[test]
 fn live_inventory_respects_page_limits(){
  let processes=list_processes(&serde_json::json!({"offset":0,"limit":5})).unwrap();
  assert!(processes.starts_with("offset=0;limit=5;total="));
  assert!(processes.lines().count()<=6);
  let services=services(&serde_json::json!({"offset":0,"limit":5})).unwrap();
  assert!(services.starts_with("offset=0;limit=5;total="));
  assert!(services.matches("SERVICE_NAME:").count()<=5);
 }
}
