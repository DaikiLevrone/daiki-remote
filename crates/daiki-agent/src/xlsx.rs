//! Candidate bounded XLSX/XLSM reader. No macros, external programs or network.
use calamine::{Reader, Xlsx};
use serde_json::Value;
use std::{fs::File, io::{Read, Cursor}, path::Path};

const MAX_ARCHIVE:u64=32*1024*1024;
const MAX_EXPANDED:u64=32*1024*1024;
const MAX_OUTPUT:usize=59_000;

fn column(s:&str)->Result<u32,String>{
    if s.is_empty()||s.len()>3{return Err("invalid_range".into());}
    let mut n=0u32;
    for b in s.bytes(){if !b.is_ascii_alphabetic(){return Err("invalid_range".into());}
        n=n*26+u32::from(b.to_ascii_uppercase()-b'A'+1);}
    if n>16384{return Err("invalid_range".into());} Ok(n-1)
}
fn cell(s:&str)->Result<(u32,u32),String>{
    let split=s.find(|c:char|c.is_ascii_digit()).ok_or("invalid_range")?;
    let c=column(&s[..split])?;
    let r=s[split..].parse::<u32>().map_err(|_|"invalid_range")?;
    if !(1..=1_048_576).contains(&r){return Err("invalid_range".into());}
    Ok((r-1,c))
}
fn bounds(s:&str)->Result<((u32,u32),(u32,u32)),String>{
    let (a,b)=s.split_once(':').unwrap_or((s,s));
    let a=cell(a)?;let b=cell(b)?;
    if a.0>b.0||a.1>b.1||b.0-a.0>=1000||b.1-a.1>=256{return Err("range_limit".into());}
    Ok((a,b))
}
// Calamine 0.26 classifies sheet targets by their second path component,
// not by the filename extension or relationship Type. Inspect every possible
// sheet target (including chart/dialog sheets), reject noncanonical paths.
fn sheet_entry(name:&str)->Result<bool,String>{
    let lower=name.to_ascii_lowercase();
    let candidate=["xl/worksheets","xl/chartsheets","xl/dialogsheets"].iter()
        .any(|p|lower==*p||lower.starts_with(&format!("{p}/")));
    if !candidate{return Ok(false);}
    if name.ends_with('/') {return Ok(false);}
    if !lower.ends_with(".xml")||name.contains('\\')||name.contains('%')||
        name.split('/').any(|part|part.is_empty()||part=="."||part==".."){
        return Err("xlsx_noncanonical_sheet_target".into());
    }
    Ok(true)
}
// Reject oversized sparse grids before Calamine allocates a dense Range.
fn validate_sheet_xml(xml:&[u8])->Result<(),String>{
    use quick_xml::{Reader,events::Event};
    let mut reader=Reader::from_reader(xml);
    let mut buf=Vec::new();
    let (mut max_r,mut max_c)=(0u32,0u32);
    loop{
        match reader.read_event_into(&mut buf).map_err(|_|"xlsx_invalid_xml")?{
            Event::Start(e)|Event::Empty(e)=>{
                let name=e.local_name();
                let key=match name.as_ref(){b"c"=>b"r".as_slice(),b"dimension"=>b"ref".as_slice(),_=>b"".as_slice()};
                if name.as_ref()==b"row"{
                    for attr in e.attributes(){let attr=attr.map_err(|_|"xlsx_invalid_attribute")?;
                        if attr.key.as_ref()==b"r"{let value=attr.decode_and_unescape_value(&reader).map_err(|_|"xlsx_invalid_attribute")?;
                            let r=value.parse::<u32>().map_err(|_|"invalid_range")?;
                            if !(1..=1_048_576).contains(&r){return Err("invalid_range".into());}
                            max_r=max_r.max(r);
                            if u64::from(max_r)*u64::from(max_c.max(1))>1_000_000{return Err("xlsx_sparse_grid_limit".into());}
                        }
                    }
                }
                if !key.is_empty(){
                    for attr in e.attributes(){
                        let attr=attr.map_err(|_|"xlsx_invalid_attribute")?;
                        if attr.key.as_ref()!=key{continue;}
                        let value=attr.decode_and_unescape_value(&reader).map_err(|_|"xlsx_invalid_attribute")?;
                        for part in value.split(':'){
                            let (r,c)=cell(part)?;
                            max_r=max_r.max(r+1);max_c=max_c.max(c+1);
                            if u64::from(max_r)*u64::from(max_c)>1_000_000{return Err("xlsx_sparse_grid_limit".into());}
                        }
                    }
                }
            },
            Event::DocType(_)=>return Err("xlsx_doctype_rejected".into()),
            Event::Eof=>break,
            _=>{}
        }
        buf.clear();
    }
    Ok(())
}
pub fn read_xlsx(path:&Path,args:&Value)->Result<String,String>{
    if args.get("byte_offset").is_some()||args.get("imageBase64").and_then(Value::as_bool)==Some(true){
        return Err("xlsx_unsupported_option".into());
    }
    let mut file=File::open(path).map_err(|_|"xlsx_open_failed")?;
    let meta=file.metadata().map_err(|_|"xlsx_stat_failed")?;
    if !meta.is_file()||meta.len()>MAX_ARCHIVE{return Err("xlsx_archive_size".into());}
    // Snapshot bounded compressed bytes so validation and parsing see identical input.
    let mut snapshot=Vec::new();
    (&mut file).take(MAX_ARCHIVE+1).read_to_end(&mut snapshot).map_err(|_|"xlsx_read_failed")?;
    if snapshot.len() as u64>MAX_ARCHIVE{return Err("xlsx_archive_size".into());}
    // Validate actual decompressed byte counts before handing the snapshot to the parser.
    {
        let mut zip=zip::ZipArchive::new(Cursor::new(snapshot.as_slice())).map_err(|_|"xlsx_invalid_zip")?;
        if zip.len()>2048{return Err("xlsx_entry_limit".into());}
        let mut total=0u64;
        let mut seen=std::collections::HashSet::new();
        for i in 0..zip.len(){
            let mut entry=zip.by_index(i).map_err(|_|"xlsx_entry_failed")?;
            if !seen.insert(entry.name().to_ascii_lowercase()){return Err("xlsx_duplicate_entry".into());}
            if entry.size()>MAX_EXPANDED-total{return Err("xlsx_expanded_limit".into());}
            let remaining=MAX_EXPANDED-total;
            let worksheet=sheet_entry(entry.name())?;
            let n=if worksheet{
                let mut xml=Vec::new();
                (&mut entry).take(remaining+1).read_to_end(&mut xml).map_err(|_|"xlsx_decompress_failed")?;
                if xml.len() as u64>remaining{return Err("xlsx_expanded_limit".into());}
                validate_sheet_xml(&xml)?;
                xml.len() as u64
            }else{
                std::io::copy(&mut (&mut entry).take(remaining+1),&mut std::io::sink()).map_err(|_|"xlsx_decompress_failed")?
            };
            if n>remaining{return Err("xlsx_expanded_limit".into());} total+=n;
        }
    }
    let mut book:Xlsx<Cursor<Vec<u8>>>=Xlsx::new(Cursor::new(snapshot)).map_err(|_|"xlsx_parse_failed")?;
    let names=book.sheet_names();
    let sheet=match args.get("sheet"){
        None=>names.first().cloned().ok_or("xlsx_no_sheets")?,
        Some(v)=>{let s=v.as_str().ok_or("invalid_sheet")?;
            if let Some(name)=names.iter().find(|n|n.as_str()==s){name.clone()}
            else{let i=s.parse::<usize>().map_err(|_|"invalid_sheet")?;
                names.get(i).cloned().ok_or("invalid_sheet")?}}
    };
    let range=book.worksheet_range(&sheet).map_err(|_|"xlsx_sheet_failed")?;
    let (height,width)=range.get_size();
    if height.saturating_mul(width)>1_000_000{return Err("xlsx_cell_limit".into());}
    let origin=range.start().unwrap_or((0,0));
    let end=range.end().unwrap_or(origin);
    let (start,last)=if let Some(v)=args.get("range"){
        if args.get("offset").is_some()||args.get("length").is_some(){return Err("conflicting_range".into());}
        bounds(v.as_str().ok_or("invalid_range")?)?
    }else{
        let offset=match args.get("offset"){None=>0,Some(v)=>v.as_i64().ok_or("invalid_offset")?};
        let count=match args.get("length"){None=>100,Some(v)=>v.as_u64().filter(|n|(1..=1000).contains(n)).ok_or("invalid_length")? as usize};
        let skip=if offset<0{height.saturating_sub(offset.unsigned_abs().min(usize::MAX as u64) as usize)}else{(offset as u64).min(height as u64) as usize};
        if skip==height{return Ok("rows=0;eof=true;content:\n".into());}
        if width>256{return Err("xlsx_column_limit_use_range".into());}
        let r=origin.0+skip as u32;
        ((r,origin.1),((r+count as u32-1).min(end.0),end.1))
    };
    let mut output=String::new();let mut next=start.0;
    for r in start.0..=last.0{
        let mut row=String::new();
        for c in start.1..=last.1{
            if c>start.1{row.push('\t');}
            if let Some(value)=range.get_value((r,c)){
                let s=value.to_string().replace('\t'," ").replace('\r'," ").replace('\n'," ");
                if row.len().saturating_add(s.len())>MAX_OUTPUT{return Err("xlsx_row_too_large".into());}
                row.push_str(&s);
            }
        }
        let sep=usize::from(next>start.0);
        if output.len()+sep+row.len()>MAX_OUTPUT{
            if next==start.0{return Err("xlsx_row_too_large".into());}
            break;
        }
        if sep!=0{output.push('\n');}output.push_str(&row);next=r+1;
    }
    // Offset-based requests use offsets relative to the first used row.
    // Explicit ranges use absolute worksheet coordinates.
    let explicit=args.get("range").is_some();
    let base=if explicit{0}else{origin.0};
    let eof=if explicit{next>last.0}else{next>end.0};
    Ok(format!("offset={};rows={};next_offset={};eof={};content:\n{}",start.0-base,next-start.0,next-base,eof,output))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn checks_every_sheet_target_and_rejects_alternate_extensions(){
        assert_eq!(sheet_entry("xl/worksheets/sheet1.xml").unwrap(),true);
        assert_eq!(sheet_entry("xl/chartsheets/chart1.xml").unwrap(),true);
        assert_eq!(sheet_entry("xl/dialogsheets/dialog1.xml").unwrap(),true);
        assert!(sheet_entry("xl/worksheets/sheet1.bin").is_err());
        assert!(sheet_entry("xl/worksheets/../odd.xml").is_err());
        assert!(sheet_entry("xl/worksheets").is_err());
        assert_eq!(sheet_entry("xl/styles.xml").unwrap(),false);
    }
    #[test]fn sparse_and_explicit_row_limits(){
        assert!(validate_sheet_xml(br#"<worksheet><dimension ref="A1:XFD1048576"/></worksheet>"#).is_err());
        assert!(validate_sheet_xml(br#"<worksheet><row r="1048576"/></worksheet>"#).is_err());
        assert!(validate_sheet_xml(br#"<worksheet><row r="1"><c r="A1"/></row></worksheet>"#).is_ok());
        assert!(validate_sheet_xml(br#"<!DOCTYPE x [<!ENTITY a 'x'>]><worksheet/>"#).is_err());
    }
    #[test]fn validates_a1_ranges(){
        assert_eq!(bounds("B2:D5").unwrap(),((1,1),(4,3)));
        assert!(bounds("XFE1").is_err());assert!(bounds("A0").is_err());
        assert!(bounds("B2:A1").is_err());assert!(bounds("A1:A1001").is_err());
    }
}
