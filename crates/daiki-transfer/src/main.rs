//! Native transfer protocol candidate. Explicit loopback QA only.
//! No production credentials, real relay, or silent approval path.
use aes_gcm::{Aes256Gcm,KeyInit,aead::{Aead,Payload},Nonce};
use base64::{engine::general_purpose::STANDARD,Engine};
use daiki_contract::{AgentConfig,AllowedRoots};
use p256::{ecdh::EphemeralSecret,pkcs8::{DecodePublicKey,EncodePublicKey},PublicKey};
use rand_core::OsRng;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use zeroize::Zeroizing;
use std::{collections::HashSet,fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf},time::{Duration,Instant},net::{TcpStream,SocketAddr},os::windows::{fs::MetadataExt,io::AsRawHandle,ffi::OsStrExt}};
use tungstenite::{client::IntoClientRequest,http::HeaderValue,protocol::WebSocketConfig,Connector,Message,WebSocket,stream::MaybeTlsStream,client_tls_with_config};
use windows_sys::Win32::{Foundation::HANDLE,Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION,GetFileInformationByHandle,MoveFileExW,MOVEFILE_WRITE_THROUGH}};
type Res<T>=Result<T,String>;
const CHUNK:usize=65536;
const MAX_MESSAGE:usize=CHUNK+1024;
const MAX_BYTES:u64=32*1024*1024*1024;
const MAX_FILES:usize=100000;
const MAX_ENTRIES:usize=200000;
fn digest(b:&[u8])->[u8;32]{Sha256::digest(b).into()}
fn hex(b:&[u8])->String{b.iter().map(|v|format!("{v:02x}")).collect()}
fn valid_id(id:&str)->bool{id.len()==32&&id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
fn nonce(id:&str,offset:u64)->[u8;12]{let mut n=[0;12];n[..4].copy_from_slice(&digest(id.as_bytes())[..4]);n[4..].copy_from_slice(&offset.to_le_bytes());n}
fn aad(id:&str,offset:u64)->String{format!("{id}:{offset}")}
fn derive(raw:&[u8],id:&str)->Zeroizing<[u8;32]>{
 // .NET ECDH.DeriveKeyMaterial defaults to SHA-256 over the shared secret.
 let derived=Zeroizing::new(digest(raw));
 let mut h=Sha256::new();h.update(&*derived);h.update(format!("DaikiFileTransfer-v1:{id}").as_bytes());Zeroizing::new(h.finalize().into())
}
fn encrypt(key:&[u8;32],id:&str,offset:u64,plain:&[u8])->Res<Vec<u8>>{
 if plain.is_empty()||plain.len()>CHUNK{return Err("invalid_chunk_length".into());}
 let cipher=Aes256Gcm::new_from_slice(key).map_err(|_|"invalid_key")?;
 let n=nonce(id,offset);let a=aad(id,offset);
 let encrypted=cipher.encrypt(Nonce::from_slice(&n),Payload{msg:plain,aad:a.as_bytes()}).map_err(|_|"encrypt_failed")?;
 let mut frame=Vec::with_capacity(8+encrypted.len());frame.extend_from_slice(&offset.to_le_bytes());frame.extend_from_slice(&encrypted);Ok(frame)
}
fn decrypt(key:&[u8;32],id:&str,offset:u64,frame:&[u8])->Res<Vec<u8>>{
 if frame.len()<25||frame.len()>CHUNK+24{return Err("invalid_encrypted_frame".into());}
 if u64::from_le_bytes(frame[..8].try_into().unwrap())!=offset{return Err("invalid_frame_offset".into());}
 let cipher=Aes256Gcm::new_from_slice(key).map_err(|_|"invalid_key")?;
 let n=nonce(id,offset);let a=aad(id,offset);
 cipher.decrypt(Nonce::from_slice(&n),Payload{msg:&frame[8..],aad:a.as_bytes()}).map_err(|_|"frame_authentication_failed".into())
}
fn valid_name(n:&str)->bool{
 if n.is_empty()||n.len()>240||n=="."||n==".."||n.ends_with(['.',' '])||n.chars().any(|c|c.is_control()||matches!(c,'/'|'\\'|':'|'<'|'>'|'"'|'|'|'?'|'*')){return false;}
 let stem=n.split('.').next().unwrap_or("").to_ascii_uppercase();
 !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9")
}
fn name(p:&Path)->Res<String>{let n=p.file_name().and_then(|v|v.to_str()).filter(|s|valid_name(s)).ok_or("invalid_filename")?;Ok(n.to_owned())}
fn path_key(p:&Path)->String{p.to_string_lossy().to_lowercase()}
fn below(p:&Path,r:&Path)->bool{let a=path_key(p);let b=path_key(r);a==b||a.strip_prefix(&b).is_some_and(|x|x.starts_with('\\'))}
fn safe(guard:&AllowedRoots,state:&Path,p:&Path)->Res<PathBuf>{
 let p=guard.check_existing(p)?;
 if below(&p,state){return Err("internal_state_denied".into());}
 for q in p.ancestors(){let m=fs::symlink_metadata(q).map_err(|_|"path_metadata_failed")?;if m.file_attributes()&0x400!=0{return Err("reparse_point_rejected".into());}}
 Ok(p)
}
fn regular(p:&Path)->Res<File>{
 let m=fs::symlink_metadata(p).map_err(|_|"file_metadata_failed")?;
 if !m.is_file()||m.file_attributes()&(0x400|4)!=0{return Err("unsafe_file".into());}
 let f=File::open(p).map_err(|_|"file_open_failed")?;let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
 if unsafe{GetFileInformationByHandle(f.as_raw_handle() as HANDLE,&mut info)}==0||info.nNumberOfLinks!=1||info.dwFileAttributes&(0x400|4)!=0{return Err("file_identity_denied".into());}
 Ok(f)
}
fn publish(from:&Path,to:&Path)->Res<()>{
 let a:Vec<u16>=from.as_os_str().encode_wide().chain(Some(0)).collect();let b:Vec<u16>=to.as_os_str().encode_wide().chain(Some(0)).collect();
 // No REPLACE_EXISTING: even a target created after validation wins.
 if unsafe{MoveFileExW(a.as_ptr(),b.as_ptr(),MOVEFILE_WRITE_THROUGH)}==0{return Err("target_exists_or_publish_failed".into());}Ok(())
}
struct Cleanup(PathBuf,bool);impl Drop for Cleanup{fn drop(&mut self){if self.1{let _=fs::remove_file(&self.0);}}}
struct Item{path:PathBuf,relative:String,len:u64}
fn collect(guard:&AllowedRoots,state:&Path,selected:&[PathBuf])->Res<Vec<Item>>{
 if selected.is_empty()||selected.len()>100{return Err("selected_root_limit".into());}
 let mut out=Vec::new();let mut seen=HashSet::new();let mut total=0u64;let mut scanned=0usize;
 let mut stack=Vec::new();
 for p in selected{let p=safe(guard,state,p)?;let n=name(&p)?;stack.push((p,n,0usize));}
 while let Some((p,rel,depth))=stack.pop(){
  scanned+=1;if scanned>MAX_ENTRIES||depth>64{return Err("directory_scan_limit".into());}
  let p=safe(guard,state,&p)?;let m=fs::symlink_metadata(&p).map_err(|_|"file_metadata_failed")?;
  if m.is_dir(){
   for e in fs::read_dir(&p).map_err(|_|"directory_read_failed")?{
    let e=e.map_err(|_|"directory_entry_failed")?;let q=e.path();let m=fs::symlink_metadata(&q).map_err(|_|"file_metadata_failed")?;
    if m.file_attributes()&0x400!=0{continue;}
    if stack.len()+scanned>=MAX_ENTRIES{return Err("directory_scan_limit".into());}
    stack.push((q.clone(),format!("{rel}/{}",name(&q)?),depth+1));
   }
  }else{
   let f=regular(&p)?;let len=f.metadata().map_err(|_|"file_metadata_failed")?.len();
   total=total.checked_add(len).ok_or("transfer_size_limit")?;
   if total>MAX_BYTES||out.len()>=MAX_FILES{return Err("transfer_size_limit".into());}
   if !seen.insert(rel.to_lowercase()){return Err("duplicate_archive_entry".into());}
   out.push(Item{path:p,relative:rel,len});
  }
 }
 if out.is_empty(){return Err("no_files_selected".into());}
 out.sort_by(|a,b|a.relative.cmp(&b.relative));Ok(out)
}
struct Peer{ws:WebSocket<MaybeTlsStream<TcpStream>>}
impl Peer{
 fn connect(port:u16,cert:&Path,id:&str,role:&str)->Res<Self>{
  let mut pem=Vec::new();regular(cert)?.take(65537).read_to_end(&mut pem).map_err(|_|"qa_ca_read_failed")?;
  if pem.len()>65536{return Err("qa_ca_limit".into());}
  let cert=native_tls::Certificate::from_pem(&pem).map_err(|_|"qa_ca_invalid")?;
  let tls=native_tls::TlsConnector::builder().disable_built_in_roots(true).add_root_certificate(cert).build().map_err(|_|"qa_tls_config")?;
  let s=TcpStream::connect_timeout(&SocketAddr::from(([127,0,0,1],port)),Duration::from_secs(5)).map_err(|_|"qa_loopback_connect_failed")?;
  s.set_read_timeout(Some(Duration::from_secs(10))).map_err(|_|"timeout_failed")?;
  s.set_write_timeout(Some(Duration::from_secs(10))).map_err(|_|"timeout_failed")?;
  let mut req=format!("wss://localhost:{port}/api/transfers/connect?transfer_id={id}&device_id=rust-640-transfer-qa&role={role}").into_client_request().map_err(|_|"request_failed")?;
  let bearer=std::env::var("DAIKI_TRANSFER_BEARER").map_err(|_|"Missing local bridge credential".to_string())?;
  if bearer.len()<32 || !bearer.is_ascii(){return Err("Invalid local bridge credential".into());}
  req.headers_mut().insert("Authorization",HeaderValue::from_str(&format!("Bearer {}",bearer)).map_err(|e|e.to_string())?);
  let mut c=WebSocketConfig::default();c.max_message_size=Some(MAX_MESSAGE);c.max_frame_size=Some(MAX_MESSAGE);
  let (ws,_)=client_tls_with_config(req,s,Some(c),Some(Connector::NativeTls(tls))).map_err(|_|"qa_tls_connect_failed")?;
  Ok(Self{ws})
 }
 fn json(&mut self,v:Value)->Res<()>{self.ws.send(Message::Text(v.to_string().into())).map_err(|_|"send_failed".into())}
 fn binary(&mut self,v:Vec<u8>)->Res<()>{self.ws.send(Message::Binary(v.into())).map_err(|_|"send_failed".into())}
 fn recv(&mut self)->Res<Message>{
  for _ in 0..100{
   match self.ws.read().map_err(|_|"receive_failed")?{
    m@Message::Text(_)|m@Message::Binary(_)=>return Ok(m),
    Message::Close(_)=>return Err("transfer_closed".into()),
    _=>{}
   }
  }
  Err("transfer_frame_limit".into())
 }
 fn wait(&mut self,wanted:&str)->Res<Value>{
  let started=Instant::now();
  for _ in 0..100{
   if started.elapsed()>Duration::from_secs(120){return Err("transfer_wait_timeout".into());}
   let Message::Text(t)=self.recv()?else{return Err("unexpected_binary".into());};
   let v:Value=serde_json::from_str(&t).map_err(|_|"invalid_json")?;let ty=v.get("type").and_then(Value::as_str).unwrap_or("");
   if matches!(ty,"cancel"|"error"){return Err("transfer_rejected".into());}
   if ty==wanted{return Ok(v);}
  }
  Err("transfer_frame_limit".into())
 }
 fn key(&mut self,id:&str)->Res<Zeroizing<[u8;32]>>{
  self.wait("peer_ready")?;
  let local=EphemeralSecret::random(&mut OsRng);
  let pubkey=local.public_key().to_public_key_der().map_err(|_|"public_key_encode")?;
  self.json(json!({"type":"key","publicKey":STANDARD.encode(pubkey.as_bytes())}))?;
  let v=self.wait("key")?;let b=STANDARD.decode(v.get("publicKey").and_then(Value::as_str).ok_or("missing_public_key")?).map_err(|_|"invalid_public_key")?;
  if b.len()>512{return Err("invalid_public_key".into());}
  let peer=PublicKey::from_public_key_der(&b).map_err(|_|"invalid_public_key")?;
  let raw=local.diffie_hellman(&peer);Ok(derive(raw.raw_secret_bytes().as_slice(),id))
 }
}
fn send(peer:&mut Peer,key:&[u8;32],id:&str,guard:&AllowedRoots,state:&Path,selected:&[PathBuf])->Res<u64>{
 let items=collect(guard,state,selected)?;
 let zipped=!(selected.len()==1&&items.len()==1&&selected[0].is_file());
 let filename=if zipped{format!("DaikiTransfer-{}.zip",&id[..8])}else{items[0].relative.clone()};
 if !valid_name(&filename){return Err("invalid_filename".into());}
 let mut spool=None;
 let mut source=if zipped{
  let p=state.join(format!("qa-transfer-{id}.zip"));
  let f=OpenOptions::new().write(true).read(true).create_new(true).open(&p).map_err(|_|"spool_create_failed")?;
  spool=Some(Cleanup(p.clone(),true));
  let mut z=zip::ZipWriter::new(f);
  for item in &items{
   let path=safe(guard,state,&item.path)?;let mut f=regular(&path)?;
   z.start_file(&item.relative,zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true)).map_err(|_|"zip_entry_failed")?;
   let n=std::io::copy(&mut (&mut f).take(item.len+1),&mut z).map_err(|_|"zip_write_failed")?;
   if n!=item.len{return Err("source_changed".into());}
  }
  let f=z.finish().map_err(|_|"zip_finish_failed")?;f.sync_all().map_err(|_|"zip_sync_failed")?;drop(f);
  regular(&p)?
 }else{regular(&safe(guard,state,&items[0].path)?)?};
 let expected=source.metadata().map_err(|_|"source_stat_failed")?.len();if expected>MAX_BYTES{return Err("transfer_size_limit".into());}
 peer.json(json!({"type":"meta","filename":filename,"items":items.len(),"zipped":zipped}))?;
 peer.wait("ready")?;
 let mut hash=Sha256::new();let mut total=0u64;let mut b=vec![0u8;CHUNK];
 loop{
  let mut n=0;while n<CHUNK{let r=source.read(&mut b[n..]).map_err(|_|"source_read_failed")?;if r==0{break;}n+=r;}
  if n==0{break;}
  let next=total.checked_add(n as u64).ok_or("transfer_size_limit")?;
  if next>expected||next>MAX_BYTES{return Err("source_changed".into());}
  peer.binary(encrypt(key,id,total,&b[..n])?)?;
  let ack=peer.wait("ack")?;if ack.get("offset").and_then(Value::as_u64)!=Some(next){return Err("invalid_acknowledgement".into());}
  hash.update(&b[..n]);total=next;
 }
 if total!=expected{return Err("source_changed".into());}
 peer.json(json!({"type":"done","bytes":total,"sha256":hex(&hash.finalize())}))?;
 let result=peer.wait("complete")?;
 if result.get("ok").and_then(Value::as_bool)!=Some(true){return Err("receiver_rejected_integrity".into());}
 drop(source);drop(spool);Ok(total)
}
fn receive(peer:&mut Peer,key:&[u8;32],id:&str,guard:&AllowedRoots,state:&Path,destination:&Path)->Res<u64>{
 let folder=safe(guard,state,destination)?;if !folder.is_dir(){return Err("invalid_destination".into());}
 let v=peer.wait("meta")?;
 let name=v.get("filename").and_then(Value::as_str).filter(|n|valid_name(n)).ok_or("invalid_filename")?;
 let items=v.get("items").and_then(Value::as_u64).filter(|n|(1..=MAX_FILES as u64).contains(n)).ok_or("invalid_item_count")?;let _=items;
 let _zipped=v.get("zipped").and_then(Value::as_bool).ok_or("invalid_zip_flag")?;
 let out=folder.join(name);if fs::symlink_metadata(&out).is_ok(){return Err("target_exists".into());}
 let temp=folder.join(format!(".daiki-{id}.part"));
 let mut cleanup=Cleanup(temp.clone(),false);
 let mut target=OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|_|"partial_create_failed")?;
 cleanup.1=true;
 peer.json(json!({"type":"ready"}))?;
 let mut hash=Sha256::new();let mut current=0u64;
 loop{
  match peer.recv()?{
   Message::Binary(frame)=>{
    let plain=decrypt(key,id,current,&frame)?;let next=current.checked_add(plain.len() as u64).ok_or("transfer_size_limit")?;
    if next>MAX_BYTES{return Err("transfer_size_limit".into());}
    target.write_all(&plain).map_err(|_|"target_write_failed")?;hash.update(&plain);current=next;peer.json(json!({"type":"ack","offset":current}))?;
   },
   Message::Text(t)=>{
    let v:Value=serde_json::from_str(&t).map_err(|_|"invalid_json")?;
    match v.get("type").and_then(Value::as_str){
     Some("done")=>{
      if v.get("bytes").and_then(Value::as_u64)!=Some(current)||!v.get("sha256").and_then(Value::as_str).is_some_and(|s|s.eq_ignore_ascii_case(&hex(&hash.finalize()))){return Err("integrity_mismatch".into());}
      break;
     },
     Some("cancel"|"error")=>return Err("transfer_rejected".into()),
     _=>return Err("unexpected_control".into())
    }
   },
   _=>return Err("unexpected_frame".into())
  }
 }
 target.sync_all().map_err(|_|"target_sync_failed")?;drop(target);
 if safe(guard,state,&folder)?!=folder{return Err("destination_changed".into());}
 publish(&temp,&out)?;drop(cleanup);
 peer.json(json!({"type":"complete","ok":true,"bytes":current}))?;
 Ok(current)
}
fn run()->Res<()>{
 let a:Vec<String>=std::env::args().collect();
 if a.len()<8||a[1]!="--qa-loopback"||!matches!(a[2].as_str(),"send"|"receive"){return Err("qa_loopback_only".into());}
 let cfg=AgentConfig::load(Path::new(&a[3]))?;
 if cfg.device_id!="rust-640-transfer-qa"||cfg.server!="https://example.test"||cfg.file_access_mode!="workdir_only"{return Err("synthetic_config_required".into());}
 let guard=AllowedRoots::from_config(&cfg)?;
 if guard.roots().len()!=1{return Err("synthetic_config_required".into());}
 let temp=fs::canonicalize(std::env::temp_dir()).map_err(|_|"qa_temp_root")?;
 if !guard.roots()[0].starts_with(&temp){return Err("synthetic_temp_root_required".into());}
 let state=guard.check_existing(&cfg.job_root)?;
 let port=a[4].parse::<u16>().map_err(|_|"invalid_loopback_port")?;if port==0{return Err("invalid_loopback_port".into());}
 let cert=safe(&guard,&state,Path::new(&a[5]))?;
 let id=&a[6];if !valid_id(id){return Err("invalid_transfer_id".into());}
 let paths=a[7..].iter().map(PathBuf::from).collect::<Vec<_>>();
 let role=if a[2]=="send"{"source"}else{"destination"};
 // Preflight authorization before any network activity.
 if role=="source"{collect(&guard,&state,&paths)?;}else if paths.len()!=1||!safe(&guard,&state,&paths[0])?.is_dir(){return Err("invalid_destination".into());}
 let mut peer=Peer::connect(port,&cert,id,role)?;
 let key=peer.key(id)?;
 let bytes=if role=="source"{send(&mut peer,&key,id,&guard,&state,&paths)?}else{receive(&mut peer,&key,id,&guard,&state,&paths[0])?};
 let _=peer.ws.close(None);
 println!("DAIKI_TRANSFER_QA_OK role={role} bytes={bytes}");Ok(())
}
fn main(){if let Err(e)=run(){eprintln!("TRANSFER_QA_ERROR:{e}");std::process::exit(1);}}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn frame_roundtrip_and_tampering(){
  let id="1234567890abcdef1234567890abcdef";let key=[7;32];let plain=vec![9;CHUNK];
  let mut f=encrypt(&key,id,99,&plain).unwrap();assert_eq!(decrypt(&key,id,99,&f).unwrap(),plain);
  assert_eq!(decrypt(&key,id,0,&f).unwrap_err(),"invalid_frame_offset");
  f[20]^=1;assert_eq!(decrypt(&key,id,99,&f).unwrap_err(),"frame_authentication_failed");
 }
 #[test]fn filename_denies_traversal_and_devices(){
  for n in ["..","a/b","a\\b","x:stream","CON.txt","a.","a ","LPT1",""]{assert!(!valid_name(n),"{n}");}
  assert!(valid_name("Perú.txt"));
 }
 #[test]fn nonce_and_context_match_legacy(){
  let id="1234567890abcdef1234567890abcdef";let n=nonce(id,65536);
  assert_eq!(&n[4..],&65536u64.to_le_bytes());assert_eq!(&n[..4],&digest(id.as_bytes())[..4]);
  assert_eq!(aad(id,65536),format!("{id}:65536"));assert_ne!(*derive(&[1;32],id),*derive(&[1;32],"ffffffffffffffffffffffffffffffff"));
 }
}
