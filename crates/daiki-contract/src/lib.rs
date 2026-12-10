//! Shared, fail-closed configuration and path authorization for Rust candidates.
pub mod text_patch_v2;
pub mod workflow_receipt_v2;
// Production .NET agents remain authoritative until parity and release QA pass.
use serde::Deserialize;
use std::{fs, path::{Path, PathBuf}};

pub const MAX_RESULT_BYTES: usize = 900_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AgentConfig {
    pub server: String,
    pub device_id: String,
    pub allowed_roots: Vec<PathBuf>,
    pub allowed_executables: Vec<String>,
    pub job_root: PathBuf,
    #[serde(default = "default_file_access_mode")]
    pub file_access_mode: String,
}
fn default_file_access_mode() -> String { "workdir_only".to_string() }

impl AgentConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("config_read_failed:{e}"))?;
        let config: Self = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("config_invalid:{e}"))?;
        if config.device_id.is_empty()
            || config.device_id.len() > 128
            || !config.device_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        { return Err("invalid_device_id".into()); }
        if !config.server.starts_with("https://") || config.server.contains('@')
        { return Err("invalid_server_https".into()); }
        if config.allowed_roots.is_empty() || !config.job_root.is_absolute()
        { return Err("missing_allowed_roots_or_job_root".into()); }
        if config.file_access_mode != "workdir_only" && config.file_access_mode != "all_local_volumes"
        { return Err("unsupported_file_access_mode".into()); }
        Ok(config)
    }
}

#[derive(Debug)]
pub struct AllowedRoots {
    canonical: Vec<PathBuf>,
    settings_root: Option<PathBuf>,
    all_local_volumes: bool,
}
impl AllowedRoots {
    pub fn from_config(config: &AgentConfig) -> Result<Self, String> {
        // Conservatively enforce explicit allowed roots even when the legacy
        // C# configuration allows all volumes. Expanding scope needs separate QA.
        let mut canonical = Vec::new();
        for root in &config.allowed_roots {
            if !root.is_absolute() { return Err("relative_root_rejected".into()); }
            reject_reparse(root)?;
            canonical.push(fs::canonicalize(root).map_err(|e| format!("root_unavailable:{e}"))?);
        }
        let mut guard=Self { canonical, settings_root: None, all_local_volumes:false };
        let settings_root=guard.check_base(&config.job_root)?;
        if !settings_root.is_dir(){return Err("invalid_job_root".into());}
        guard.settings_root=Some(settings_root);
        // Reject malformed policy before connecting; also re-read on each operation.
        guard.directory_restrictions()?;
        Ok(guard)
    }

    pub fn from_config_native_preview(config:&AgentConfig)->Result<Self,String>{
        let mut guard=Self::from_config(config)?;
        guard.all_local_volumes=config.file_access_mode=="all_local_volumes";
        Ok(guard)
    }
    pub fn all_local_volumes(&self)->bool{self.all_local_volumes}
    // For the locally configured JobRoot only; MUST NOT authorize any
    // external request path through this method.
    pub fn check_configured_job_root(&self,root:&Path)->Result<PathBuf,String>{
        let p=self.check_base(root)?;
        if !p.is_dir(){return Err("invalid_job_root".into());}
        Ok(p)
    }
    fn check_base(&self, requested: &Path) -> Result<PathBuf, String> {
        if !requested.is_absolute() { return Err("absolute_path_required".into()); }
        reject_reparse(requested)?;
        let path = fs::canonicalize(requested).map_err(|e| format!("path_unavailable:{e}"))?;
        if !self.canonical.iter().any(|root| contains_path(root,&path)) && !(self.all_local_volumes&&mounted_local_path(&path)) {
            return Err("outside_allowed_roots".into());
        }
        Ok(path)
    }

