//! Read-only search-session parity for DaikiReadTools (legacy SearchFile/MoreSearch/ListSearches).
//! Candidate: does not start new searches, write data or change production.
use daiki_contract::{AgentConfig, AllowedRoots};
use serde_json::Value;
use std::{fs, io::{BufRead, BufReader}, path::{Path, PathBuf}};

const MAX_SEARCH_SESSIONS: usize = 100;
const MAX_PAGE_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 64 * 1024;
const MAX_PAGE_BYTES: usize = 900_000;

fn search_id(args: &Value) -> Result<&str, String> {
    let id = args.get("sessionId").and_then(Value::as_str)
        .or_else(|| args.get("session_id").and_then(Value::as_str))
        .ok_or("invalid_search_id")?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err("invalid_search_id".into());
    }
    Ok(id)
}

fn job_root(cfg: &AgentConfig, allowed: &AllowedRoots) -> Result<PathBuf, String> {
    let p = allowed.check_existing(&cfg.job_root)?;
    if !p.is_dir() { return Err("invalid_job_root".into()); }
    Ok(p)
}
fn search_path(root: &Path, id: &str) -> PathBuf {
    root.join(format!("search_{id}.txt"))
}
fn param_i32(args: &Value, key: &str, default: i32) -> i32 {
    args.get(key).and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok()).unwrap_or(default)
}

pub fn list_searches(cfg: &AgentConfig, allowed: &AllowedRoots) -> Result<String,String> {
    let root = job_root(cfg,allowed)?;
    let mut matches = Vec::new();
    for entry in fs::read_dir(&root).map_err(|e|format!("search_list_failed:{e}"))? {
        let entry = entry.map_err(|e|format!("search_entry_failed:{e}"))?;
        if !entry.file_type().map_err(|e|format!("search_type_failed:{e}"))?.is_file() { continue; }
        let filename = entry.file_name();
        let Some(filename) = filename.to_str() else { continue };
        if !filename.starts_with("search_") || !filename.ends_with(".txt") { continue; }
        let file = entry.path();
        if allowed.check_existing(&file).is_err() { continue; }
        let name = filename.strip_suffix(".txt").unwrap_or(filename);
        matches.push(name.to_owned());
        if matches.len() == MAX_SEARCH_SESSIONS { break; }
    }
    Ok(matches.join("\n"))
}

/// Consume at most MAX_LINE_BYTES per line, even if a corrupted search file
/// contains a multi-megabyte line without any newline separator.
fn next_bounded_line<R: BufRead>(reader: &mut R) -> Result<Option<Vec<u8>>, String> {
    let mut line=Vec::new();
    loop {
        let chunk=reader.fill_buf().map_err(|e|format!("search_read_failed:{e}"))?;
        if chunk.is_empty() {
            return Ok(if line.is_empty(){None}else{Some(line)});
        }
        let end=chunk.iter().position(|b|*b==b'\n');
        let count=end.unwrap_or(chunk.len());
        if line.len().saturating_add(count)>MAX_LINE_BYTES {
            return Err("search_line_too_long".into());
        }
        line.extend_from_slice(&chunk[..count]);
        reader.consume(count+usize::from(end.is_some()));
        if end.is_some(){return Ok(Some(line));}
    }
}

