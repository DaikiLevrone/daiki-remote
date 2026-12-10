//! Native, fail-closed subset of .NET agent operations.
//! Do not add process execution, file mutation, screen capture or network access here.
#[cfg(windows)]
#[path = "metrics.rs"]
mod metrics;
#[cfg(windows)]
#[path = "fileinfo.rs"]
mod fileinfo;
#[path = "docx.rs"]
mod docx;
#[path = "xlsx.rs"]
mod xlsx;
// PDF parser is compiled only for isolated unit QA; remote dispatch remains denied.
#[cfg(test)]
#[path = "pdf.rs"]
mod pdf;
use daiki_contract::{AgentConfig, AllowedRoots};
use serde_json::Value;
use std::{fs, io::{BufRead, BufReader, Read, Seek, SeekFrom}, path::{Path, PathBuf}};

const MAX_TEXT_FILE: u64=65_536;
const MAX_PAGE_BYTES: usize=60_000;
const MAX_LINE_BYTES: usize=60_000;

fn explicit_path(args: &Value) -> Result<&str,String> {
    args.get("path").and_then(Value::as_str).filter(|v| !v.is_empty())
        .ok_or_else(||"missing_path".to_string())
}

fn checked_path(guard: &AllowedRoots, input: &str) -> Result<PathBuf,String> {
    let path=Path::new(input);
    if !path.is_absolute(){ return Err("absolute_path_required".into()); }
    // The original Windows agent forbids reparse points. Canonicalization
    // alone would allow symlinks whose target also lies inside allowed roots.
    for component in path.ancestors() {
        if let Ok(meta)=fs::symlink_metadata(component) {
            if meta.file_type().is_symlink(){ return Err("reparse_point_rejected".into()); }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err("reparse_point_rejected".into());
                }
            }
        }
    }
    guard.check_existing(path)
}

fn file_reader(path:&Path) -> Result<BufReader<fs::File>,String> {
    let file=fs::File::open(path).map_err(|e|format!("open_failed:{e}"))?;
    Ok(BufReader::with_capacity(8192,file))
}

// A single pathological input line cannot allocate more than MAX_LINE_BYTES.
fn next_bounded_line<R: BufRead>(reader: &mut R) -> Result<Option<String>,String> {
    let mut collected=Vec::with_capacity(256);
    loop {
        let chunk=reader.fill_buf().map_err(|e|format!("read_failed:{e}"))?;
        if chunk.is_empty(){
            if collected.is_empty(){return Ok(None)}
            break;
        }
        let idx=chunk.iter().position(|&b|b==b'\n');
        let size=idx.map_or(chunk.len(),|i|i+1);
        let allowed=MAX_LINE_BYTES+1-collected.len();
        let n=size.min(allowed);
        collected.extend_from_slice(&chunk[..n]);
        reader.consume(n);
        if collected.len()>MAX_LINE_BYTES {return Err("line_exceeds_60k".into())}
        if n==size && idx.is_some(){break}
    }
    if collected.last()==Some(&b'\n'){collected.pop();}
    if collected.last()==Some(&b'\r'){collected.pop();}
    String::from_utf8(collected).map(Some).map_err(|_|"text_encoding_not_utf8".into())
}

// Legacy imageBase64 protocol: authorized raster files only, bounded chunks.
fn encode_base64(bytes:&[u8])->String {
    const ALPHABET:&[u8;64]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out=String::with_capacity((bytes.len()+2)/3*4);
    for chunk in bytes.chunks(3){
        let a=chunk[0] as usize;
        let b=chunk.get(1).copied().unwrap_or(0) as usize;
        let c=chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(ALPHABET[a>>2] as char);
        out.push(ALPHABET[((a&3)<<4)|(b>>4)] as char);
        out.push(if chunk.len()>1 {ALPHABET[((b&15)<<2)|(c>>6)] as char}else{'='});
        out.push(if chunk.len()>2 {ALPHABET[c&63] as char}else{'='});
    }
    out
}