    // Read only named internal settings, never an arbitrary caller-provided path.
    pub fn setting(&self,key:&str)->Result<Option<String>,String>{
        if !["searchMaxResults","telemetryEnabled","defaultShell","fileReadLineLimit","fileWriteLineLimit","blockedCommands","allowedDirectories"].contains(&key){
            return Err("invalid_setting".into());
        }
        let Some(root)=&self.settings_root else{return Ok(None)};
        let path=root.join(format!("setting_{key}.txt"));
        match fs::symlink_metadata(&path){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
            Err(_)=>return Err("setting_metadata_failed".into()),
            Ok(_)=>{}
        }
        let checked=self.check_base(&path)?;
        let mut bytes=Vec::new();
        use std::io::Read;
        fs::File::open(checked).map_err(|_|"setting_open_failed")?.take(65537).read_to_end(&mut bytes).map_err(|_|"setting_read_failed")?;
        if bytes.len()>65536{return Err("setting_size_limit".into());}
        let text=std::str::from_utf8(&bytes).map_err(|_|"setting_encoding")?;
        Ok(Some(text.trim_start_matches('\u{feff}').to_string()))
    }
    pub fn directory_restrictions(&self)->Result<Vec<PathBuf>,String>{
        let Some(text)=self.setting("allowedDirectories")? else{return Ok(Vec::new())};
        let list:Vec<PathBuf>=serde_json::from_str(&text).map_err(|_|"invalid_allowed_directories")?;
        if list.len()>16{return Err("invalid_allowed_directories".into());}
        let mut result=Vec::new();
        for p in list{
            if !p.is_absolute(){return Err("invalid_allowed_directories".into());}
            reject_reparse(&p)?;
            let p=fs::canonicalize(&p).map_err(|_|"allowed_directory_unavailable")?;
            if !p.is_dir(){return Err("invalid_allowed_directories".into());}
            result.push(p);
        }
        Ok(result)
    }
    pub fn check_existing(&self, requested:&Path)->Result<PathBuf,String>{
        let path=self.check_base(requested)?;
        let restriction=self.directory_restrictions()?;
        if !restriction.is_empty()&&!restriction.iter().any(|r|contains_path(r,&path)){
            return Err("outside_configured_allowed_directories".into());
        }
        Ok(path)
    }

    pub fn roots(&self) -> &[PathBuf] { &self.canonical }
}

#[cfg(windows)]
fn mounted_local_path(path:&Path)->bool{
    #[link(name="Kernel32")]
    extern "system"{fn GetDriveTypeW(root:*const u16)->u32;}
    let raw=path.to_string_lossy();let raw=raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let bytes=raw.as_bytes();
    if bytes.len()<3||!bytes[0].is_ascii_alphabetic()||bytes[1]!=b':'||bytes[2]!=b'\\'{return false;}
    let root=raw[..3].encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    matches!(unsafe{GetDriveTypeW(root.as_ptr())},2|3)
}
#[cfg(not(windows))]
fn mounted_local_path(_path:&Path)->bool{false}
fn contains_path(root:&Path,path:&Path)->bool{
    let base=normalize(root);
    let value=normalize(path);
    value==base||value.strip_prefix(&base).is_some_and(|suffix|
        base.ends_with(std::path::MAIN_SEPARATOR)||suffix.starts_with(std::path::MAIN_SEPARATOR))
}
fn reject_reparse(path:&Path)->Result<(),String>{
    // Inspect the original path; canonicalization would hide junctions.
    for component in path.ancestors() {
        if let Ok(meta)=fs::symlink_metadata(component) {
            if meta.file_type().is_symlink(){return Err("reparse_point_rejected".into());}
            #[cfg(windows)]{
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0{return Err("reparse_point_rejected".into());}
            }
        }
    }
    Ok(())
}
#[cfg(windows)]
fn normalize(path: &Path) -> String { path.to_string_lossy().to_lowercase() }
#[cfg(not(windows))]
fn normalize(path: &Path) -> String { path.to_string_lossy().to_string() }

