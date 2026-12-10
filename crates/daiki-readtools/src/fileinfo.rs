//! Read-only file metadata parity with DaikiReadTools .NET get_file_info.
//! Legacy file times are UTC ISO 8601 with seven fractional digits (100 ns).
use daiki_contract::AllowedRoots;
use serde_json::Value;
use std::{fs, io::BufReader, path::Path};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct FileTime { low: u32, high: u32 }
#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct WinSystemTime {
    year: u16, month: u16, weekday: u16, day: u16,
    hour: u16, minute: u16, second: u16, milliseconds: u16,
}
#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(filetime: *const FileTime, output: *mut WinSystemTime) -> i32;
}
#[cfg(windows)]
fn utc_timestamp(ticks: u64) -> Result<String, String> {
    let ft=FileTime { low:ticks as u32, high:(ticks>>32) as u32 };
    let mut st=WinSystemTime::default();
    if unsafe { FileTimeToSystemTime(&ft, &mut st) } == 0 {
        return Err("windows_filetime_invalid".into());
    }
    Ok(format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:07}Z",
        st.year,st.month,st.day,st.hour,st.minute,st.second,
        ticks % 10_000_000))
}
#[cfg(windows)]
fn attributes_text(mask: u32) -> String {
    let attrs=[
        (0x1,"ReadOnly"),(0x2,"Hidden"),(0x4,"System"),
        (0x10,"Directory"),(0x20,"Archive"),(0x40,"Device"),
        (0x80,"Normal"),(0x100,"Temporary"),(0x200,"SparseFile"),
        (0x400,"ReparsePoint"),(0x800,"Compressed"),(0x1000,"Offline"),
        (0x2000,"NotContentIndexed"),(0x4000,"Encrypted"),
        (0x8000,"IntegrityStream"),(0x20000,"NoScrubData"),
    ];
    let names: Vec<&str>=attrs.iter().filter(|(bit,_)| mask & bit != 0)
        .map(|(_,name)|*name).collect();
    if names.is_empty() { format!("{mask}") } else { names.join(", ") }
}

pub(crate) fn human_path(p: &Path) -> String {
    let s=p.to_string_lossy();
    if let Some(x)=s.strip_prefix(r"\\?\UNC\") {return format!(r"\\{}",x);}
    if let Some(x)=s.strip_prefix(r"\\?\") {return x.to_string();}
    s.to_string()
}
fn file_type(path: &Path, is_directory: bool) -> &'static str {
    if is_directory { return "directory"; }
    let ext=path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "txt"|"log"|"json"|"md"|"csv"|"xml"|"html"|"cs"|"js"|"ts"|"ps1"|
        "cmd"|"py"|"ini"|"cfg"|"conf"|"config"|"yaml"|"yml"|"toml"|"sql"|
        "bat"|"sh"|"c"|"cpp"|"h"|"java"|"svg"|"csproj"|"sln"=>"text",
        "pdf"=>"pdf",
        "docx"=>"docx",
        "xlsx"|"xlsm"|"xls"=>"excel",
        "png"|"jpg"|"jpeg"|"webp"=>"image",
        _ => "binary"
    }
}
fn count_lines(path: &Path) -> Result<usize,String> {
    // .NET StreamReader detects Unicode BOMs. Count CR/LF/CRLF as logical
    // lines with a fixed 8 KiB buffer, including across buffer boundaries.
    use std::io::{BufRead, Read};
    let file=fs::File::open(path).map_err(|e|format!("lines_open_failed:{e}"))?;
    let mut reader=BufReader::with_capacity(8*1024,file);
    let (encoding,bom_bytes)={
        let prefix=reader.fill_buf().map_err(|e|format!("lines_read_failed:{e}"))?;
        if prefix.starts_with(&[0xff,0xfe,0,0]) { (3u8,4usize) }
        else if prefix.starts_with(&[0,0,0xfe,0xff]) { (4u8,4usize) }
        else if prefix.starts_with(&[0xff,0xfe]) { (1u8,2usize) }
        else if prefix.starts_with(&[0xfe,0xff]) { (2u8,2usize) }
        else if prefix.starts_with(&[0xef,0xbb,0xbf]) { (0u8,3usize) }
        else { (0u8,0usize) }
    };
    reader.consume(bom_bytes);
    let width=if encoding==0 {1} else if encoding<=2 {2} else {4};
    let mut buf=[0u8;8192];
    let mut unit=[0u8;4];
    let mut stored=0usize;
    let mut count=0usize;
    let mut pending_data=false;
    let mut prev_cr=false;
    loop {
        let n=reader.read(&mut buf).map_err(|e|format!("lines_read_failed:{e}"))?;
        if n==0 {break;}
        for &byte in &buf[..n] {
            unit[stored]=byte;
            stored+=1;
            if stored<width {continue;}
            stored=0;
            let ch=match encoding {
                0 => unit[0] as u32,
                1 => u16::from_le_bytes([unit[0],unit[1]]) as u32,
                2 => u16::from_be_bytes([unit[0],unit[1]]) as u32,
                3 => u32::from_le_bytes(unit),
                4 => u32::from_be_bytes(unit),
                _ => unreachable!(),
            };
            match ch {
                13 => {count+=1;pending_data=false;prev_cr=true;},
                10 => {
                    if !prev_cr {count+=1;}
                    pending_data=false;
                    prev_cr=false;
                },
                _ => {pending_data=true;prev_cr=false;}
            }
        }
    }
    // A truncated code unit is decoded as a replacement character by StreamReader.
    if stored>0 {pending_data=true;}
    if pending_data {count+=1;}
    Ok(count)
}

