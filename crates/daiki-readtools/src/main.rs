//! DaikiReadTools native Rust candidate: read-only parity slice.
//! DO NOT deploy in place of the production .NET binary until full operation parity.
mod jobs;
mod search;
mod fileinfo;
mod release;
use daiki_contract::{AgentConfig, AllowedRoots, MAX_RESULT_BYTES, read_text_limited, trim_output};
use serde_json::Value;
use std::{env, fs, path::{Path, PathBuf}};

const CONFIG_PATH: &str = r"C:\ProgramData\DaikiRemoteMCP\agent.json";

fn field<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing_{key}"))
}
fn count(args: &Value, key: &str, default: usize, max: usize) -> usize {
    args.get(key).and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, max)).unwrap_or(default)
}
fn guarded_path(guard: &AllowedRoots, args: &Value) -> Result<PathBuf, String> {
    guard.check_existing(Path::new(field(args, "path")?))
}

fn list_directory(guard: &AllowedRoots, args: &Value) -> Result<String, String> {
    let root = guarded_path(guard, args)?;
    if !root.is_dir() { return Err("not_a_directory".into()); }
    let max_depth = count(args, "depth", 1, 5);
    let mut pending = vec![(root.clone(), 1usize)];
    let mut lines = Vec::new();
    while let Some((folder, level)) = pending.pop() {
        guard.check_existing(&folder)?;
        let mut entries = fs::read_dir(&folder).map_err(|e| format!("list_failed:{e}"))?;
        for entry in entries.by_ref().take(300) {
            if lines.len() >= 1200 { lines.push("TRUNCATED max_entries=1200".into()); break; }
            let entry = entry.map_err(|e| format!("list_failed:{e}"))?;
            let raw = entry.path();
            let kind = entry.file_type().map_err(|e| format!("entry_failed:{e}"))?;
            // Never traverse junctions/symlinks even if they point back under roots.
            if kind.is_symlink() { continue; }
            let path = match guard.check_existing(&raw) {
                Ok(p) => p,
                Err(_) => { lines.push(format!("DENIED {}", raw.display())); continue; },
            };
            let relative = path.strip_prefix(&root)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| path.display().to_string());
            lines.push(format!("{} {}", if kind.is_dir() { "DIR" } else { "FILE" }, relative));
            if kind.is_dir() && level < max_depth { pending.push((path, level + 1)); }
        }
        if lines.len() < 1200 && entries.next().is_some() {
            let relative = folder.strip_prefix(&root)
                .map(|p| {
                    let name=p.display().to_string();
                    if name.is_empty() { ".".to_string() } else { name }
                }).unwrap_or_else(|_| folder.display().to_string());
            lines.push(format!("TRUNCATED {relative}"));
        }
        if lines.len() >= 1200 { break; }
    }
    Ok(lines.join("\n"))
}

#[cfg(windows)]
fn get_disk_usage() -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDiskFreeSpaceExW(root: *const u16, user_free: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
    let mut result = Vec::new();
    let drives = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if drives & (1 << i) == 0 { continue; }
        let drive = format!("{}:\\", (b'A' + i as u8) as char);
        let wide: Vec<u16> = std::ffi::OsStr::new(&drive).encode_wide().chain(std::iter::once(0)).collect();
        let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut total_free) };
        result.push(if ok != 0 {
            format!("{drive}: free={free} total={total}")
        } else { format!("{drive}: unavailable") });
    }
    Ok(result.join("\n"))
}
#[cfg(not(windows))]
fn get_disk_usage() -> Result<String, String> { Err("windows_only".into()) }

fn get_services() -> Result<String, String> {
    let output = std::process::Command::new("sc.exe")
        .args(["query","state=","all"])
        .output().map_err(|e| format!("service_query_failed:{e}"))?;
    if !output.status.success() { return Err("service_query_failed".into()); }
    Ok(String::from_utf8_lossy(&output.stdout).chars().take(150000).collect())
}