pub fn get_more_search_results(cfg: &AgentConfig, allowed: &AllowedRoots, args: &Value) -> Result<String,String> {
    let id = search_id(args)?;
    let root = job_root(cfg, allowed)?;
    let path = search_path(&root,id);
    if !path.exists() { return Ok("session_not_found".into()); }
    let path = allowed.check_existing(&path)?;
    let metadata = fs::metadata(&path).map_err(|e|format!("search_meta_failed:{e}"))?;
    if !metadata.is_file() { return Err("search_not_regular_file".into()); }
    let skip = param_i32(args, "offset", 0).max(0) as usize;
    let limit = param_i32(args, "length", 100).clamp(1, MAX_PAGE_LINES as i32) as usize;
    let mut reader = BufReader::with_capacity(8 * 1024, fs::File::open(&path).map_err(|e|format!("search_read_failed:{e}"))?);
    let mut result = String::new();
    let mut taken = 0usize;
    let mut seen = 0usize;
    loop {
        if seen >= skip && taken >= limit { break; }
        let Some(mut bytes)=next_bounded_line(&mut reader)? else { break; };
        if seen >= skip {
            if bytes.ends_with(&[b'\r']) { bytes.pop(); }
            let line = String::from_utf8(bytes).map_err(|_|"search_invalid_utf8".to_string())?;
            let extra = line.len() + usize::from(taken>0);
            if result.len() + extra > MAX_PAGE_BYTES { return Err("search_page_too_large".into()); }
            if taken > 0 { result.push('\n'); }
            result.push_str(&line);
            taken += 1;
        }
        seen += 1;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NONCE: AtomicU64 = AtomicU64::new(0);
    fn fixture() -> (PathBuf, AgentConfig, AllowedRoots) {
        let p=std::env::temp_dir().join(format!("daiki-search-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&p).unwrap();
        let cfg=AgentConfig {server:"https://test.invalid".into(),device_id:"qa-test".into(),
          allowed_roots:vec![p.clone()],allowed_executables:vec![],job_root:p.clone(),
          file_access_mode:"workdir_only".into()};
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        (p,cfg,guard)
    }
    #[test]
    fn list_and_page_search_session_match_csharp_contract() {
        let (root,cfg,guard)=fixture();
        let id="a".repeat(32);
        fs::write(search_path(&root,&id),"first\r\nsecond\r\nthird\r\n").unwrap();
        assert_eq!(list_searches(&cfg,&guard).unwrap(),format!("search_{id}"));
        assert_eq!(get_more_search_results(&cfg,&guard,&serde_json::json!({"sessionId":id,"offset":1,"length":2})).unwrap(),"second\nthird");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refuses_traversal_and_returns_not_found() {
        let (root,cfg,guard)=fixture();
        assert!(get_more_search_results(&cfg,&guard,&serde_json::json!({"sessionId":"../config"})).is_err());
        assert_eq!(get_more_search_results(&cfg,&guard,&serde_json::json!({"session_id":"f".repeat(32)})).unwrap(),"session_not_found");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn oversized_single_line_is_rejected_without_unbounded_buffer() {
        let (root,cfg,guard)=fixture();
        let id="c".repeat(32);
        fs::write(search_path(&root,&id),vec![b'x'; 2*1024*1024]).unwrap();
        let result=get_more_search_results(&cfg,&guard,&serde_json::json!({"sessionId":id}));
        assert_eq!(result.unwrap_err(),"search_line_too_long");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn stops_reading_after_page_is_complete() {
        let (root,cfg,guard)=fixture();
        let id="d".repeat(32);
        let mut content=b"first\n".to_vec();
        content.extend(vec![b'y'; 2*1024*1024]);
        fs::write(search_path(&root,&id),content).unwrap();
        let result=get_more_search_results(&cfg,&guard,&serde_json::json!({"sessionId":id,"length":1}));
        assert_eq!(result.unwrap(),"first");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn clamps_negative_offset_and_page_limit() {
        let (root,cfg,guard)=fixture();
        let id="b".repeat(32);
        let lines=(0..600).map(|n|n.to_string()).collect::<Vec<_>>().join("\n");
        fs::write(search_path(&root,&id),lines).unwrap();
        let page=get_more_search_results(&cfg,&guard,&serde_json::json!({"sessionId":id,"offset":-10,"length":10000})).unwrap();
        assert_eq!(page.lines().count(),MAX_PAGE_LINES);
        assert_eq!(page.lines().next(),Some("0"));
        assert_eq!(page.lines().last(),Some("499"));
        fs::remove_dir_all(root).unwrap();
    }
}