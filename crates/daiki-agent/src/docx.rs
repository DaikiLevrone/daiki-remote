//! Bounded DOCX main-document extraction; no external programs or entity resolution.
use quick_xml::{Reader, events::Event};
use serde_json::Value;
use std::{fs::File, io::{Read, Cursor}, path::Path};

const MAX_ARCHIVE:u64=64*1024*1024;
const MAX_XML:u64=8*1024*1024;
const MAX_OUTPUT:usize=59_000;

fn paragraphs(xml:&[u8])->Result<Vec<String>,String>{
    let mut reader=Reader::from_reader(Cursor::new(xml));
    let mut buf=Vec::new();
    let mut result=Vec::new();
    let mut current=String::new();
    let mut in_p=false;
    let mut in_text=false;
    let mut depth=0usize;
    loop {
        match reader.read_event_into(&mut buf).map_err(|_|"docx_invalid_xml")? {
            Event::Start(e)=>{
                depth+=1;
                if depth>128{return Err("docx_xml_depth".into());}
                match e.name().as_ref(){
                    b"w:p"=>{if in_p{return Err("docx_nested_paragraph".into());} in_p=true;current.clear();},
                    b"w:t" if in_p=>in_text=true,
                    _=>{}
                }
            },
            Event::End(e)=>{
                match e.name().as_ref(){
                    b"w:t"=>in_text=false,
                    b"w:p" if in_p=>{
                        if result.len()>=100_000{return Err("docx_paragraph_limit".into());}
                        result.push(std::mem::take(&mut current));in_p=false;in_text=false;
                    },
                    _=>{}
                }
                depth=depth.checked_sub(1).ok_or("docx_invalid_xml")?;
            },
            Event::Empty(e) if e.name().as_ref()==b"w:p"=>{
                if in_p{return Err("docx_nested_paragraph".into());}
                if result.len()>=100_000{return Err("docx_paragraph_limit".into());}
                result.push(String::new());
            },
            Event::Empty(e) if in_p=>{
                match e.name().as_ref(){
                    b"w:tab"=>current.push('\t'),
                    b"w:br"|b"w:cr"=>current.push('\n'),
                    _=>{}
                }
            },
            Event::Text(e) if in_text=>{
                let s=e.unescape().map_err(|_|"docx_invalid_text")?;
                if current.len().saturating_add(s.len())>MAX_OUTPUT{return Err("docx_paragraph_too_large".into());}
                current.push_str(&s);
            },
            Event::DocType(_)=>return Err("docx_doctype_rejected".into()),
            Event::Eof=>{if depth!=0||in_p{return Err("docx_invalid_xml".into());}break;},
            _=>{}
        }
        if current.len()>MAX_OUTPUT{return Err("docx_paragraph_too_large".into());}
        buf.clear();
    }
    Ok(result)
}

pub fn read_docx(path:&Path,args:&Value)->Result<String,String>{
    if args.get("byte_offset").is_some()||args.get("imageBase64").and_then(Value::as_bool)==Some(true){
        return Err("docx_unsupported_option".into());
    }
    let file=File::open(path).map_err(|_|"docx_open_failed")?;
    let meta=file.metadata().map_err(|_|"docx_stat_failed")?;
    if !meta.is_file()||meta.len()>MAX_ARCHIVE{return Err("docx_archive_size".into());}
    // Validate and parse a bounded snapshot rather than a mutable archive handle.
    let mut snapshot=Vec::new();
    file.take(MAX_ARCHIVE+1).read_to_end(&mut snapshot).map_err(|_|"docx_read_failed")?;
    if snapshot.len() as u64>MAX_ARCHIVE{return Err("docx_archive_size".into());}
    let mut archive=zip::ZipArchive::new(Cursor::new(snapshot)).map_err(|_|"docx_invalid_zip")?;
    if archive.len()>4096{return Err("docx_entry_limit".into());}
    let mut entry=archive.by_name("word/document.xml").map_err(|_|"docx_missing_document")?;
    if entry.size()>MAX_XML{return Err("docx_xml_size".into());}
    let mut xml=Vec::new();
    (&mut entry).take(MAX_XML+1).read_to_end(&mut xml).map_err(|_|"docx_read_failed")?;
    if xml.len() as u64>MAX_XML{return Err("docx_xml_size".into());}
    let rows=paragraphs(&xml)?;
    let offset=match args.get("offset"){None=>0,Some(v)=>v.as_i64().ok_or("invalid_offset")?};
    let start=if offset<0{rows.len().saturating_sub(offset.unsigned_abs().min(usize::MAX as u64) as usize)}else{(offset as u64).min(rows.len() as u64) as usize};
    let count=match args.get("length"){None=>1000,Some(v)=>v.as_u64().filter(|n|(1..=1000).contains(n)).ok_or("invalid_length")? as usize};
    let mut output=String::new();
    let mut next=start;
    for row in rows.iter().skip(start).take(count){
        let sep=usize::from(next>start);
        if output.len()+sep+row.len()>MAX_OUTPUT{break;}
        if sep!=0{output.push('\n');}
        output.push_str(row);next+=1;
    }
    Ok(format!("offset={start};lines={};next_offset={next};eof={};content:\n{output}",next-start,next==rows.len()))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn extracts_runs_entities_and_tabs(){
        let xml=br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>A &amp; B</w:t><w:tab/><w:t>C</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(paragraphs(xml).unwrap(),vec!["A & B\tC","Second"]);
    }
    #[test]
    fn preserves_empty_paragraphs(){
        assert_eq!(paragraphs(br#"<w:body><w:p/><w:p><w:r><w:t>A</w:t></w:r></w:p><w:p/></w:body>"#).unwrap(),vec!["","A",""]);
    }
    #[test]
    fn rejects_dtd_and_truncated_xml(){
        assert!(paragraphs(b"<!DOCTYPE x [<!ENTITY a 'x'>]><x/>").is_err());
        assert!(paragraphs(b"<w:p><w:t>broken").is_err());
    }
}