/// Exact configuration string contract of the existing DaikiReadTools helper,
/// while keeping all policy-file reads within the authorized canonical roots.
fn policy_info(cfg: &AgentConfig, guard: &AllowedRoots) -> Result<String,String> {
    let roots=cfg.allowed_roots.iter()
        .map(|p|p.to_string_lossy().trim_end_matches(['\\','/']).to_string())
        .collect::<Vec<_>>().join(";");
    let mut output=format!("allowed_roots={roots};file_access_mode={}",cfg.file_access_mode);
    for key in ["searchMaxResults","telemetryEnabled","defaultShell","fileReadLineLimit",
                "fileWriteLineLimit","blockedCommands","allowedDirectories"] {
        let Some(value)=guard.setting(key)? else{continue};
        output.push(';');
        output.push_str(key);
        output.push('=');
        output.push_str(&value);
    }
    Ok(output)
}

fn run(operation: &str, args: &Value, guard: &AllowedRoots, cfg: &AgentConfig) -> Result<String, String> {
    match operation {
        "who_am_i" => Ok(format!("computer={}; user={}",
            env::var("COMPUTERNAME").unwrap_or_default(),
            env::var("USERNAME").unwrap_or_default())),
        "get_agent_version" => Ok(format!("{} self-contained on-demand",
            release::version_label("DaikiReadTools", Path::new(r"C:\ProgramData\DaikiRemoteMCP\release.json")))),
        "get_disk_usage" => get_disk_usage(),
        "get_services" => get_services(),
        "get_job_status" => jobs::get_job_status(cfg,guard,args),
        "get_tool_result" => jobs::get_tool_result(cfg,guard,args),
        "get_active_jobs" => jobs::get_active_jobs(cfg,guard),
        "list_searches" => search::list_searches(cfg,guard),
        "get_more_search_results" => search::get_more_search_results(cfg,guard,args),
        "get_file_info" => fileinfo::get_file_info(guard, args),
        "list_directory" => list_directory(guard, args),
        "read_file" => {
            let path = guarded_path(guard,args)?;
            read_text_limited(&path,128*1024)
        },
        "read_multiple_files" => {
            let paths = args.get("paths").and_then(Value::as_array).ok_or("paths_array_required")?;
            if paths.is_empty() || paths.len()>10 { return Err("paths_count_must_be_1_to_10".into()); }
            let mut output=String::new();
            for item in paths {
                let input=item.as_str().ok_or("path_string_required")?;
                let p=guard.check_existing(Path::new(input))?;
                let content=read_text_limited(&p,128*1024)?;
                if content.contains('\0'){return Err("binary_file_not_supported".into());}
                let section=format!("{}\n{}\n----\n",fileinfo::human_path(&p),content);
                if output.len().saturating_add(section.len())>60000{
                    return Err("batch_response_too_large".into());
                }
                output.push_str(&section);
            }
            // The CLI prints one final newline; keep the existing helper return
            // contract while including that delimiter in the byte-budget check.
            output.pop();
            Ok(output)
        },
        "get_policy" => policy_info(cfg,guard),
        "get_config" => daiki_contract::native_config_report(cfg,guard),
        _ => Err("not_yet_migrated_refuse_routing_to_candidate".into()),
    }
}

fn main() {
    let argv: Vec<String> = env::args().collect();
    let exit = run_cli(&argv);
    std::process::exit(exit);
}