fn read_image_chunk(path:&Path,args:&Value)->Result<String,String>{
    let ext=path.extension().and_then(|x|x.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime=match ext.as_str(){
        "png"=>"image/png", "jpg"|"jpeg"=>"image/jpeg",
        "gif"=>"image/gif", "webp"=>"image/webp",
        _=>return Err("unsupported_image_type".into()),
    };
    let mut file=fs::File::open(path).map_err(|_|"image_open_failed")?;
    let meta=file.metadata().map_err(|_|"image_stat_failed")?;
    let size=meta.len();
    if !meta.is_file() || !(12..=2*1024*1024).contains(&size){
        return Err("image_size_rejected".into());
    }
    let mut magic=[0u8;12];
    file.read_exact(&mut magic).map_err(|_|"image_header_failed")?;
    let valid=match mime {
        "image/png"=>magic.starts_with(&[137,80,78,71,13,10,26,10]),
        "image/jpeg"=>magic.starts_with(&[255,216,255]),
        "image/gif"=>magic.starts_with(b"GIF87a")||magic.starts_with(b"GIF89a"),
        "image/webp"=>magic.starts_with(b"RIFF")&&&magic[8..12]==b"WEBP",
        _=>false,
    };
    if !valid{return Err("image_signature_rejected".into());}
    let start=match args.get("offset"){
        None=>0,
        Some(value)=>value.as_u64().ok_or("invalid_image_offset")?,
    };
    if start>size{return Err("invalid_image_offset".into());}
    file.seek(SeekFrom::Start(start)).map_err(|_|"image_seek_failed")?;
    let count=(size-start).min(32_768) as usize;
    let mut bytes=vec![0u8;count];
    file.read_exact(&mut bytes).map_err(|_|"image_chunk_read_failed")?;
    Ok(format!("mime={mime};bytes={size};offset={start};next={};data={}",start+count as u64,encode_base64(&bytes)))
}

// Opt-in byte cursor for large UTF-8 text. No full-file scan or binary transfer.
// The cursor must be at a line boundary; clients resume with next_byte_offset.
fn read_text_cursor(path:&Path,args:&Value)->Result<String,String>{
    let start=args.get("byte_offset").and_then(Value::as_u64).ok_or("invalid_byte_offset")?;
    let length=match args.get("length"){
        None=>100usize,
        Some(v)=>v.as_u64().filter(|n|(1..=1000).contains(n)).ok_or("invalid_length")? as usize,
    };
    if args.get("offset").is_some(){return Err("conflicting_offsets".into());}
    let mut file=fs::File::open(path).map_err(|_|"open_failed")?;
    let meta=file.metadata().map_err(|_|"stat_failed")?;
    if !meta.is_file() || start>meta.len(){return Err("invalid_byte_offset".into());}
    let size=meta.len();
    let modified=meta.modified().map_err(|_|"stat_failed")?;
    if start>0 && start<size {
        file.seek(SeekFrom::Start(start-1)).map_err(|_|"seek_failed")?;
        let mut previous=[0u8;1];
        file.read_exact(&mut previous).map_err(|_|"read_failed")?;
        if previous[0]!=b'\n'{return Err("cursor_not_line_boundary".into());}
    }
    file.seek(SeekFrom::Start(start)).map_err(|_|"seek_failed")?;
    let mut reader=BufReader::new(file.take(size-start));
    let mut next=start;
    let mut lines=Vec::new();
    let mut bytes=0usize;
    for _ in 0..length{
        let before=reader.get_ref().limit()+reader.buffer().len() as u64;
        let Some(mut line)=next_bounded_line(&mut reader)? else {break};
        let after=reader.get_ref().limit()+reader.buffer().len() as u64;
        let consumed=before.checked_sub(after).ok_or("cursor_accounting_failed")?;
        if consumed==0{return Err("cursor_accounting_failed".into());}
        if next==0{line=line.trim_start_matches('\u{feff}').to_string();}
        if line.contains('\0'){return Err("binary_text_rejected".into());}
        let required=line.len()+usize::from(!lines.is_empty());
        if bytes+required>MAX_PAGE_BYTES-256{
            if lines.is_empty(){return Err("requested_range_exceeds_60k".into());}
            break;
        }
        bytes+=required;
        next=next.checked_add(consumed).ok_or("cursor_accounting_failed")?;
        lines.push(line);
    }
    if next<size && lines.is_empty(){return Err("text_changed_during_read".into());}
    let final_meta=reader.get_ref().get_ref().metadata().map_err(|_|"stat_failed")?;
    if final_meta.len()!=size || final_meta.modified().map_err(|_|"stat_failed")?!=modified{
        return Err("text_changed_during_read".into());
    }
    Ok(format!("byte_offset={start};next_byte_offset={next};eof={};lines={};content:\n{}",next==size,lines.len(),lines.join("\n")))
}

pub fn read_file(guard:&AllowedRoots,args:&Value) -> Result<String,String> {
    read_file_mode(guard,args,false)
}
fn read_file_mode(guard:&AllowedRoots,args:&Value,preserve_crlf:bool) -> Result<String,String> {
    let path=checked_path(guard,explicit_path(args)?)?;
    let meta=fs::metadata(&path).map_err(|e|format!("stat_failed:{e}"))?;
    if !meta.is_file(){return Err("not_a_file".into());}
    if path.extension().and_then(|v|v.to_str()).is_some_and(|v|v.eq_ignore_ascii_case("docx")) {
        return docx::read_docx(&path,args);
    }
    if path.extension().and_then(|v|v.to_str()).is_some_and(|v|
        ["xlsx","xlsm"].contains(&v.to_ascii_lowercase().as_str())) {
        return xlsx::read_xlsx(&path,args);
    }
    if path.extension().and_then(|v|v.to_str()).is_some_and(|v|
        ["xls","pdf"].contains(&v.to_ascii_lowercase().as_str())) {
        return Err("office_document_not_yet_migrated".into())
    }
    if args.get("imageBase64").and_then(Value::as_bool)==Some(true){
        return read_image_chunk(&path,args);
    }
    if args.get("byte_offset").is_some(){return read_text_cursor(&path,args);}
    let paged=args.get("offset").is_some()||args.get("length").is_some();
    if !paged {
        if meta.len()>MAX_TEXT_FILE { return Err("file_exceeds_64k_use_paging".into()); }
        let mut bytes=Vec::new();
        fs::File::open(&path).map_err(|_|"open_failed")?.take(MAX_TEXT_FILE+1)
            .read_to_end(&mut bytes).map_err(|_|"read_failed")?;
        if bytes.len() as u64>MAX_TEXT_FILE{return Err("file_exceeds_64k_use_paging".into());}
        let content=std::str::from_utf8(bytes.strip_prefix(&[0xef,0xbb,0xbf])
            .unwrap_or(&bytes)).map_err(|_|"text_encoding_not_utf8")?;
        return Ok(if preserve_crlf {content.into()}else{content.replace("\r\n","\n")})
    }
    let length=args.get("length").and_then(Value::as_i64).unwrap_or(1000).clamp(1,1000) as usize;
    let raw_offset=args.get("offset").and_then(Value::as_i64).unwrap_or(0);
    // Bound total work for remote text paging, including negative offsets.
    const MAX_SCAN_BYTES:u64=16*1024*1024;
    if meta.len()>MAX_SCAN_BYTES{return Err("text_scan_limit".into());}
    if raw_offset>1_000_000 || raw_offset< -1_000_000 {
        return Err("text_offset_too_large".into());
    }
    let mut offset=raw_offset.max(0) as usize;
    if raw_offset<0 {
        let mut reader=BufReader::new(fs::File::open(&path).map_err(|_|"open_failed")?.take(MAX_SCAN_BYTES+1));
        let mut total=0usize;
        while next_bounded_line(&mut reader)?.is_some(){
            total=total.saturating_add(1);
            if total>1_000_000{return Err("text_scan_limit".into());}
        }
        if reader.get_ref().limit()==0{return Err("text_scan_limit".into());}
        offset=total.saturating_sub(raw_offset.unsigned_abs() as usize);
    }
    let mut reader=BufReader::new(fs::File::open(&path).map_err(|_|"open_failed")?.take(MAX_SCAN_BYTES+1));
    for _ in 0..offset {
        if next_bounded_line(&mut reader)?.is_none(){break;}
    }
    let mut lines=Vec::new();
    let mut total_bytes=0usize;
    for _ in 0..length {
        let Some(mut line)=next_bounded_line(&mut reader)? else {break};
        if offset==0 && lines.is_empty(){line=line.trim_start_matches('\u{feff}').to_string();}
        let next=total_bytes.saturating_add(line.len()+usize::from(!lines.is_empty()));
        if next>MAX_PAGE_BYTES{return Err("requested_range_exceeds_60k".into())}
        total_bytes=next;
        lines.push(line);
    }
    if reader.get_ref().limit()==0 && reader.buffer().is_empty(){return Err("text_scan_limit".into());}
    Ok(format!("offset={offset};lines={};content:\n{}",lines.len(),lines.join("\n")))
}

pub fn list_directory(guard:&AllowedRoots,args:&Value) -> Result<String,String> {
    let root=checked_path(guard,explicit_path(args)?)?;
    if !root.is_dir(){return Err("not_a_directory".into())}
    let depth=args.get("depth").and_then(Value::as_i64).unwrap_or(1).clamp(1,5) as usize;
    let mut folders=vec![(root.clone(),1usize)];
    let mut lines=Vec::new();
    while let Some((dir,level))=folders.pop(){
        if lines.len()>=1200 {break;}
        checked_path(guard,dir.to_string_lossy().as_ref())?;
        let mut iter=fs::read_dir(&dir).map_err(|e|format!("directory_read_failed:{e}"))?;
        let mut visited=0usize;
        while visited<300 && lines.len()<1200 {
            let Some(entry)=iter.next() else {break};
            let entry=entry.map_err(|e|format!("entry_failed:{e}"))?;
            visited+=1;
            let p=entry.path();
            let file_type=entry.file_type().map_err(|e|format!("entry_failed:{e}"))?;
            if file_type.is_symlink(){continue;}
            if checked_path(guard,p.to_string_lossy().as_ref()).is_err() {
                lines.push(format!("[DENIED] {}",p.strip_prefix(&root).unwrap_or(&p).display()));
                continue;
            }
            let relative=p.strip_prefix(&root).unwrap_or(&p).display();
            lines.push(format!("{} {relative}",if file_type.is_dir() {"[DIR]"}else{"[FILE]"}));
            if file_type.is_dir() && level<depth {folders.push((p,level+1));}
        }
        if visited==300 && iter.next().is_some(){
            let rel=dir.strip_prefix(&root).unwrap_or(&dir);
            lines.push(format!("[TRUNCATED] {}",if rel.as_os_str().is_empty(){".".into()}else{rel.display().to_string()}));
        }
    }
    if !folders.is_empty(){lines.push("[TRUNCATED] max_entries=1200".into());}
    Ok(lines.join("\n"))
}

// Read only existing job artifacts; never launches, kills or enumerates processes.
fn read_process_output(guard:&AllowedRoots,config:&AgentConfig,args:&Value)->Result<String,String>{
    let job=args.get("job_id").and_then(Value::as_str).ok_or("job_id_required")?;
    if job.len()!=32 || !job.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)){
        return Err("invalid_job_id".into());
    }
    let stream=args.get("stream").and_then(Value::as_str).unwrap_or("out");
    if !matches!(stream,"out"|"err"){return Err("invalid_stream".into());}
    let root=checked_path(guard,config.job_root.to_str().ok_or("invalid_job_root")?)?;
    let output=root.join(format!("{job}.{stream}"));
    let exit=root.join(format!("{job}.exit"));
    let offset=args.get("offset").and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
    let length=args.get("length").and_then(Value::as_i64).unwrap_or(65_536).clamp(1,65_536) as usize;
    let wait=args.get("timeout_ms").and_then(Value::as_i64).unwrap_or(0).clamp(0,3000) as u64;
    let started=std::time::Instant::now();
    loop {
        if let Ok(path)=checked_path(guard,output.to_str().ok_or("invalid_job_path")?){
            let meta=fs::metadata(path).map_err(|_|"job_stat_failed")?;
            if !meta.is_file(){return Err("invalid_job_output".into());}
            if meta.len()>offset{break;}
        } else if output.exists(){return Err("job_output_denied".into());}
        if exit.exists() || started.elapsed()>=std::time::Duration::from_millis(wait){break;}
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if !output.exists(){return Ok("not_found_or_pending".into());}
    let safe=checked_path(guard,output.to_str().ok_or("invalid_job_path")?)?;
    let mut file=fs::File::open(safe).map_err(|_|"job_open_failed")?;
    let meta=file.metadata().map_err(|_|"job_stat_failed")?;
    if !meta.is_file(){return Err("invalid_job_output".into());}
    let position=offset.min(meta.len());
    file.seek(SeekFrom::Start(position)).map_err(|_|"job_seek_failed")?;
    let mut bytes=Vec::with_capacity(length);
    file.take(length as u64).read_to_end(&mut bytes).map_err(|_|"job_read_failed")?;
    let (status,exit_info)=if exit.exists(){
        let safe=checked_path(guard,exit.to_str().ok_or("invalid_job_path")?)?;
        let file=fs::File::open(safe).map_err(|_|"job_exit_open_failed")?;
        if !file.metadata().map_err(|_|"job_exit_stat_failed")?.is_file(){return Err("invalid_job_exit".into());}
        let mut bytes=Vec::new();
        file.take(65).read_to_end(&mut bytes).map_err(|_|"job_exit_read_failed")?;
        if bytes.len()>64{return Err("invalid_job_exit".into());}
        let value=std::str::from_utf8(&bytes).map_err(|_|"invalid_job_exit")?;
        let code=value.trim().parse::<i32>().map_err(|_|"invalid_job_exit")?;
        ("finished",format!(";exit_code={code}"))
    }else{("unknown",String::new())};
    Ok(format!("status={status}{exit_info};next_offset={};output:\n{}",position+bytes.len() as u64,String::from_utf8_lossy(&bytes)))
}