// Report native candidate capabilities honestly; do not claim to run .NET
// or advertise broader access than the candidate currently implements.
pub fn native_config_report(cfg:&AgentConfig,guard:&AllowedRoots)->Result<String,String>{
    let mut blocked:Vec<String>=["mkfs","format","mount","umount","fdisk","dd","parted","diskpart","sudo","su","passwd","adduser","useradd","usermod","groupadd","chsh","visudo","shutdown","reboot","halt","poweroff","init","iptables","firewall","netsh","sfc","bcdedit","reg","net","sc","runas","cipher","takeown"].iter().map(|s|s.to_string()).collect();
    if let Some(text)=guard.setting("blockedCommands")?{
        let extra:Vec<String>=serde_json::from_str(&text).map_err(|_|"invalid_blocked_commands")?;
        if extra.len()>64||extra.iter().any(|s|s.is_empty()||s.len()>100){return Err("invalid_blocked_commands".into());}
        for item in extra{if !blocked.iter().any(|v|v.eq_ignore_ascii_case(&item)){blocked.push(item)}}
    }
    let setting=|key:&str,default:&str|->Result<String,String>{Ok(guard.setting(key)?.unwrap_or_else(||default.to_owned()))};
    let number=|key:&str,default:i32,min:i32,max:i32|->Result<i32,String>{
        let raw=setting(key,&default.to_string())?;
        raw.trim().parse::<i32>().ok().filter(|v|*v>=min&&*v<=max).ok_or_else(||format!("invalid_setting_{key}"))
    };
    let shell=setting("defaultShell","cmd.exe")?;
    if !["cmd.exe","powershell.exe"].iter().any(|v|v.eq_ignore_ascii_case(&shell)){return Err("invalid_default_shell".into());}
    let telemetry=match setting("telemetryEnabled","true")?.trim(){"true"=>true,"false"=>false,_=>return Err("invalid_telemetry_enabled".into())};
    let restrictions=guard.directory_restrictions()?;
    let mut effective:Vec<PathBuf>=Vec::new();
    let mut bases=guard.roots().to_vec();
    if guard.all_local_volumes(){for letter in b'A'..=b'Z'{let root=PathBuf::from(format!("{}:\\",letter as char));if mounted_local_path(&root){if let Ok(p)=fs::canonicalize(root){if !bases.contains(&p){bases.push(p);}}}}}
    for base in &bases{
        if restrictions.is_empty(){effective.push(base.clone());}
        else{for r in &restrictions{
            let intersection=if contains_path(base,r){Some(r)}else if contains_path(r,base){Some(base)}else{None};
            if let Some(p)=intersection{if !effective.iter().any(|x|normalize(x)==normalize(p)){effective.push(p.clone())}}
        }}
    }
    let display=|p:&Path|->String{
        let raw=p.to_string_lossy();
        raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
    };
    let allowed:Vec<String>=effective.iter().map(|p|display(p)).collect();
    let roots:Vec<String>=cfg.allowed_roots.iter().map(|p|p.to_string_lossy().to_string()).collect();
    let report=serde_json::json!({
        "version":format!("Daiki Remote MCP Rust candidate {}",env!("CARGO_PKG_VERSION")),
        "blockedCommands":blocked,"defaultShell":shell,"allowedDirectories":allowed,
        "fileReadLineLimit":number("fileReadLineLimit",1000,10,100000)?,
        "fileWriteLineLimit":number("fileWriteLineLimit",50,10,100000)?,
        "searchMaxResults":number("searchMaxResults",500,1,100000)?,
        "telemetryEnabled":telemetry,
        "currentClient":{"name":"Daiki Remote MCP Cloudflare","type":"remote-agent"},
        "clientHistory":[],
        "systemInfo":{"os":std::env::consts::OS,"machine":std::env::var("COMPUTERNAME").unwrap_or_default(),"runtime":"Rust native"},
        "allowedRoots":roots,"jobRoot":cfg.job_root.to_string_lossy(),
        "candidate":true,"effectiveFileAccessMode":if guard.all_local_volumes(){"all_local_volumes"}else{"explicit_roots_only"},
        "configuredFileAccessMode":cfg.file_access_mode
    });
    serde_json::to_string(&report).map_err(|_|"config_report_encode_failed".into())
}

pub fn read_text_limited(path: &Path, max_bytes: u64) -> Result<String, String> {
    let metadata = fs::metadata(path).map_err(|e| format!("metadata_failed:{e}"))?;
    if !metadata.is_file() || metadata.len() > max_bytes { return Err("file_limit_exceeded".into()); }
    fs::read_to_string(path).map_err(|e| format!("read_failed:{e}"))
}

