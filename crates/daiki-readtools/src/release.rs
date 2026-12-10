//! Read-only release metadata; follows DaikiReadTools ReleaseIdentity contract.
//! Never writes the installed release identity or changes update configuration.
use serde_json::Value;
use std::{fs,path::Path};

pub fn version_label(prefix: &str, path: &Path) -> String {
    let unavailable = || format!("{prefix} version unavailable");
    let content = match fs::read(path) {
        Ok(content) if content.len() <= 16 * 1024 => content,
        _ => return unavailable(),
    };
    // File.ReadAllText in .NET consumes an optional UTF-8 BOM on release.json.
    let json = content.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&content);
    let root: Value = match serde_json::from_slice::<Value>(json) {
        Ok(v) if v.is_object() => v,
        _ => return unavailable(),
    };
    let version = match root.get("version").and_then(Value::as_str) {
        Some(v) if (3..=80).contains(&v.chars().count())
            && v.chars().all(|c| c.is_alphanumeric() || matches!(c, '.'|'-'|'_'|'+')) => v,
        _ => return unavailable(),
    };
    let build = match root.get("build_number").and_then(Value::as_i64) {
        Some(n) if (1..=i32::MAX as i64).contains(&n) => n,
        _ => return unavailable(),
    };
    format!("{prefix} {version} (build {build})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64,Ordering};
    static ID:AtomicU64=AtomicU64::new(0);
    #[test]
    fn matches_dotnet_release_label_and_rejects_invalid_metadata() {
        let root=std::env::temp_dir().join(format!("daiki-release-{}-{}",
            std::process::id(),ID.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        let path=root.join("release.json");
        fs::write(&path,r#"{"version":"0.6.39-screen-consent-install-only","build_number":639}"#).unwrap();
        assert_eq!(version_label("DaikiReadTools",&path),
            "DaikiReadTools 0.6.39-screen-consent-install-only (build 639)");
        let original=fs::read(&path).unwrap();
        let mut with_bom=vec![0xef,0xbb,0xbf];
        with_bom.extend_from_slice(&original);
        fs::write(&path,&with_bom).unwrap();
        assert_eq!(version_label("DaikiReadTools",&path),
            "DaikiReadTools 0.6.39-screen-consent-install-only (build 639)");
        for content in [
            r#"{"version":"bad/version","build_number":639}"#,
            r#"{"version":"0.6.39","build_number":0}"#,
            r#"{"version":"0.6.39","build_number":2147483648}"#,
            r#"{"version":"0.6.39","build_number":"639"}"#,
            r#"{"version":"v1","build_number":1}"#,
            "invalid json"
        ] {
            fs::write(&path,content).unwrap();
            assert_eq!(version_label("DaikiReadTools",&path),
                "DaikiReadTools version unavailable");
        }
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn missing_release_metadata_is_safe() {
        let p=std::env::temp_dir().join(format!("daiki-missing-release-{}-{}.json",
            std::process::id(),ID.fetch_add(1,Ordering::Relaxed)));
        assert_eq!(version_label("DaikiReadTools",&p),"DaikiReadTools version unavailable");
    }
}