pub fn get_file_info(guard: &AllowedRoots, args: &Value) -> Result<String,String> {
    let input=args.get("path").and_then(Value::as_str).filter(|s|!s.is_empty())
        .ok_or("missing_path")?;
    let path=guard.check_existing(Path::new(input))?;
    let metadata=fs::metadata(&path).map_err(|e|format!("metadata_failed:{e}"))?;
    let dir=metadata.is_dir();
    if !dir && !metadata.is_file(){return Err("unsupported_file_type".into());}
    let attrs=attributes_text(metadata.file_attributes());
    let mut out=format!(
        "path: {}\nsize: {}\ncreated: {}\nmodified: {}\naccessed: {}\nisDirectory: {}\nisFile: {}\nattributes: {}\n",
        human_path(&path), if dir{0}else{metadata.len()},
        utc_timestamp(metadata.creation_time())?,
        utc_timestamp(metadata.last_write_time())?,
        utc_timestamp(metadata.last_access_time())?,
        dir,!dir,attrs
    );
    let kind=file_type(&path,dir);
    if !dir {
        out.push_str(&format!("permissions: {}\n",
            if metadata.file_attributes() & 0x1 !=0 {"readonly"}else{"read-write"}));
    }
    out.push_str(&format!("fileType: {kind}"));
    if !dir && kind=="text" && metadata.len()<=8*1024*1024 {
        let count=count_lines(&path)?;
        out.push_str(&format!(
            "\nlineCount: {count}\nlastLine: {}\nappendPosition: {count}",
            if count==0{-1i64}else{count as i64 - 1}
        ));
    }
    // The legacy FileInfo uses StringBuilder.AppendLine (Windows CRLF),
    // while its DirectoryInfo result uses LF only. Preserve this contract.
    Ok(if dir { out } else { out.replace('\n', "\r\n") })
}