fn run_cli(argv: &[String]) -> i32 {
    if argv.len()!=5 || argv[1]!="--operation" || argv[3]!="--json" {
        eprintln!("Usage: daiki-readtools --operation OP --json JSON");
        return 2;
    }
    let cfg_path = env::var_os("DAIKI_CONFIG_CANDIDATE").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(CONFIG_PATH));
    let result = (|| -> Result<String,String> {
        let config = AgentConfig::load(&cfg_path)?;
        let guard = AllowedRoots::from_config(&config)?;
        let args: Value = serde_json::from_str(&argv[4]).map_err(|e|format!("json_invalid:{e}"))?;
        if !args.is_object() { return Err("json_object_required".into()); }
        let result = run(&argv[2], &args, &guard, &config)?;
        if result.len()>MAX_RESULT_BYTES { return Err("response_too_large".into()); }
        Ok(trim_output(result))
    })();
    match result {
        Ok(text) => { println!("{text}"); 0 }
        Err(err) => { eprintln!("CANDIDATE_ERROR:{err}"); 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_directory_marks_300_entry_limit_like_dotnet() {
        use std::sync::atomic::{AtomicU64,Ordering};
        static NONCE:AtomicU64=AtomicU64::new(0);
        let root=env::temp_dir().join(format!("daiki-list-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        for n in 0..301 { fs::write(root.join(format!("file-{n:03}.txt")),b"x").unwrap(); }
        let cfg=AgentConfig { server:"https://example.test".into(),device_id:"qa-list".into(),
            allowed_roots:vec![root.clone()],allowed_executables:vec![],
            job_root:root.clone(),file_access_mode:"workdir_only".into() };
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        let report=list_directory(&guard,&serde_json::json!({"path":root.display().to_string(),"depth":1})).unwrap();
        assert_eq!(report.lines().count(),301);
        assert_eq!(report.lines().last(),Some("TRUNCATED ."));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn policy_info_preserves_configured_roots_and_saved_settings() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NONCE: AtomicU64=AtomicU64::new(0);
        let root=env::temp_dir().join(format!("daiki-policy-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("setting_searchMaxResults.txt"),"123").unwrap();
        let cfg=AgentConfig {
            server:"https://example.test".into(),device_id:"qa-policy".into(),
            allowed_roots:vec![root.clone()],allowed_executables:vec![],
            job_root:root.clone(),file_access_mode:"workdir_only".into()
        };
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        assert_eq!(policy_info(&cfg,&guard).unwrap(),format!(
            "allowed_roots={};file_access_mode=workdir_only;searchMaxResults=123",
            root.display()));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn read_multiple_files_matches_dotnet_delimiters() {
        use std::sync::atomic::{AtomicU64,Ordering};
        static NONCE:AtomicU64=AtomicU64::new(0);
        let root=env::temp_dir().join(format!("daiki-multi-{}-{}",
            std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        let first=root.join("first.txt");
        let second=root.join("second.txt");
        fs::write(&first,b"alpha\n").unwrap();
        fs::write(&second,b"").unwrap();
        let cfg=AgentConfig{
            server:"https://example.test".into(),device_id:"qa-multifile".into(),
            allowed_roots:vec![root.clone()],allowed_executables:vec![],
            job_root:root.clone(),file_access_mode:"workdir_only".into(),
        };
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        let args=serde_json::json!({"paths":[first.to_string_lossy(),second.to_string_lossy()]});
        let output=run("read_multiple_files",&args,&guard,&cfg).unwrap();
        assert_eq!(output,format!("{}\nalpha\n\n----\n{}\n\n----",
            fileinfo::human_path(&fs::canonicalize(&first).unwrap()),
            fileinfo::human_path(&fs::canonicalize(&second).unwrap())));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn batch_limits_utf8_bytes_and_rejects_binary(){
        let root=env::temp_dir().join(format!("daiki-batch-cap-{}",std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let cfg=AgentConfig{server:"https://example.test".into(),device_id:"qa-batch".into(),
            allowed_roots:vec![root.clone()],allowed_executables:vec![],job_root:root.clone(),
            file_access_mode:"workdir_only".into()};
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        let a=root.join("a.txt");let b=root.join("b.txt");
        fs::write(&a,"a".repeat(10000)).unwrap();fs::write(&b,"b".repeat(10000)).unwrap();
        let args=serde_json::json!({"paths":[a.to_string_lossy(),b.to_string_lossy()]});
        assert!(run("read_multiple_files",&args,&guard,&cfg).is_ok());
        fs::write(&a,"é".repeat(20000)).unwrap();fs::write(&b,"é".repeat(10000)).unwrap();
        assert_eq!(run("read_multiple_files",&args,&guard,&cfg).unwrap_err(),"batch_response_too_large");
        fs::write(&a,b"a\0b").unwrap();
        assert_eq!(run("read_multiple_files",&args,&guard,&cfg).unwrap_err(),"binary_file_not_supported");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_unsupported_operations_without_side_effects() {
        let v=serde_json::json!({});
        let cfg=AgentConfig {
            server:"https://example.test".into(),device_id:"candidate-1".into(),
            allowed_roots:vec![PathBuf::from(".")],
            allowed_executables:vec![],job_root:PathBuf::from("."),
            file_access_mode:"workdir_only".into(),
        };
        let guard=AllowedRoots::from_config(&AgentConfig{
            allowed_roots:vec![env::current_dir().unwrap()],
            job_root:env::current_dir().unwrap(),..cfg.clone()}).unwrap();
        assert_eq!(run("kill_process",&v,&guard,&cfg).unwrap_err(),
            "not_yet_migrated_refuse_routing_to_candidate");
    }
}