// Existing search artifacts only. No search execution or background activity.
fn search_session_id(args:&Value)->Result<&str,String>{
    let id=args.get("sessionId").or_else(||args.get("session_id"))
        .and_then(Value::as_str).ok_or("invalid_search_id")?;
    if id.len()!=32 || !id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){
        return Err("invalid_search_id".into());
    }
    Ok(id)
}

fn list_searches(guard:&AllowedRoots,config:&AgentConfig)->Result<String,String>{
    let root=checked_path(guard,config.job_root.to_str().ok_or("invalid_job_root")?)?;
    if !root.is_dir(){return Err("invalid_job_root".into());}
    let mut names=Vec::new();
    for entry in fs::read_dir(&root).map_err(|_|"search_list_failed")?.take(10_000){
        let entry=entry.map_err(|_|"search_entry_failed")?;
        if !entry.file_type().map_err(|_|"search_type_failed")?.is_file(){continue;}
        let name=entry.file_name();
        let Some(name)=name.to_str() else {continue};
        let Some(id)=name.strip_prefix("search_").and_then(|v|v.strip_suffix(".txt")) else {continue};
        if id.len()!=32 || !id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){continue;}
        let path=entry.path();
        if checked_path(guard,path.to_str().ok_or("invalid_search_path")?).is_err(){continue;}
        names.push(format!("search_{id}"));
        if names.len()==100{break;}
    }
    Ok(names.join("\n"))
}