#[cfg(test)]
mod tests{
 use super::*;
 use daiki_contract::AgentConfig;
 use std::sync::atomic::{AtomicU64,Ordering};
 static NONCE:AtomicU64=AtomicU64::new(0);
 #[test]
 fn identifies_directory_and_text_file_without_internal_windows_prefix(){
  let p=std::env::temp_dir().join(format!("daiki-fileinfo-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
  fs::create_dir_all(&p).unwrap();
  let cfg=AgentConfig{server:"https://example.test".into(),device_id:"test-1".into(),allowed_roots:vec![p.clone()],allowed_executables:vec![],job_root:p.clone(),file_access_mode:"workdir_only".into()};
  let g=AllowedRoots::from_config(&cfg).unwrap();
  let dir=get_file_info(&g,&serde_json::json!({"path":p.to_string_lossy()})).unwrap();
  assert!(dir.contains("\nsize: 0\n"));
  assert!(dir.contains("\nfileType: directory"));
  assert!(!dir.contains(r"\\?\"));
  let file=p.join("sample.txt");
  fs::write(&file,"one\nsecond\n").unwrap();
  let txt=get_file_info(&g,&serde_json::json!({"path":file.to_string_lossy()})).unwrap();
  assert!(txt.contains("\r\nlineCount: 2\r\nlastLine: 1\r\nappendPosition: 2"));
  assert!(txt.contains("\r\nfileType: text\r\n"));
  fs::remove_dir_all(p).unwrap();
 }
 #[test]
 fn counts_cr_lf_and_crlf_like_dotnet() {
  let root=std::env::temp_dir().join(format!(
   "daiki-newlines-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
  fs::create_dir_all(&root).unwrap();
  let file=root.join("mixed.txt");
  fs::write(&file,b"a\r\nb\rc\nd").unwrap();
  assert_eq!(count_lines(&file).unwrap(),4);
  fs::write(&file,b"a\nb\n").unwrap();
  assert_eq!(count_lines(&file).unwrap(),2);
  fs::write(&file,b"\r\n").unwrap();
  assert_eq!(count_lines(&file).unwrap(),1);
  fs::write(&file,b"").unwrap();
  assert_eq!(count_lines(&file).unwrap(),0);
  fs::remove_dir_all(root).unwrap();
 }
 #[test]
 fn counts_utf16_le_and_be_streaming_like_dotnet() {
  let root=std::env::temp_dir().join(format!(
   "daiki-utf16-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
  fs::create_dir_all(&root).unwrap();
  let file=root.join("unicode.txt");
  let line=format!("{}\r\nsecond\r\n", "a".repeat(8192));
  for endian in ["le","be"] {
   let mut bytes=if endian=="le" { vec![0xff,0xfe] } else { vec![0xfe,0xff] };
   for unit in line.encode_utf16() {
    bytes.extend_from_slice(&if endian=="le" {unit.to_le_bytes()} else {unit.to_be_bytes()});
   }
   fs::write(&file,&bytes).unwrap();
   assert_eq!(count_lines(&file).unwrap(),2,"UTF16-{endian}");
  }
  fs::write(&file,[0xff,0xfe]).unwrap();
  assert_eq!(count_lines(&file).unwrap(),0);
  fs::write(&file,[0xef,0xbb,0xbf]).unwrap();
  assert_eq!(count_lines(&file).unwrap(),0);
  fs::remove_dir_all(root).unwrap();
 }
 #[test]
 fn counts_utf32_le_and_be_with_bom() {
  let root=std::env::temp_dir().join(format!(
   "daiki-utf32-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
  fs::create_dir_all(&root).unwrap();
  let file=root.join("unicode32.txt");
  let text=format!("{}\r\nsecond\r\n", "a".repeat(8200));
  for endian in ["le","be"] {
   let mut bytes=if endian=="le" {
    vec![0xff,0xfe,0,0]
   } else {
    vec![0,0,0xfe,0xff]
   };
   for ch in text.chars() {
    let unit=ch as u32;
    bytes.extend_from_slice(&if endian=="le" {unit.to_le_bytes()} else {unit.to_be_bytes()});
   }
   fs::write(&file,&bytes).unwrap();
   assert_eq!(count_lines(&file).unwrap(),2,"UTF32-{endian}");
  }
  fs::write(&file,[0xff,0xfe,0,0]).unwrap();
  assert_eq!(count_lines(&file).unwrap(),0);
  fs::write(&file,[0,0,0xfe,0xff]).unwrap();
  assert_eq!(count_lines(&file).unwrap(),0);
  fs::remove_dir_all(root).unwrap();
 }
 #[test]
 fn timestamp_has_seven_fractional_digits(){
  #[cfg(windows)] {
   let stamp=utc_timestamp(133_000_000_000_000_123).unwrap();
   assert!(stamp.ends_with(".0000123Z"));
  }
 }
}