//! Isolated PDF creation and page operations, local QA only.
use super::{mutation_qa::{path_check,regular,temp,rename,human},pdf_supervisor::Job};
use daiki_contract::{AgentConfig,AllowedRoots};
use lopdf::{Document,Object,ObjectId,Stream,Dictionary,dictionary,content::{Content,Operation}};
use serde_json::{Value,json};
use std::{fs::{self,File},io::{self,Read,Write},path::Path,process::{Command,Stdio},os::windows::process::CommandExt,time::{Instant,Duration},thread,collections::HashSet};
const CAP:usize=16*1024*1024;
const HEADER:usize=256*1024;
const MAX_PAGES:usize=1000;
fn encode(s:&str)->Result<Vec<u8>,String>{
 s.chars().map(|c|match c{
  '\u{20}'..='\u{7e}'|'\u{a0}'..='\u{ff}'=>Ok(c as u8),
  '€'=>Ok(0x80),'‚'=>Ok(0x82),'ƒ'=>Ok(0x83),'„'=>Ok(0x84),'…'=>Ok(0x85),'†'=>Ok(0x86),'‡'=>Ok(0x87),
  '‘'=>Ok(0x91),'’'=>Ok(0x92),'“'=>Ok(0x93),'”'=>Ok(0x94),'•'=>Ok(0x95),'–'=>Ok(0x96),'—'=>Ok(0x97),'™'=>Ok(0x99),
  _=>Err("pdf_unsupported_glyph".into())
 }).collect()
}
fn markdown(s:&str)->Result<Document,String>{
 if s.trim().is_empty()||s.len()>100000{return Err("pdf_content_limit".into());}
 let mut doc=Document::with_version("1.5");
 let pages=doc.new_object_id();
 let regular=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
 let bold=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica-Bold","Encoding"=>"WinAnsiEncoding"});
 let resources=doc.add_object(dictionary!{"Font"=>dictionary!{"F1"=>regular,"F2"=>bold}});
 let mut all:Vec<Vec<Operation>>=vec![Vec::new()];let mut y=787i64;
 fn next(all:&mut Vec<Vec<Operation>>,y:&mut i64)->Result<(),String>{if all.len()>=50{return Err("pdf_page_limit".into());}all.push(Vec::new());*y=787;Ok(())}
 for raw in s.replace('\r',"").split('\n'){
  let line=raw.trim();
  if raw=="\x0c"||line.eq_ignore_ascii_case("---PAGEBREAK---")||line.to_ascii_lowercase().contains("page-break-before: always"){next(&mut all,&mut y)?;continue;}
  if line.starts_with("![")||line.starts_with('<'){return Err("pdf_rich_markup_not_yet_migrated".into());}
  let(size,heavy,text)=if let Some(v)=line.strip_prefix("# "){(22,true,v)}else if let Some(v)=line.strip_prefix("## "){(17,true,v)}else if let Some(v)=line.strip_prefix("### "){(14,true,v)}else{(11,false,line)};
  let text=text.replace("**","").replace("__","");
  if text.is_empty(){y-=size/2+3;continue;}
  let width=if size>16{48}else if size>12{65}else{89};
  let mut lines=Vec::<String>::new();let mut buffer=String::new();
  for word in text.split_whitespace(){
   if word.chars().count()>width{return Err("pdf_unbreakable_word".into());}
   if !buffer.is_empty()&&buffer.chars().count()+1+word.chars().count()>width{lines.push(std::mem::take(&mut buffer));}
   if !buffer.is_empty(){buffer.push(' ');}buffer.push_str(word);
  }
  if !buffer.is_empty(){lines.push(buffer);}
  for line in lines{
   if y<65{next(&mut all,&mut y)?;}
   let ops=all.last_mut().unwrap();
   ops.push(Operation::new("BT",vec![]));
   ops.push(Operation::new("Tf",vec![Object::Name(if heavy{b"F2".to_vec()}else{b"F1".to_vec()}),size.into()]));
   ops.push(Operation::new("Td",vec![46.into(),y.into()]));
   ops.push(Operation::new("Tj",vec![Object::String(encode(&line)?,lopdf::StringFormat::Literal)]));
   ops.push(Operation::new("ET",vec![]));
   y-=size+6;
  }
 }
 let mut kids=Vec::new();
 for ops in all{
  let data=Content{operations:ops}.encode().map_err(|_|"pdf_encode_failed")?;
  let content=doc.add_object(Stream::new(dictionary!{},data));
  let id=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"Resources"=>resources,"Contents"=>content,"MediaBox"=>vec![0.into(),0.into(),595.into(),842.into()]});
  kids.push(Object::Reference(id));
 }
 doc.objects.insert(pages,Object::Dictionary(dictionary!{"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}));
 let cat=doc.add_object(dictionary!{"Type"=>"Catalog","Pages"=>pages});doc.trailer.set("Root",cat);
 Ok(doc)
}
fn input_doc(b:&[u8])->Result<Document,String>{
 if b.len()>CAP||!b.starts_with(b"%PDF-"){return Err("pdf_invalid_input".into());}
 let d=Document::load_mem(b).map_err(|_|"pdf_parse_failed")?;
 if d.is_encrypted(){return Err("pdf_encrypted".into());}
 if d.objects.len()>100000{return Err("pdf_object_limit".into());}
 // Imported pages only. Reject interactive structures instead of silently
 // corrupting form/signature/action semantics when rebuilding the page tree.
 let root=d.trailer.get(b"Root").and_then(Object::as_reference).map_err(|_|"pdf_catalog_missing")?;
 let cat=d.get_object(root).and_then(Object::as_dict).map_err(|_|"pdf_catalog_missing")?;
 for key in [b"AcroForm".as_slice(),b"OpenAction",b"AA",b"Names",b"OCProperties",b"StructTreeRoot"]{
  if cat.has(key){return Err("pdf_complex_document_not_yet_migrated".into());}
 }
 Ok(d)
}
fn inherited(d:&Document,id:ObjectId,key:&[u8])->Result<Option<Object>,String>{
 let mut seen=HashSet::new();let mut current=Some(id);
 for _ in 0..128{
  let Some(id)=current else{return Ok(None)};
  if !seen.insert(id){return Err("pdf_page_tree_cycle".into());}
  let dict=d.get_object(id).and_then(Object::as_dict).map_err(|_|"pdf_page_tree_invalid")?;
  if let Ok(v)=dict.get(key){return Ok(Some(v.clone()));}
  current=dict.get(b"Parent").ok().map(Object::as_reference).transpose().map_err(|_|"pdf_page_tree_invalid")?;
 }
 Err("pdf_page_tree_depth".into())
}
fn import(dst:&mut Document,mut src:Document)->Result<Vec<ObjectId>,String>{
 if dst.objects.len().saturating_add(src.objects.len())>100000{return Err("pdf_object_limit".into());}
 let initial=src.get_pages();if initial.is_empty()||initial.len()>MAX_PAGES{return Err("pdf_page_limit".into());}
 let mut patches=Vec::<(ObjectId,Dictionary)>::new();
 for id in initial.values(){
  let mut page=src.get_object(*id).and_then(Object::as_dict).map_err(|_|"pdf_page_invalid")?.clone();
  if page.has(b"Annots")||page.has(b"AA")||page.has(b"StructParents"){return Err("pdf_complex_page_not_yet_migrated".into());}
  for key in [b"Resources".as_slice(),b"MediaBox",b"CropBox",b"Rotate"]{if let Some(v)=inherited(&src,*id,key)?{page.set(key.to_vec(),v);}}
  if !page.has(b"MediaBox"){return Err("pdf_media_box_missing".into());}
  patches.push((*id,page));
 }
 for(id,page)in patches{src.objects.insert(id,Object::Dictionary(page));}
 src.renumber_objects_with(dst.max_id.checked_add(1).ok_or("pdf_object_limit")?);
 let pages=src.get_pages().into_values().collect::<Vec<_>>();
 dst.max_id=src.max_id;dst.objects.extend(src.objects);
 Ok(pages)
}
fn output(doc:&mut Document)->Result<Vec<u8>,String>{
 let mut out=Vec::new();doc.save_to(&mut out).map_err(|_|"pdf_save_failed")?;
 if out.len()>CAP{return Err("pdf_output_limit".into());}
 Ok(out)
}
fn build(req:&Value,blobs:&[Vec<u8>])->Result<(Vec<u8>,usize),String>{
 let content=req.get("content").ok_or("missing_content")?;
 if let Some(s)=content.as_str(){
  let mut doc=markdown(s)?;let count=doc.get_pages().len();return Ok((output(&mut doc)?,count));
 }
 let ops=content.as_array().filter(|x|!x.is_empty()&&x.len()<=60).ok_or("pdf_operations_required")?;
 let mut dst=Document::with_version("1.5");
 let mut pages=import(&mut dst,input_doc(blobs.first().ok_or("pdf_source_required")?)?)?;
 for op in ops{
  match op.get("type").and_then(Value::as_str){
   Some("delete")=>{
    let indices=op.get("pageIndexes").and_then(Value::as_array).filter(|x|!x.is_empty()).ok_or("pdf_delete_indices_required")?;
    let mut set=HashSet::new();
    for i in indices{let i=i.as_u64().and_then(|i|usize::try_from(i).ok()).filter(|i|*i<pages.len()).ok_or("pdf_page_index_invalid")?;if !set.insert(i){return Err("pdf_duplicate_page_index".into());}}
    pages=pages.into_iter().enumerate().filter_map(|(i,p)|(!set.contains(&i)).then_some(p)).collect();
   },
   Some("insert")=>{
    let at=op.get("pageIndex").and_then(Value::as_u64).and_then(|i|usize::try_from(i).ok()).filter(|i|*i<=pages.len()).ok_or("pdf_page_index_invalid")?;
    let src=if let Some(s)=op.get("markdown").and_then(Value::as_str){markdown(s)?}
    else{let index=op.get("blob").and_then(Value::as_u64).and_then(|n|usize::try_from(n).ok()).ok_or("pdf_insert_source_required")?;input_doc(blobs.get(index).ok_or("pdf_insert_source_required")?)?};
    let added=import(&mut dst,src)?;
    if pages.len().saturating_add(added.len())>MAX_PAGES{return Err("pdf_page_limit".into());}
    pages.splice(at..at,added);
   },
   _=>return Err("pdf_operation_invalid".into())
  }
 }
 if pages.is_empty(){return Err("pdf_empty_output".into());}
 let count=pages.len();let root=dst.new_object_id();
 for id in &pages{let p=dst.get_object_mut(*id).and_then(Object::as_dict_mut).map_err(|_|"pdf_page_invalid")?;p.set("Parent",root);}
 dst.objects.insert(root,Object::Dictionary(dictionary!{"Type"=>"Pages","Count"=>count as i64,"Kids"=>pages.into_iter().map(Object::Reference).collect::<Vec<_>>() }));
 let catalog=dst.add_object(dictionary!{"Type"=>"Catalog","Pages"=>root});dst.trailer.set("Root",catalog);
 dst.prune_objects();
 Ok((output(&mut dst)?,count))
}
fn read_blob(p:&Path,remaining:usize)->Result<Vec<u8>,String>{
 let f=regular(p)?;if f.metadata().map_err(|_|"pdf_stat_failed")?.len()>remaining as u64{return Err("pdf_input_limit".into());}
 let mut b=Vec::new();f.take(remaining as u64+1).read_to_end(&mut b).map_err(|_|"pdf_input_read_failed")?;
 if b.len()>remaining{return Err("pdf_input_limit".into());}if !b.starts_with(b"%PDF-"){return Err("pdf_invalid_input".into());}Ok(b)
}
fn run_worker(header:Vec<u8>,blobs:Vec<Vec<u8>>)->Result<(Vec<u8>,usize),String>{
 let job=Job::new()?;
 let mut cmd=Command::new(std::env::current_exe().map_err(|_|"pdf_worker_path")?);
 cmd.arg("--pdf-mutation-worker").env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x08000000);
 if let Some(root)=std::env::var_os("SystemRoot"){cmd.env("SystemRoot",root);}
 let mut child=cmd.spawn().map_err(|_|"pdf_worker_spawn")?;
 if let Err(e)=job.attach(&child){let _=child.kill();let _=child.wait();return Err(e);}
 let mut input=child.stdin.take().unwrap();let stdout=child.stdout.take().unwrap();
 let writer=thread::spawn(move||->io::Result<()>{input.write_all(&(header.len() as u32).to_le_bytes())?;input.write_all(&header)?;for b in blobs{input.write_all(&b)?;}Ok(())});
 let reader=thread::spawn(move||->io::Result<Vec<u8>>{let mut b=Vec::new();stdout.take((CAP+1024) as u64).read_to_end(&mut b)?;Ok(b)});
 let started=Instant::now();
 let status=loop{match child.try_wait(){Ok(Some(s))=>break Ok(s),Ok(None) if started.elapsed()<Duration::from_secs(15)=>thread::sleep(Duration::from_millis(20)),Ok(None)=>break Err("pdf_worker_timeout"),Err(_)=>break Err("pdf_worker_wait_failed")}};
 drop(job);let _=child.wait();
 let sent=writer.join().map_err(|_|"pdf_writer_thread")?;
 let mut data=reader.join().map_err(|_|"pdf_reader_thread")?.map_err(|_|"pdf_worker_output")?;
 let status=status.map_err(str::to_owned)?;
 if !status.success(){return Err("pdf_worker_failed_or_resource_limit".into());}
 sent.map_err(|_|"pdf_worker_input")?;
 if data.first()==Some(&1){return Err(String::from_utf8_lossy(&data[1..]).chars().take(128).collect());}
 if data.len()<5||data[0]!=0||data.len()>CAP+5{return Err("pdf_worker_invalid_response".into());}
 let count=u32::from_le_bytes(data[1..5].try_into().unwrap())as usize;
 let bytes=data.split_off(5);if count==0||count>MAX_PAGES||!bytes.starts_with(b"%PDF-"){return Err("pdf_worker_invalid_response".into());}
 Ok((bytes,count))
}
pub(crate) fn dispatch(cfg:&AgentConfig,g:&AllowedRoots,a:&Value)->Result<String,String>{
 let content=a.get("content").ok_or("missing_content")?;
 let input=a.get("path").and_then(Value::as_str).ok_or("missing_path")?;
 let mut blobs=Vec::new();let mut size=0usize;
 let out;
 let request=if let Some(s)=content.as_str(){
  out=path_check(cfg,g,input,true)?;
  json!({"content":s,"lengths":[]})
 }else{
  let source=path_check(cfg,g,input,false)?;
  let b=read_blob(&source,CAP)?;size+=b.len();blobs.push(b);
  out=path_check(cfg,g,a.get("outputPath").and_then(Value::as_str).ok_or("pdf_output_required")?,true)?;
  let ops=content.as_array().filter(|o|!o.is_empty()&&o.len()<=60).ok_or("pdf_operations_required")?;
  let mut mapped=Vec::new();
  for op in ops{
   match op.get("type").and_then(Value::as_str){
    Some("delete")=>mapped.push(json!({"type":"delete","pageIndexes":op.get("pageIndexes").ok_or("pdf_delete_indices_required")?})),
    Some("insert")=>{
     let index=op.get("pageIndex").ok_or("pdf_page_index_invalid")?;
     let markdown=op.get("markdown").and_then(Value::as_str);let pdf=op.get("sourcePdfPath").and_then(Value::as_str);
     match(markdown,pdf){
      (Some(s),None)=>mapped.push(json!({"type":"insert","pageIndex":index,"markdown":s})),
      (None,Some(p))=>{let path=path_check(cfg,g,p,false)?;let b=read_blob(&path,CAP-size)?;size+=b.len();let blob=blobs.len();blobs.push(b);mapped.push(json!({"type":"insert","pageIndex":index,"blob":blob}));},
      _=>return Err("pdf_insert_source_required".into())
     }
    },
    _=>return Err("pdf_operation_invalid".into())
   }
  }
  json!({"content":mapped,"lengths":blobs.iter().map(Vec::len).collect::<Vec<_>>()})
 };
 if out.extension().and_then(|x|x.to_str()).is_none_or(|x|!x.eq_ignore_ascii_case("pdf")){return Err("pdf_extension_required".into());}
 if out.exists(){return Err("destination_exists".into());}
 let header=serde_json::to_vec(&request).map_err(|_|"pdf_request_encode")?;
 if header.len()>HEADER{return Err("pdf_header_limit".into());}
 let (bytes,count)=run_worker(header,blobs)?;
 // Recheck the caller's configured directory policy after the worker returns.
 let out2=path_check(cfg,g,if content.is_string(){input}else{a.get("outputPath").and_then(Value::as_str).unwrap()},true)?;
 if out2!=out||out2.exists(){return Err("destination_exists_or_changed".into());}
 let(t,mut f)=temp(&out)?;
 let result=(||->Result<(),String>{f.write_all(&bytes).map_err(|_|"pdf_write_failed")?;f.sync_all().map_err(|_|"pdf_sync_failed")?;drop(f);rename(&t,&out,false)})();
 if result.is_err(){let _=fs::remove_file(&t);}result?;
 Ok(format!("{}={};pages={count};bytes={}",if content.is_string(){"pdf_created"}else{"pdf_edited"},human(&out),bytes.len()))
}
pub(crate) fn worker()->Result<(),String>{
 let mut input=io::stdin().lock();let mut len=[0u8;4];input.read_exact(&mut len).map_err(|_|"pdf_header_read")?;
 let n=u32::from_le_bytes(len) as usize;if n==0||n>HEADER{return Err("pdf_header_limit".into());}
 let mut header=vec![0u8;n];input.read_exact(&mut header).map_err(|_|"pdf_header_read")?;
 let req:Value=serde_json::from_slice(&header).map_err(|_|"pdf_header_invalid")?;
 let sizes=req.get("lengths").and_then(Value::as_array).filter(|x|x.len()<=61).ok_or("pdf_blob_lengths")?;
 let mut blobs=Vec::new();let mut total=0usize;
 for v in sizes{let n=v.as_u64().and_then(|n|usize::try_from(n).ok()).ok_or("pdf_blob_lengths")?;total=total.saturating_add(n);if total>CAP{return Err("pdf_input_limit".into());}let mut b=vec![0;n];input.read_exact(&mut b).map_err(|_|"pdf_blob_read")?;blobs.push(b);}
 let mut trailing=[0];if input.read(&mut trailing).map_err(|_|"pdf_input_read")?!=0{return Err("pdf_trailing_input".into());}
 let result=build(&req,&blobs);let mut out=io::stdout().lock();
 match result{
  Ok((bytes,n))=>{out.write_all(&[0]).and_then(|_|out.write_all(&(n as u32).to_le_bytes())).and_then(|_|out.write_all(&bytes)).map_err(|_|"pdf_worker_write")?;},
  Err(e)=>{out.write_all(&[1]).and_then(|_|out.write_all(e.as_bytes())).map_err(|_|"pdf_worker_write")?;}
 }
 Ok(())
}