fn get_more_search_results(guard:&AllowedRoots,config:&AgentConfig,args:&Value)->Result<String,String>{
    let id=search_session_id(args)?;
    let root=checked_path(guard,config.job_root.to_str().ok_or("invalid_job_root")?)?;
    if !root.is_dir(){return Err("invalid_job_root".into());}
    let path=root.join(format!("search_{id}.txt"));
    match fs::symlink_metadata(&path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok("session_not_found".into()),
        Err(_)=>return Err("search_stat_failed".into()),
        Ok(_)=>{}
    }
    let safe=checked_path(guard,path.to_str().ok_or("invalid_search_path")?)?;
    let file=fs::File::open(safe).map_err(|_|"search_open_failed")?;
    let meta=file.metadata().map_err(|_|"search_stat_failed")?;
    if !meta.is_file(){return Err("search_not_regular_file".into());}
    // Bound work as well as output; reject large offsets rather than scanning indefinitely.
    let skip=args.get("offset").and_then(Value::as_i64).unwrap_or(0).max(0);
    if skip>100_000{return Err("search_offset_too_large".into());}
    let limit=args.get("length").and_then(Value::as_i64).unwrap_or(100).clamp(1,500);
    let mut reader=BufReader::new(file.take(16*1024*1024+1));
    let mut scanned=0usize;
    let mut result=String::new();
    for index in 0..skip+limit{
        let Some(line)=next_bounded_line(&mut reader)? else {break};
        scanned=scanned.saturating_add(line.len()+2);
        if scanned>16*1024*1024{return Err("search_scan_limit".into());}
        if index<skip{continue;}
        let separator=usize::from(index>skip);
        if result.len()+separator+line.len()>MAX_PAGE_BYTES{return Err("search_page_too_large".into());}
        if separator!=0{result.push('\n');}
        result.push_str(&line);
    }
    // Never return a partial line from a bounded reader that exhausted its byte budget.
    if reader.get_ref().limit()==0 && reader.buffer().is_empty(){return Err("search_scan_limit".into());}
    Ok(result)
}

