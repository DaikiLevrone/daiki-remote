//! Read-only job status and output operations with restricted paths.
//! Native candidate parity for DaikiReadTools Program.cs:Job, Result, Sessions.
use daiki_contract::{AgentConfig, AllowedRoots};
use serde_json::Value;
use std::{collections::VecDeque, fs, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}};

const MAX_OUTPUT_READ: usize = 65_536;
const MAX_SESSION_COUNT: usize = 150;
fn id(args: &Value) -> Result<&str, String> {
    let s = args.get("job_id").and_then(Value::as_str)
        .ok_or("invalid_job_id")?;
    if s.len() != 32 || !s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return Err("invalid_job_id".into());
    }
    Ok(s)
}
fn state_path(cfg: &AgentConfig, allowed: &AllowedRoots) -> Result<PathBuf, String> {
    let job_root = allowed.check_existing(&cfg.job_root)?;
    if !job_root.is_dir() { return Err("invalid_job_root".into()); }
    Ok(job_root)
}
fn job_path(root: &Path, job_id: &str, extension: &str) -> PathBuf {
    root.join(format!("{job_id}.{extension}"))
}
pub fn get_job_status(cfg: &AgentConfig, allowed: &AllowedRoots, args: &Value) -> Result<String,String> {
    let job_id = id(args)?;
    let root = state_path(cfg, allowed)?;
    let exit = job_path(&root, job_id, "exit");
    let out = job_path(&root, job_id, "out");
    if exit.is_file() {
        let safe_exit=allowed.check_existing(&exit)?;
        // A completed job's exit marker is a tiny integer, never an arbitrary output file.
        // Bound the read to prevent a corrupted marker from exhausting the agent memory.
        let metadata=fs::metadata(&safe_exit).map_err(|e|format!("status_metadata_failed:{e}"))?;
        if !metadata.is_file() || metadata.len()>64 { return Err("invalid_exit_marker".into()); }
        let text=fs::read_to_string(safe_exit).map_err(|e|format!("status_read_failed:{e}"))?;
        if text.trim().parse::<i32>().is_err() { return Err("invalid_exit_marker".into()); }
        return Ok(format!("finished;exit_code={text}"));
    }
    if out.is_file() {
        // Reject junction/symlink targets outside configured roots, even for status-only queries.
        allowed.check_existing(&out)?;
        return Ok("pending_or_running".into());
    }
    Ok("job_not_found".into())
}
pub fn get_tool_result(cfg: &AgentConfig, allowed: &AllowedRoots, args: &Value) -> Result<String,String> {
    let job_id = id(args)?;
    let root = state_path(cfg, allowed)?;
    let stream=args.get("stream").and_then(Value::as_str).unwrap_or("out");
    if stream != "out" && stream != "err" { return Err("invalid_stream".into()); }
    let path = job_path(&root, job_id, stream);
    if path.exists() { allowed.check_existing(&path)?; }
    let mut file = match fs::File::open(&path) {
        Ok(f)=>f,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => return Ok("output_pending_or_not_found".into()),
        Err(e)=>return Err(format!("output_open_failed:{e}")),
    };
    let meta=file.metadata().map_err(|e|format!("output_metadata_failed:{e}"))?;
    if !meta.is_file() { return Err("output_not_regular_file".into()); }
    let end=meta.len();
    // JSON may carry an offset larger than i64::MAX. Clamp to EOF rather than wrap or restart.
    let begin=args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let begin=begin.min(end);
    file.seek(SeekFrom::Start(begin)).map_err(|e|format!("output_seek_failed:{e}"))?;
    let mut buffer=vec![0u8; ((end - begin) as usize).min(MAX_OUTPUT_READ)];
    let n=file.read(&mut buffer).map_err(|e|format!("output_read_failed:{e}"))?;
    buffer.truncate(n);
    let text=String::from_utf8_lossy(&buffer);
    Ok(format!("next_offset={}\n{}",begin+n as u64,text))
}
pub fn get_active_jobs(cfg: &AgentConfig, allowed: &AllowedRoots) -> Result<String,String> {
    let root=state_path(cfg, allowed)?;
    // Retain only the most recent 150 enumerated entries, without unbounded allocation.
    let mut jobs=VecDeque::with_capacity(MAX_SESSION_COUNT);
    for entry in fs::read_dir(&root).map_err(|e|format!("jobs_list_failed:{e}"))? {
        let entry=entry.map_err(|e|format!("jobs_entry_failed:{e}"))?;
        let path=entry.path();
        if entry.file_type().map_err(|e|format!("file_type_failed:{e}"))?.is_symlink(){continue;}
        if path.extension().and_then(|e|e.to_str()) != Some("out") { continue; }
        let name=path.file_stem().and_then(|s|s.to_str()).unwrap_or("");
        // Legacy get_active_jobs also lists session_*.out; don't filter them.
        if allowed.check_existing(&path).is_err(){continue;}
        // A directory named *.out is not a job output; skip it without following links.
        if !entry.file_type().map_err(|e|format!("file_type_failed:{e}"))?.is_file(){continue;}
        let exit_path=job_path(&root,name,"exit");
        let done=exit_path.is_file() && allowed.check_existing(&exit_path).is_ok();
        if jobs.len() == MAX_SESSION_COUNT { jobs.pop_front(); }
        jobs.push_back(format!("{} {}",name,if done {"finished"}else{"pending_or_running"}));
    }
    Ok(jobs.into_iter().collect::<Vec<_>>().join("\n"))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn temp_env() -> (PathBuf, AgentConfig, AllowedRoots) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);
        let root=std::env::temp_dir().join(format!("daiki-native-jobs-{}-{}-{}",
             std::process::id(),
             std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
             NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        let cfg=AgentConfig {
            server:"https://test.invalid".into(),
            device_id:"jobtest-1".into(),
            allowed_roots:vec![root.clone()],
            allowed_executables:vec![],
            job_root:root.clone(),
            file_access_mode:"workdir_only".into()
        };
        let roots=AllowedRoots::from_config(&cfg).unwrap();
        (root,cfg,roots)
    }
    #[test]
    fn job_status_and_output_match_contract() {
        let (root,cfg,roots)=temp_env();
        let job="a".repeat(32);
        let args=serde_json::json!({"job_id":job});
        assert_eq!(get_job_status(&cfg,&roots,&args).unwrap(),"job_not_found");
        fs::write(root.join(format!("{job}.out")),"hello world").unwrap();
        assert_eq!(get_job_status(&cfg,&roots,&args).unwrap(),"pending_or_running");
        let fetched=get_tool_result(&cfg,&roots,&serde_json::json!({"job_id":job,"offset":6})).unwrap();
        assert_eq!(fetched,"next_offset=11\nworld");
        fs::write(root.join(format!("{job}.exit")),"0").unwrap();
        assert_eq!(get_job_status(&cfg,&roots,&args).unwrap(),"finished;exit_code=0");
        assert_eq!(get_active_jobs(&cfg,&roots).unwrap(),format!("{job} finished"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_corrupt_and_oversized_exit_markers() {
        let (root,cfg,roots)=temp_env();
        let id="e".repeat(32);
        let exit=root.join(format!("{id}.exit"));
        let args=serde_json::json!({"job_id":id});
        fs::write(&exit,vec![b'9';1024*1024]).unwrap();
        assert_eq!(get_job_status(&cfg,&roots,&args).unwrap_err(),"invalid_exit_marker");
        fs::write(&exit,"not-an-exit-code").unwrap();
        assert_eq!(get_job_status(&cfg,&roots,&args).unwrap_err(),"invalid_exit_marker");
        fs::write(&exit,"-1").unwrap();
        assert_eq!(get_job_status(&cfg,&roots,&args).unwrap(),"finished;exit_code=-1");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn includes_interactive_session_outputs_like_legacy() {
        let (root,cfg,roots)=temp_env();
        let sid="session_".to_owned() + &"a".repeat(32);
        fs::write(root.join(format!("{sid}.out")),"mock output").unwrap();
        fs::write(root.join(format!("{sid}.exit")),"0").unwrap();
        assert_eq!(get_active_jobs(&cfg,&roots).unwrap(),format!("{sid} finished"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn large_offset_is_clamped_and_negative_is_zero() {
        let (root,cfg,roots)=temp_env();
        let id="c".repeat(32);
        fs::write(root.join(format!("{id}.out")),"hello").unwrap();
        let huge=serde_json::json!({"job_id":id,"offset":u64::MAX});
        assert_eq!(get_tool_result(&cfg,&roots,&huge).unwrap(),"next_offset=5\n");
        let negative=serde_json::json!({"job_id":id,"offset":-9});
        assert_eq!(get_tool_result(&cfg,&roots,&negative).unwrap(),"next_offset=5\nhello");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn output_is_bounded_and_non_regular_files_are_rejected() {
        let (root,cfg,roots)=temp_env();
        let job="d".repeat(32);
        let output=root.join(format!("{job}.out"));
        fs::write(&output,vec![b'x'; 70_000]).unwrap();
        let args=serde_json::json!({"job_id":job});
        let first=get_tool_result(&cfg,&roots,&args).unwrap();
        assert!(first.starts_with("next_offset=65536\n"));
        assert_eq!(first.len(),"next_offset=65536\n".len()+65_536);
        let second=get_tool_result(&cfg,&roots,&serde_json::json!({"job_id":job,"offset":65_536})).unwrap();
        assert!(second.starts_with("next_offset=70000\n"));
        assert_eq!(second.len(),"next_offset=70000\n".len()+4_464);
        fs::remove_file(&output).unwrap();
        fs::create_dir(&output).unwrap();
        assert!(get_tool_result(&cfg,&roots,&args).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn active_jobs_ignore_fake_output_directories() {
        let (root,cfg,roots)=temp_env();
        let job="f".repeat(32);
        let fake=root.join(format!("{job}.out"));
        fs::create_dir(&fake).unwrap();
        assert_eq!(get_active_jobs(&cfg,&roots).unwrap(),"");
        fs::remove_dir(&fake).unwrap();
        fs::write(&fake,b"legitimate output").unwrap();
        assert_eq!(get_active_jobs(&cfg,&roots).unwrap(),format!("{job} pending_or_running"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn active_jobs_memory_is_bounded_to_last_150() {
        let (root,cfg,roots)=temp_env();
        for i in 0..200 {
            let id=format!("{:032x}",i);
            fs::write(root.join(format!("{id}.out")),b"sample").unwrap();
        }
        let all=get_active_jobs(&cfg,&roots).unwrap();
        let rows:Vec<&str>=all.lines().collect();
        assert_eq!(rows.len(),MAX_SESSION_COUNT);
        assert!(rows.iter().all(|line|line.ends_with(" pending_or_running")));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_traversal_and_invalid_stream() {
        let (root,cfg,roots)=temp_env();
        assert!(get_job_status(&cfg,&roots,&serde_json::json!({"job_id":"../evil"})).is_err());
        let job="b".repeat(32);
        assert!(get_tool_result(&cfg,&roots,&serde_json::json!({"job_id":job,"stream":"path"})).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}