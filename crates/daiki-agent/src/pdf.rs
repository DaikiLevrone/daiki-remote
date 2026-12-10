//! Experimental PDF text extraction for isolated QA only.
//! Do not dispatch remote requests until parser resource isolation is verified.
use std::{fs::File, io::Read, path::Path};
use serde_json::Value;
const MAX_INPUT: u64 = 16 * 1024 * 1024;
const MAX_OUTPUT: usize = 59_000;

fn pagination(args: &Value) -> Result<(i64, usize), String> {
    if !args.is_object() { return Err("invalid_arguments".into()); }
    let offset = match args.get("offset") {
        None => 0,
        Some(v) => v.as_i64().ok_or("invalid_offset")?,
    };
    let length = match args.get("length") {
        None => 1,
        Some(v) => v.as_u64().filter(|n| (1..=10).contains(n)).ok_or("invalid_length")? as usize,
    };
    Ok((offset, length))
}

pub fn read_pdf(path: &Path, args: &Value) -> Result<String, String> {
    let (offset, length) = pagination(args)?;
    let file = File::open(path).map_err(|_| "pdf_open_failed")?;
    let meta = file.metadata().map_err(|_| "pdf_stat_failed")?;
    if !meta.is_file() || meta.len() > MAX_INPUT {
        return Err("pdf_input_limit".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_INPUT + 1).read_to_end(&mut bytes).map_err(|_| "pdf_read_failed")?;
    if bytes.len() as u64 > MAX_INPUT { return Err("pdf_input_limit".into()); }
    if !bytes.starts_with(b"%PDF-") { return Err("pdf_invalid_header".into()); }
    let doc = lopdf::Document::load_mem(&bytes).map_err(|_| "pdf_parse_failed")?;
    if doc.is_encrypted() { return Err("pdf_encrypted".into()); }
    let pages = doc.get_pages();
    let total = pages.len();
    if total > 10_000 { return Err("pdf_page_limit".into()); }
    let start = if offset < 0 { total.saturating_sub(offset.unsigned_abs().min(total as u64) as usize) }
        else { (offset as u64).min(total as u64) as usize };
    let mut output = String::new();
    let mut count = 0;
    for (&page, _) in pages.iter().skip(start).take(length) {
        let text = doc.extract_text(&[page]).map_err(|_| "pdf_text_extract_failed")?;
        let header = format!("page={page}\n");
        if output.len().saturating_add(header.len()).saturating_add(text.len()).saturating_add(1) > MAX_OUTPUT {
            if count == 0 { return Err("pdf_page_output_limit".into()); }
            break;
        }
        output.push_str(&header);
        output.push_str(&text);
        output.push('\n');
        count += 1;
    }
    Ok(format!("offset={start};pages={count};next_offset={};eof={};content:\n{output}", start+count, start+count==total))
}

#[cfg(test)]
mod tests {
    use super::*;
    // Real minimal PDF with xref, a shared font, and multiple independent pages.
    // Fixtures are generated locally; no user document or production path is read.
    fn fixture_pdf(pages:&[&str])->Vec<u8>{
        let mut objects=Vec::<String>::new();
        objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
        let kids=(0..pages.len()).map(|i|format!("{} 0 R",4+i*2)).collect::<Vec<_>>().join(" ");
        objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {} >>",pages.len()));
        objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into());
        for (i,text) in pages.iter().enumerate(){
            let contents=5+i*2;
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {contents} 0 R >>"));
            let stream=format!("BT /F1 12 Tf 50 750 Td ({text}) Tj ET");
            objects.push(format!("<< /Length {} >>\nstream\n{stream}\nendstream",stream.len()));
        }
        let mut bytes=b"%PDF-1.4\n".to_vec();let mut offsets=vec![0usize];
        for (i,obj) in objects.iter().enumerate(){
            offsets.push(bytes.len());bytes.extend_from_slice(format!("{} 0 obj\n{obj}\nendobj\n",i+1).as_bytes());
        }
        let xref=bytes.len();
        bytes.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n",offsets.len()).as_bytes());
        for offset in offsets.iter().skip(1){bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());}
        bytes.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",offsets.len()).as_bytes());
        bytes
    }
    struct Fixture(std::path::PathBuf);
    impl Fixture{
        fn new(bytes:&[u8])->Self{
            use std::sync::atomic::{AtomicU64,Ordering};
            static NEXT:AtomicU64=AtomicU64::new(0);
            let p=std::env::temp_dir().join(format!("daiki-pdf-real-{}-{}.pdf",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            std::fs::write(&p,bytes).unwrap();Self(p)
        }
    }
    impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    #[test]
    fn valid_pdf_extracts_and_pages_real_document(){
        let f=Fixture::new(&fixture_pdf(&["First page","Second page","Third page"]));
        let first=read_pdf(&f.0,&serde_json::json!({"offset":0,"length":1})).unwrap();
        assert!(first.starts_with("offset=0;pages=1;next_offset=1;eof=false;content:\npage=1\n"),"{first}");
        assert!(first.contains("First page")&&!first.contains("Second page"),"{first}");
        let tail=read_pdf(&f.0,&serde_json::json!({"offset":-2,"length":2})).unwrap();
        assert!(tail.starts_with("offset=1;pages=2;next_offset=3;eof=true;content:\npage=2\n"),"{tail}");
        assert!(tail.contains("Second page")&&tail.contains("Third page")&&!tail.contains("First page"),"{tail}");
        let end=read_pdf(&f.0,&serde_json::json!({"offset":100,"length":1})).unwrap();
        assert_eq!(end,"offset=3;pages=0;next_offset=3;eof=true;content:\n");
    }
    #[test]
    fn rejects_pdf_exceeding_input_cap_before_parsing(){
        let f=Fixture::new(b"%PDF-1.4\n");
        std::fs::OpenOptions::new().write(true).open(&f.0).unwrap().set_len(MAX_INPUT+1).unwrap();
        assert_eq!(read_pdf(&f.0,&serde_json::json!({})).unwrap_err(),"pdf_input_limit");
    }
    #[test]
    fn rejects_truncated_pdf_with_valid_header(){
        let f=Fixture::new(b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\n");
        assert_eq!(read_pdf(&f.0,&serde_json::json!({})).unwrap_err(),"pdf_parse_failed");
    }
    #[test]
    fn pagination_rejects_invalid_requests_before_io() {
        let missing = Path::new("nonexistent-daiki-pdf-fixture.pdf");
        for (args, expected) in [
            (serde_json::json!({"length": 0}), "invalid_length"),
            (serde_json::json!({"length": 11}), "invalid_length"),
            (serde_json::json!({"offset": "1"}), "invalid_offset"),
            (serde_json::json!(null), "invalid_arguments"),
        ] {
            assert_eq!(read_pdf(missing, &args).unwrap_err(), expected);
        }
        assert_eq!(pagination(&serde_json::json!({"offset": i64::MIN, "length": 10})).unwrap(), (i64::MIN, 10));
    }
    #[test]
    fn invalid_header_is_rejected() {
        let path = std::env::temp_dir().join(format!("daiki-pdf-invalid-{}.pdf", std::process::id()));
        std::fs::write(&path, b"not a pdf").unwrap();
        let result = read_pdf(&path, &serde_json::json!({}));
        std::fs::remove_file(path).unwrap();
        assert_eq!(result.unwrap_err(), "pdf_invalid_header");
    }
}