// Batch reads use the same guarded text reader and a shared response budget.
fn read_multiple_files(guard:&AllowedRoots,args:&Value)->Result<String,String>{
    let paths=args.get("paths").and_then(Value::as_array).ok_or("paths_array_required")?;
    if paths.is_empty() || paths.len()>10{return Err("paths_count_must_be_1_to_10".into());}
    let mut output=String::new();
    for (index,item) in paths.iter().enumerate(){
        let input=item.as_str().ok_or("path_string_required")?;
        let safe=checked_path(guard,input)?;
        let content=read_file_mode(guard,&serde_json::json!({"path":input}),true)?;
        let label=safe.to_string_lossy();
        let label=label.strip_prefix(r"\\?\").unwrap_or(&label);
        let required=label.len().saturating_add(content.len()).saturating_add(7);
        if output.len().saturating_add(required)>MAX_PAGE_BYTES{return Err("batch_response_too_large".into());}
        if !output.is_empty(){output.push('\n');}
        output.push_str(label);
        output.push('\n');
        output.push_str(&content);
        output.push_str(if index+1==paths.len(){"\n----\n\r\n"}else{"\n----"});
    }
    Ok(output)
}

// Only explicitly enumerated policy settings; never read agent.json or tokens.
fn get_policy(guard:&AllowedRoots,config:&AgentConfig)->Result<String,String>{
    let roots=config.allowed_roots.iter().map(|p|p.to_string_lossy().trim_end_matches(['\\','/']).to_string()).collect::<Vec<_>>().join(";");
    let mut output=format!("allowed_roots={roots};file_access_mode={}",config.file_access_mode);
    if output.len()>MAX_PAGE_BYTES{return Err("policy_response_too_large".into());}
    for key in ["searchMaxResults","telemetryEnabled","defaultShell","fileReadLineLimit","fileWriteLineLimit","blockedCommands","allowedDirectories"]{
        let Some(value)=guard.setting(key)? else{continue};
        if output.len().saturating_add(key.len()).saturating_add(value.len()).saturating_add(2)>MAX_PAGE_BYTES{return Err("policy_response_too_large".into());}
        output.push(';');output.push_str(key);output.push('=');output.push_str(&value);
    }
    Ok(output)
}

// Read-only legacy job status with bounded marker reads.
fn get_job_status(guard:&AllowedRoots,config:&AgentConfig,args:&Value)->Result<String,String>{
    let id=args.get("job_id").and_then(Value::as_str).ok_or("invalid_job_id")?;
    if id.len()!=32 || !id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){
        return Err("invalid_job_id".into());
    }
    let root=checked_path(guard,config.job_root.to_str().ok_or("invalid_job_root")?)?;
    if !root.is_dir(){return Err("invalid_job_root".into());}
    for extension in ["exit","out"] {
        let path=root.join(format!("{id}.{extension}"));
        match fs::symlink_metadata(&path){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,
            Err(_)=>return Err("job_stat_failed".into()),
            Ok(_)=>{}
        }
        let safe=checked_path(guard,path.to_str().ok_or("invalid_job_path")?)?;
        let file=fs::File::open(safe).map_err(|_|"job_open_failed")?;
        let meta=file.metadata().map_err(|_|"job_stat_failed")?;
        if !meta.is_file(){return Err("invalid_job_artifact".into());}
        if extension=="out"{return Ok("pending_or_running".into());}
        if meta.len()>64{return Err("invalid_exit_marker".into());}
        let mut bytes=Vec::new();
        file.take(65).read_to_end(&mut bytes).map_err(|_|"job_exit_read_failed")?;
        if bytes.len()>64{return Err("invalid_exit_marker".into());}
        let value=std::str::from_utf8(&bytes).map_err(|_|"invalid_exit_marker")?;
        let code=value.trim().parse::<i32>().map_err(|_|"invalid_exit_marker")?;
        return Ok(format!("finished;exit_code={code}"));
    }
    Ok("job_not_found".into())
}