pub fn trim_output(result: String) -> String {
    if result.len() <= MAX_RESULT_BYTES { return result; }
    let boundary = result.char_indices()
        .take_while(|(i, _)| *i <= MAX_RESULT_BYTES)
        .map(|(i, _)| i).last().unwrap_or(0);
    result[..boundary].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp_root() -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "daiki-rust-test-{}-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }
    #[test]
    fn allows_inside_and_denies_sibling_with_similar_prefix() {
        let base = temp_root();
        let allowed = base.join("work");
        let sibling = base.join("work-other");
        fs::create_dir_all(&allowed).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        let good = allowed.join("file.txt");
        let bad = sibling.join("file.txt");
        fs::write(&good, "valid").unwrap();
        fs::write(&bad, "invalid").unwrap();
        let guard = AllowedRoots { canonical: vec![fs::canonicalize(&allowed).unwrap()],settings_root:None,all_local_volumes:false };
        assert!(guard.check_existing(&good).is_ok());
        assert_eq!(guard.check_existing(&bad).unwrap_err(), "outside_allowed_roots");
        assert!(guard.check_existing(Path::new("relative.txt")).is_err());
        fs::remove_dir_all(base).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn denies_junction_even_when_target_is_within_allowed_root(){
        let root=temp_root();let inside=root.join("inside");let alias=root.join("alias");
        fs::create_dir_all(&inside).unwrap();fs::write(inside.join("test.txt"),"ok").unwrap();
        // mklink /J requires neither Developer Mode nor a symlink privilege.
        let status=std::process::Command::new("cmd.exe").args(["/d","/c","mklink","/J"])
            .arg(&alias).arg(&inside).status().unwrap();
        assert!(status.success(),"cannot create synthetic junction");
        let guard=AllowedRoots{canonical:vec![fs::canonicalize(&root).unwrap()],settings_root:None,all_local_volumes:false};
        assert!(guard.check_existing(&inside.join("test.txt")).is_ok());
        assert_eq!(guard.check_existing(&alias.join("test.txt")).unwrap_err(),"reparse_point_rejected");
        fs::remove_dir(&alias).unwrap();fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn configured_directory_restrictions_intersect_and_refresh(){
        let root=temp_root();let jobs=root.join("jobs");let a=root.join("a");let b=root.join("b");
        for d in [&jobs,&a,&b]{fs::create_dir_all(d).unwrap();}
        let f=a.join("file.txt");let g=b.join("file.txt");fs::write(&f,"a").unwrap();fs::write(&g,"b").unwrap();
        let cfg=AgentConfig{server:"https://example.test".into(),device_id:"qa".into(),allowed_roots:vec![root.clone()],allowed_executables:vec![],job_root:jobs.clone(),file_access_mode:"workdir_only".into()};
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        assert!(guard.check_existing(&f).is_ok()&&guard.check_existing(&g).is_ok());
        let policy=jobs.join("setting_allowedDirectories.txt");
        fs::write(&policy,serde_json::to_vec(&vec![&a]).unwrap()).unwrap();
        assert!(guard.check_existing(&f).is_ok());
        assert_eq!(guard.check_existing(&g).unwrap_err(),"outside_configured_allowed_directories");
        fs::write(&policy,serde_json::to_vec(&vec![&b]).unwrap()).unwrap();
        assert!(guard.check_existing(&f).is_err()&&guard.check_existing(&g).is_ok());
        fs::write(&policy,"invalid json").unwrap();
        assert!(guard.check_existing(&g).is_err());
        assert!(AllowedRoots::from_config(&cfg).is_err());
        fs::write(&policy,"[]").unwrap();
        assert!(guard.check_existing(&f).is_ok());
        let outside=temp_root();let target=outside.join("outside.txt");fs::write(&target,"x").unwrap();
        fs::write(&policy,serde_json::to_vec(&vec![&outside]).unwrap()).unwrap();
        assert!(guard.check_existing(&target).is_err()&&guard.check_existing(&f).is_err());
        fs::remove_dir_all(outside).unwrap();fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn native_config_reports_only_effective_scope(){
        let root=temp_root();let jobs=root.join("jobs");let data=root.join("data");
        fs::create_dir_all(&jobs).unwrap();fs::create_dir_all(&data).unwrap();
        let cfg=AgentConfig{server:"https://example.test".into(),device_id:"qa".into(),allowed_roots:vec![root.clone()],allowed_executables:vec![],job_root:jobs.clone(),file_access_mode:"all_local_volumes".into()};
        fs::write(jobs.join("setting_allowedDirectories.txt"),serde_json::to_vec(&vec![&data]).unwrap()).unwrap();
        fs::write(jobs.join("setting_blockedCommands.txt"),r#"["MKFS","custom"]"#).unwrap();
        fs::write(jobs.join("setting_searchMaxResults.txt"),"123").unwrap();
        let guard=AllowedRoots::from_config(&cfg).unwrap();
        let report:serde_json::Value=serde_json::from_str(&native_config_report(&cfg,&guard).unwrap()).unwrap();
        assert_eq!(report["effectiveFileAccessMode"],"explicit_roots_only");
        assert_eq!(report["configuredFileAccessMode"],"all_local_volumes");
        assert_eq!(report["allowedDirectories"].as_array().unwrap().len(),1);
        assert!(report["allowedDirectories"][0].as_str().unwrap().ends_with("data"));
        assert_eq!(report["searchMaxResults"],123);
        assert_eq!(report["systemInfo"]["runtime"],"Rust native");
        assert!(report["blockedCommands"].as_array().unwrap().iter().any(|v|v=="custom"));
        assert!(report.get("server").is_none()&&report.get("device_id").is_none()&&report.get("token").is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn native_preview_preserves_explicitly_configured_local_volume_access(){
        let root=temp_root();let jobs=root.join("jobs");fs::create_dir(&jobs).unwrap();
        let outside=temp_root();let file=outside.join("file.txt");fs::write(&file,"synthetic").unwrap();
        let mut cfg=AgentConfig{server:"https://example.test".into(),device_id:"qa".into(),allowed_roots:vec![root.clone()],allowed_executables:vec![],job_root:jobs.clone(),file_access_mode:"all_local_volumes".into()};
        assert!(AllowedRoots::from_config(&cfg).unwrap().check_existing(&file).is_err());
        let guard=AllowedRoots::from_config_native_preview(&cfg).unwrap();
        assert!(guard.check_existing(&file).is_ok());
        assert_eq!(serde_json::from_str::<serde_json::Value>(&native_config_report(&cfg,&guard).unwrap()).unwrap()["effectiveFileAccessMode"],"all_local_volumes");
        fs::write(jobs.join("setting_allowedDirectories.txt"),serde_json::to_vec(&vec![&root]).unwrap()).unwrap();
        assert_eq!(guard.check_existing(&file).unwrap_err(),"outside_configured_allowed_directories");
        fs::remove_file(jobs.join("setting_allowedDirectories.txt")).unwrap();
        cfg.file_access_mode="workdir_only".into();
        assert!(AllowedRoots::from_config_native_preview(&cfg).unwrap().check_existing(&file).is_err());
        fs::remove_dir_all(outside).unwrap();fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn trims_utf8_without_splitting_character() {
        let s = format!("{}é", "x".repeat(MAX_RESULT_BYTES - 1));
        let v = trim_output(s);
        assert!(v.len() <= MAX_RESULT_BYTES);
        assert!(v.is_char_boundary(v.len()));
    }
    #[test]
    fn accepts_utf8_bom_in_windows_agent_config() {
        let root = temp_root();
        let path = root.join("agent.json");
        let payload = r#"{"Server":"https://example.test","DeviceId":"device-123","AllowedRoots":["C:\\"],"AllowedExecutables":[],"JobRoot":"C:\\jobs"}"#;
        fs::write(&path, format!("\u{feff}{}", payload)).unwrap();
        assert!(AgentConfig::load(&path).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_invalid_identity_and_server() {
        let root = temp_root();
        let path = root.join("cfg.json");
        fs::write(&path, r#"{"Server":"https://example.test","DeviceId":"../../evil","AllowedRoots":["C:\\"],"AllowedExecutables":[],"JobRoot":"C:\\jobs"}"#).unwrap();
        assert!(AgentConfig::load(&path).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}