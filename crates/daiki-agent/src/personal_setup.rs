//! Owner-approved local installer for Daiki Remote 2 Personal R26.
//! No MCP, ExecutionPolicy changes, Defender modifications or inbound ports.
#![cfg(all(windows, feature="native-jobs-qa"))]
use native_tls::TlsConnector;
use serde_json::{json,Value};
use std::{
 env,fs,io::{Read,Write},net::{TcpStream,ToSocketAddrs},
 os::windows::ffi::OsStrExt,path::{Path,PathBuf},process::{Command,Stdio},
 ptr,time::Duration
};
use windows_sys::Win32::System::Services::{
 CloseServiceHandle,CreateServiceW,OpenSCManagerW,StartServiceW,
 ChangeServiceConfig2W,DeleteService,
 SERVICE_ALL_ACCESS,SC_MANAGER_CREATE_SERVICE,SERVICE_WIN32_OWN_PROCESS,
 SERVICE_AUTO_START,SERVICE_ERROR_NORMAL,SERVICE_CONFIG_FAILURE_ACTIONS,
 SERVICE_FAILURE_ACTIONSW,SC_ACTION,SC_ACTION_RESTART
};
const HUB:&str=match option_env!("DAIKI_HUB_HOST"){Some(v)=>v,None=>"example.invalid"};
const SERVICE:&str="DaikiRemote2Personal";
const RELEASE:&str="r26-qa2";
const MAX_HTTP:usize=65_536;
fn wide(s:&std::ffi::OsStr)->Vec<u16>{s.encode_wide().chain(std::iter::once(0)).collect()}
fn wstr(s:&str)->Vec<u16>{wide(std::ffi::OsStr::new(s))}
fn privilege()->Result<(),String>{
 let sc=unsafe{OpenSCManagerW(ptr::null(),ptr::null(),SC_MANAGER_CREATE_SERVICE)};
 if sc.is_null(){return Err("Abre la consola como administrador; el instalador no cambia ninguna politica de seguridad.".into())}
 unsafe{CloseServiceHandle(sc)};
 Ok(())
}
fn decode_chunked(b:&[u8])->Result<Vec<u8>,String>{
 let mut pos=0usize;let mut out=Vec::new();
 loop{
  if pos>=b.len(){return Err("response_chunk_truncated".into())}
  let size_end=b[pos..].windows(2).position(|w|w==b"\r\n").ok_or("chunk_size_missing")?+pos;
  if size_end-pos>32{return Err("chunk_size_invalid".into())}
  let raw=std::str::from_utf8(&b[pos..size_end]).map_err(|_|"chunk_size_utf8")?;
  let n=usize::from_str_radix(raw.split(';').next().unwrap_or("").trim(),16).map_err(|_|"chunk_size_invalid")?;
  pos=size_end+2;
  if n==0{break}
  if n>MAX_HTTP||out.len()+n>MAX_HTTP||pos+n+2>b.len(){return Err("chunk_too_large".into())}
  out.extend_from_slice(&b[pos..pos+n]);pos+=n;
  if &b[pos..pos+2]!=b"\r\n"{return Err("chunk_terminator_invalid".into())}
  pos+=2;
 }
 Ok(out)
}
fn decode_http(data:&[u8])->Result<(u16,Vec<u8>),String>{
 let end=data.windows(4).position(|w|w==b"\r\n\r\n").ok_or("response_header_missing")?+4;
 if end>12_000{return Err("response_header_too_large".into())}
 let header=std::str::from_utf8(&data[..end]).map_err(|_|"response_header_utf8")?;
 let first=header.split("\r\n").next().ok_or("response_status_missing")?;
 let code=first.split_whitespace().nth(1).ok_or("response_status_missing")?.parse::<u16>().map_err(|_|"response_status_invalid")?;
 let body=if header.lines().any(|x|x.to_ascii_lowercase().starts_with("transfer-encoding:")&&x.to_ascii_lowercase().contains("chunked")){
  decode_chunked(&data[end..])?
 }else{
  let size=header.lines().find_map(|x|{
   x.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse::<usize>().ok()
  }).unwrap_or(data.len()-end);
  if size>MAX_HTTP||data.len()-end<size{return Err("response_body_invalid".into())}
  data[end..end+size].to_vec()
 };
 Ok((code,body))
}
fn enroll(code:&str,machine:&str)->Result<(String,String),String>{
 if code.len()<32||code.len()>96||machine.len()>64||!machine.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'||b==b' '){
  return Err("grant_or_machine_invalid".into())
 }
 let request=json!({"grant":code,"name":machine,"os":"Windows","version":RELEASE}).to_string();
 let dest=(HUB,443).to_socket_addrs().map_err(|_|"hub_dns_unavailable")?;
 let mut sock=None;
 for addr in dest{
  if let Ok(s)=TcpStream::connect_timeout(&addr,Duration::from_secs(6)){sock=Some(s);break}
 }
 let socket=sock.ok_or("hub_unreachable")?;
 socket.set_read_timeout(Some(Duration::from_secs(18))).map_err(|_|"network_timeout_failed")?;
 socket.set_write_timeout(Some(Duration::from_secs(18))).map_err(|_|"network_timeout_failed")?;
 let connector=TlsConnector::new().map_err(|_|"tls_unavailable")?;
 let mut tls=connector.connect(HUB,socket).map_err(|_|"tls_certificate_rejected")?;
 let header=format!(
  "POST /api/daiki2/enroll HTTP/1.1\r\nHost: {HUB}\r\nContent-Type: application/json\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
  request.len()
 );
 tls.write_all(header.as_bytes()).map_err(|_|"hub_send_failed")?;
 tls.write_all(request.as_bytes()).map_err(|_|"hub_send_failed")?;
 tls.flush().map_err(|_|"hub_send_failed")?;
 let mut data=Vec::new();let mut chunk=[0u8;4096];
 loop{
  let n=tls.read(&mut chunk).map_err(|_|"hub_read_failed")?;
  if n==0{break}
  if data.len()+n>MAX_HTTP+12_000{return Err("hub_response_too_large".into())}
  data.extend_from_slice(&chunk[..n])
 }
 let (status,body)=decode_http(&data)?;
 if status!=201{return Err(format!("device_enrollment_rejected_http_{status}"))}
 let response:Value=serde_json::from_slice(&body).map_err(|_|"enrollment_invalid_json")?;
 let id=response.get("device_id").and_then(Value::as_str).ok_or("device_id_missing")?;
 let secret=response.get("device_token").and_then(Value::as_str).ok_or("device_token_missing")?;
 if !id.starts_with("daiki2-")||id.len()!=43||
   !id.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-'||b==b'i'||b==b'k'){
  return Err("enrollment_device_id_invalid".into())
 }
 if secret.len()<40||secret.len()>96||!secret.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'){
  return Err("enrollment_token_invalid".into())
 }
 Ok((id.to_string(),secret.to_string()))
}
fn write_new(path:&Path,value:&str)->Result<(),String>{
 use std::fs::OpenOptions;
 let mut file=OpenOptions::new().write(true).create_new(true).open(path).map_err(|_|"identity_file_already_exists_or_denied")?;
 file.write_all(value.as_bytes()).map_err(|_|"write_identity_failed")?;
 file.sync_all().map_err(|_|"identity_sync_failed")?;
 Ok(())
}
fn prepare_private(root:&Path)->Result<(),String>{
 fs::create_dir_all(root).map_err(|_|"private_dir_create_failed")?;
 let system=env::var_os("SystemRoot").ok_or("system_root_missing")?;
 let icacls=PathBuf::from(system).join("System32").join("icacls.exe");
 let status=Command::new(icacls)
   .arg(root).arg("/inheritance:r").arg("/grant:r")
   .arg("*S-1-5-18:(OI)(CI)F").arg("*S-1-5-32-544:(OI)(CI)F")
   .stdout(Stdio::null()).stderr(Stdio::null()).status()
   .map_err(|_|"secure_acl_command_failed")?;
 if !status.success(){return Err("private_dir_acl_rejected".into())}
 Ok(())
}
fn register_service(exe:&Path,cfg:&Path)->Result<(),String>{
 let scm=unsafe{OpenSCManagerW(ptr::null(),ptr::null(),SC_MANAGER_CREATE_SERVICE)};
 if scm.is_null(){return Err("scm_access_denied".into())}
 let bin=format!("\"{}\" --central-service \"{}\"",exe.display(),cfg.display());
 let n=wstr(SERVICE);
 let d=wstr("Daiki Remote 2 Personal");
 let b=wstr(&bin);
 let h=unsafe{CreateServiceW(
  scm,n.as_ptr(),d.as_ptr(),SERVICE_ALL_ACCESS,
  SERVICE_WIN32_OWN_PROCESS,SERVICE_AUTO_START,SERVICE_ERROR_NORMAL,
  b.as_ptr(),ptr::null(),ptr::null_mut(),ptr::null(),ptr::null(),ptr::null()
 )};
 if h.is_null(){unsafe{CloseServiceHandle(scm)};return Err("service_creation_denied_or_already_installed".into())}
 // Windows SCM provides service recovery without a scheduled external script.
 let mut actions=[
  SC_ACTION{Type:SC_ACTION_RESTART,Delay:30_000},
  SC_ACTION{Type:SC_ACTION_RESTART,Delay:60_000},
  SC_ACTION{Type:SC_ACTION_RESTART,Delay:120_000}
 ];
 let mut failure=SERVICE_FAILURE_ACTIONSW{
  dwResetPeriod:86400,lpRebootMsg:ptr::null_mut(),lpCommand:ptr::null_mut(),
  cActions:actions.len() as u32,lpsaActions:actions.as_mut_ptr()
 };
 let recovery=unsafe{ChangeServiceConfig2W(h,SERVICE_CONFIG_FAILURE_ACTIONS,
  &mut failure as *mut _ as *mut core::ffi::c_void)};
 if recovery==0{
  unsafe{DeleteService(h);CloseServiceHandle(h);CloseServiceHandle(scm)};
  return Err("recovery_policy_unavailable".into())
 }
 let started=unsafe{StartServiceW(h,0,ptr::null())};
 if started==0{
  unsafe{DeleteService(h);CloseServiceHandle(h);CloseServiceHandle(scm)};
  return Err("service_start_failed".into())
 }
 unsafe{CloseServiceHandle(h);CloseServiceHandle(scm)};
 Ok(())
}
pub(crate) fn run()->Result<(),String>{
 privilege()?;
 let program=PathBuf::from(env::var_os("ProgramFiles").ok_or("program_files_missing")?).join("DaikiRemote2Personal");
 let dataroot=PathBuf::from(env::var_os("ProgramData").ok_or("program_data_missing")?)
  .join("DaikiRemote2").join("personal-r26");
 let jobs=dataroot.join("jobs");
 let installed=program.join("daiki-personal.exe");
 let settings=dataroot.join("central-agent.json");
 if installed.exists()||settings.exists(){return Err("daiki2_already_installed_refusing_overwrite".into())}
 let current=env::current_exe().map_err(|_|"bootstrap_binary_unavailable")?;
 if !current.is_file(){return Err("bootstrap_binary_missing".into())}
 println!("Daiki Remote 2 R26 | instalacion Windows personal");
 println!("El agente tendra inicio automatico y una conexion HTTPS saliente.");
 println!("No instalara un MCP, no abrira puertos ni modificara Defender.");
 println!("Necesitas una clave de un solo uso desde PC Daiki Control > Mis computadoras.");
 print!("Codigo de vinculacion: ");std::io::stdout().flush().map_err(|_|"prompt_failed")?;
 let mut code=String::new();
 std::io::stdin().read_line(&mut code).map_err(|_|"grant_read_failed")?;
 let code=code.trim().to_owned();
 let hostname=env::var("COMPUTERNAME").unwrap_or_else(|_|"Windows-PC".into());
 let name=hostname.chars().filter(|c|c.is_ascii_alphanumeric()||*c=='-'||*c=='_'||*c==' ').take(64).collect::<String>();
 let (device_id,token)=enroll(&code,&name)?;
 // Enrollment is successfully consumed; owner can revoke this device in PWA.
 println!("Equipo vinculado. Configurando permisos y servicio...");
 let result=(||->Result<(),String>{
  prepare_private(&dataroot)?;
  fs::create_dir_all(&jobs).map_err(|_|"job_root_unavailable")?;
  fs::create_dir_all(&program).map_err(|_|"program_dir_create_failed")?;
  fs::copy(&current,&installed).map_err(|_|"binary_install_failed")?;
  let user=env::var_os("USERPROFILE").map(PathBuf::from);
  let mut roots=vec![jobs.to_string_lossy().to_string()];
  if let Some(path)=user.filter(|p|p.is_dir()){roots.push(path.to_string_lossy().to_string())}
  let native=json!({
   "Server":format!("https://{HUB}"),"DeviceId":device_id,
   "AllowedRoots":roots,"AllowedExecutables":[],
   "JobRoot":jobs.to_string_lossy(),"FileAccessMode":"workdir_only"
  });
  let token_file=dataroot.join("device-token.dat");
  let native_path=dataroot.join("native-agent.json");
  write_new(&token_file,&token)?;
  write_new(&native_path,&native.to_string())?;
  let connect=json!({
   "HubUrl":format!("https://{HUB}/"),"DeviceId":device_id,
   "TokenFile":token_file.to_string_lossy(),
   "NativeConfig":native_path.to_string_lossy()
  });
  write_new(&settings,&connect.to_string())?;
  register_service(&installed,&settings)?;
  Ok(())
 })();
 if let Err(e)=result{
  eprintln!("Instalacion incompleta: {e}");
  eprintln!("Si el equipo aparece desconectado en el PWA, desvinculalo.");
  return Err(e)
 }
 println!("DAIKI2_INSTALLED={device_id}");
 println!("Abre PC Daiki Control > Mis computadoras para verificar su estado.");
 Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn valid_http_content(){let (c,v)=decode_http(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\n{}").unwrap();assert_eq!(c,201);assert_eq!(v,b"{}");}
 #[test]fn bad_content_length(){assert!(decode_http(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n{}").is_err());}
 #[test]fn chunked_response(){let (c,v)=decode_http(b"HTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n").unwrap();assert_eq!(c,201);assert_eq!(v,b"{}");}
}