// Read-only control plane: never consumes a child-process admission slot.
fn valid_job_id(id:&str)->bool{
    id.len()==32&&id.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))
}
fn get_active_jobs(guard:&AllowedRoots,config:&AgentConfig)->Result<String,String>{
    let root=checked_path(guard,config.job_root.to_str().ok_or("invalid_job_root")?)?;
    if !root.is_dir(){return Err("invalid_job_root".into());}
    let mut jobs=std::collections::VecDeque::with_capacity(150);
    for entry in fs::read_dir(&root).map_err(|_|"job_list_failed")?.take(10000){
        let entry=entry.map_err(|_|"job_entry_failed")?;
        if !entry.file_type().map_err(|_|"job_type_failed")?.is_file(){continue;}
        let path=entry.path();
        if path.extension().and_then(|s|s.to_str())!=Some("out"){continue;}
        let Some(id)=path.file_stem().and_then(|s|s.to_str())else{continue};
        if !valid_job_id(id)&&!id.strip_prefix("session_").is_some_and(valid_job_id){continue;}
        if guard.check_existing(&path).is_err(){continue;}
        let exit=root.join(format!("{id}.exit"));
        let done=guard.check_existing(&exit).ok().is_some_and(|p|p.is_file());
        if jobs.len()==150{jobs.pop_front();}
        jobs.push_back(format!("{id} {}",if done{"finished"}else{"pending_or_running"}));
    }
    Ok(jobs.into_iter().collect::<Vec<_>>().join("\n"))
}
fn get_tool_result(guard:&AllowedRoots,config:&AgentConfig,args:&Value)->Result<String,String>{
    let id=args.get("job_id").and_then(Value::as_str).filter(|s|valid_job_id(s)).ok_or("invalid_job_id")?;
    let stream=args.get("stream").and_then(Value::as_str).unwrap_or("out");
    if !matches!(stream,"out"|"err"){return Err("invalid_stream".into());}
    let root=checked_path(guard,config.job_root.to_str().ok_or("invalid_job_root")?)?;
    let path=root.join(format!("{id}.{stream}"));
    match fs::symlink_metadata(&path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok("output_pending_or_not_found".into()),
        Err(_)=>return Err("output_stat_failed".into()),Ok(_)=>{}
    }
    let safe=guard.check_existing(&path)?;
    let mut f=fs::File::open(safe).map_err(|_|"output_open_failed")?;
    let meta=f.metadata().map_err(|_|"output_stat_failed")?;
    if !meta.is_file(){return Err("output_not_regular_file".into());}
    let offset=args.get("offset").and_then(Value::as_u64).unwrap_or(0).min(meta.len());
    f.seek(SeekFrom::Start(offset)).map_err(|_|"output_seek_failed")?;
    let mut bytes=Vec::new();
    f.take(65536).read_to_end(&mut bytes).map_err(|_|"output_read_failed")?;
    Ok(format!("next_offset={}\n{}",offset+bytes.len() as u64,String::from_utf8_lossy(&bytes)))
}

pub fn dispatch(guard:&AllowedRoots,config:&AgentConfig,operation:&str,args:&Value) -> Result<String,String> {
    match operation {
        "read_file"=>read_file(guard,args),
        "read_multiple_files"=>read_multiple_files(guard,args),
        "get_policy"=>get_policy(guard,config),
        "get_config"=>daiki_contract::native_config_report(config,guard),
        "list_directory"=>list_directory(guard,args),
        "read_process_output"=>read_process_output(guard,config,args),
        "get_job_status"=>get_job_status(guard,config,args),
        "get_active_jobs"=>get_active_jobs(guard,config),
        "get_tool_result"=>get_tool_result(guard,config,args),
        "who_am_i"=>Ok(format!("computer={}; user={}",std::env::var("COMPUTERNAME").unwrap_or_default(),std::env::var("USERNAME").unwrap_or_default())),
        "get_agent_version"=>Ok(format!("Daiki Remote MCP Rust candidate {} (development snapshot)",env!("CARGO_PKG_VERSION"))),
        "list_searches"=>list_searches(guard,config),
        "get_more_search_results"=>get_more_search_results(guard,config,args),
        "get_file_info"=>{
            #[cfg(windows)] {
                checked_path(guard,explicit_path(args)?)?;
                fileinfo::get_file_info(guard,args)
            }
            #[cfg(not(windows))] { Err("windows_only".into()) }
        },
        "get_system_metrics"=>{
            #[cfg(windows)] { metrics::current_agent_metrics() }
            #[cfg(not(windows))] { Err("windows_only".into()) }
        },
        _=>Err("unknown_or_disabled_operation".into()),
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::sync::atomic::{AtomicU64,Ordering};
    static NONCE:AtomicU64=AtomicU64::new(0);
    fn fixture()->(PathBuf,AgentConfig,AllowedRoots){
        let root=std::env::temp_dir().join(format!("daiki-agent-ops-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        let cfg=AgentConfig{server:"https://example.test".into(),device_id:"test1".into(),allowed_roots:vec![root.clone()],allowed_executables:vec![],job_root:root.clone(),file_access_mode:"workdir_only".into()};
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        (root,cfg,guard)
    }
    #[test]
    fn read_only_job_control_plane_matches_helper_contract(){
        let (root,cfg,guard)=fixture();let id="a".repeat(32);let other="b".repeat(32);
        let job=root.join(format!("{id}.out"));let marker=root.join(format!("{id}.exit"));
        fs::write(&job,"hello world").unwrap();
        fs::write(root.join(format!("{id}.err")),"error stream").unwrap();
        fs::write(root.join(format!("session_{other}.out")),"session").unwrap();
        fs::write(root.join("fake.out"),"untracked").unwrap();
        let list=dispatch(&guard,&cfg,"get_active_jobs",&serde_json::json!({})).unwrap();
        assert!(list.contains(&format!("{id} pending_or_running")));
        assert!(list.contains(&format!("session_{other} pending_or_running")));
        assert!(!list.contains("fake"));
        fs::write(&marker,"0").unwrap();
        let args=serde_json::json!({"job_id":id,"offset":6});
        assert_eq!(dispatch(&guard,&cfg,"get_tool_result",&args).unwrap(),"next_offset=11\nworld");
        let list=dispatch(&guard,&cfg,"get_active_jobs",&serde_json::json!({})).unwrap();
        assert!(list.contains(&format!("{id} finished")));
        assert_eq!(dispatch(&guard,&cfg,"get_tool_result",&serde_json::json!({"job_id":id,"stream":"err"})).unwrap(),"next_offset=12\nerror stream");
        assert_eq!(dispatch(&guard,&cfg,"get_tool_result",&serde_json::json!({"job_id":"f".repeat(32)})).unwrap(),"output_pending_or_not_found");
        assert_eq!(dispatch(&guard,&cfg,"get_tool_result",&serde_json::json!({"job_id":"../private"})).unwrap_err(),"invalid_job_id");
        assert_eq!(dispatch(&guard,&cfg,"get_tool_result",&serde_json::json!({"job_id":id,"stream":"../private"})).unwrap_err(),"invalid_stream");
        fs::write(&marker,format!("0{}"," ".repeat(100))).unwrap();
        assert_eq!(dispatch(&guard,&cfg,"read_process_output",&serde_json::json!({"job_id":id})).unwrap_err(),"invalid_job_exit");
        assert!(dispatch(&guard,&cfg,"get_agent_version",&serde_json::json!({})).unwrap().contains("Rust candidate"));
        assert!(dispatch(&guard,&cfg,"who_am_i",&serde_json::json!({})).unwrap().contains("computer="));
        assert!(dispatch(&guard,&cfg,"kill_process",&serde_json::json!({})).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn reads_small_and_paged_text_with_exact_headers(){
        let (root,_,guard)=fixture();
        let f=root.join("example.txt");
        fs::write(&f,b"alpha\r\nbeta\nlast").unwrap();
        let a=serde_json::json!({"path":f.display().to_string()});
        assert_eq!(read_file(&guard,&a).unwrap(),"alpha\nbeta\nlast");
        let b=serde_json::json!({"path":f.display().to_string(),"offset":1,"length":2});
        assert_eq!(read_file(&guard,&b).unwrap(),"offset=1;lines=2;content:\nbeta\nlast");
        let c=serde_json::json!({"path":f.display().to_string(),"offset":-1,"length":1});
        assert_eq!(read_file(&guard,&c).unwrap(),"offset=2;lines=1;content:\nlast");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_out_of_root_and_unsupported_office(){
        let (root,_,guard)=fixture();
        let parent=root.parent().unwrap().to_path_buf();
        let p=parent.join(format!("outside-agent-tests-{}-{}.txt",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::write(&p,b"outside").unwrap();
        assert!(read_file(&guard,&serde_json::json!({"path":p.display().to_string()})).is_err());
        let pdf=root.join("case.pdf");
        fs::write(&pdf,b"dummy").unwrap();
        assert_eq!(read_file(&guard,&serde_json::json!({"path":pdf.display().to_string()})).unwrap_err(),"office_document_not_yet_migrated");
        fs::remove_file(p).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_unbounded_line_instead_of_allocating_entire_file(){
        let (root,_,guard)=fixture();
        let f=root.join("large.txt");fs::write(&f,vec![b'a';70_000]).unwrap();
        let args=serde_json::json!({"path":f.display().to_string(),"offset":0,"length":1});
        assert_eq!(read_file(&guard,&args).unwrap_err(),"line_exceeds_60k");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn batch_read_preserves_crlf_and_platform_trailer(){
        let (root,_,guard)=fixture();
        let file=root.join("batch.txt");
        fs::write(&file,b"alpha\r\nbeta\n").unwrap();
        let path=file.display().to_string();
        let response=read_multiple_files(&guard,&serde_json::json!({"paths":[path]})).unwrap();
        assert!(response.contains("alpha\r\nbeta\n"));
        assert!(response.ends_with("\n----\n\r\n"));
        assert_eq!(read_file(&guard,&serde_json::json!({"path":path})).unwrap(),"alpha\nbeta\n");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn small_text_normalizes_crlf_to_match_installed_agent(){
        let (root,_,guard)=fixture();
        let file=root.join("line_endings.txt");
        fs::write(&file,b"alpha\r\nbeta\r\n").unwrap();
        let path=file.display().to_string();
        assert_eq!(read_file(&guard,&serde_json::json!({"path":path})).unwrap(),"alpha\nbeta\n");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn utf8_bom_is_removed_and_invalid_utf8_fails_closed(){
        let (root,_,guard)=fixture();
        let file=root.join("utf8.txt");
        fs::write(&file,b"\xef\xbb\xbfhello\nworld").unwrap();
        let path=file.display().to_string();
        assert_eq!(read_file(&guard,&serde_json::json!({"path":path})).unwrap(),"hello\nworld");
        assert_eq!(read_file(&guard,&serde_json::json!({"path":path,"offset":0,"length":1})).unwrap(),
            "offset=0;lines=1;content:\nhello");
        fs::write(&file,[0xff,0xfe,0xfd]).unwrap();
        assert_eq!(read_file(&guard,&serde_json::json!({"path":path})).unwrap_err(),
            "text_encoding_not_utf8");
        assert_eq!(read_file(&guard,&serde_json::json!({"path":path,"offset":0,"length":1})).unwrap_err(),
            "text_encoding_not_utf8");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn paging_rejects_line_above_limit_but_accepts_exact_boundary(){
        let (root,_,guard)=fixture();
        let file=root.join("boundary.txt");
        let args=serde_json::json!({"path":file.display().to_string(),"offset":0,"length":1});
        fs::write(&file,vec![b'x';MAX_LINE_BYTES]).unwrap();
        let value=read_file(&guard,&args).unwrap();
        assert_eq!(value.len(),"offset=0;lines=1;content:\n".len()+MAX_LINE_BYTES);
        fs::write(&file,vec![b'x';MAX_LINE_BYTES+1]).unwrap();
        assert_eq!(read_file(&guard,&args).unwrap_err(),"line_exceeds_60k");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn lists_directory_and_denies_unknown_execution(){
        let (root,cfg,guard)=fixture();
        let d=root.join("nested");fs::create_dir_all(&d).unwrap();
        fs::write(root.join("text.txt"),b"x").unwrap();
        let args=serde_json::json!({"path":root.display().to_string()});
        let list=list_directory(&guard,&args).unwrap();
        assert!(list.contains("[DIR] nested"));
        assert!(list.contains("[FILE] text.txt"));
        assert_eq!(dispatch(&guard,&cfg,"start_process",&args).unwrap_err(),"unknown_or_disabled_operation");
        fs::remove_dir_all(root).unwrap();
    }
}
