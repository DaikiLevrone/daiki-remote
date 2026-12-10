#!/usr/bin/env python3
"""Read-only inventory and secret-sensitive audit for Daiki Remote public release.
Logs ONLY filenames, line numbers, categories and counts, never matching values.
"""
from __future__ import annotations
import argparse, hashlib, json, re, pathlib, collections
PATTERNS = {
 "private_key": re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH |ENCRYPTED )?PRIVATE KEY-----", re.I),
 "github_token": re.compile(r"(?:gh[psuo]_[a-zA-Z0-9]{25,}|github_pat_[a-zA-Z0-9_]{20,})"),
 "cloud_access_key": re.compile(r"(?:AKIA|ASIA)[0-9A-Z]{16}"),
 "google_api_key": re.compile(r"AIza[0-9A-Za-z_-]{30,}"),
 "url_embedded_password": re.compile(r"https?://[^/\s:@]+:[^@/\s]+@"),
 "pem_bundle": re.compile(r"-----BEGIN (?:CERTIFICATE|PRIVATE KEY)-----", re.I),
 "hardcoded_bearer": re.compile(r"(?:Bearer\s+)[A-Za-z0-9._~+/=-]{32,}", re.I),
 "secret_assignment": re.compile(r"""(?:password|secret|private_key|api_token|access_token|client_secret)\s*[:=]\s*["'][^"'\r\n]{12,}["']""", re.I),
 "ip_private": re.compile(r"\b(?:10\.(?:\d{1,3}\.){2}\d{1,3}|192\.168\.(?:\d{1,3}\.)\d{1,3}|100\.(?:\d{1,3}\.){2}\d{1,3})\b"),
 "local_paths": re.compile(r"(?i)(?:[A-Z]:\\(?:Users|ProgramData|PcDaiki)\\)"),
 "organization_infra": re.compile(r"(?i)(?:\.workers\.dev|\.vercel\.app|\.ngrok(?:-free)?\.app|tailscale\.com)"),
}
EXT = {".rs",".toml",".lock",".ps1",".md",".yml",".yaml",".json",".py",".js",".ts",".jsx",".tsx",".html",".css"}
def file_audit(p: pathlib.Path, root: pathlib.Path):
  text=p.read_text(encoding="utf-8-sig",errors="replace")
  problems=[]
  for i,line in enumerate(text.splitlines(),1):
    for category,regex in PATTERNS.items():
      if regex.search(line): problems.append({"line":i,"category":category})
  return {"path":p.relative_to(root).as_posix(),"sha256":hashlib.sha256(p.read_bytes()).hexdigest(),"bytes":p.stat().st_size,"findings":problems}
def main():
  ap=argparse.ArgumentParser()
  ap.add_argument("--source",required=True)
  ap.add_argument("--output",required=True)
  args=ap.parse_args()
  root=pathlib.Path(args.source).resolve()
  files=[p for p in root.rglob("*") if p.is_file() and p.suffix.lower() in EXT and not any(x in p.parts for x in ("target",".git","node_modules","backups")) and ".before-" not in p.name and not p.name.endswith(".bak")]
  rows=[file_audit(p,root) for p in sorted(files)]
  counts=collections.Counter(f["category"] for row in rows for f in row["findings"])
  high=sum(counts.get(k,0) for k in ("private_key","github_token","cloud_access_key","google_api_key","url_embedded_password","hardcoded_bearer","secret_assignment"))
  report={"source_root":str(root),"files":len(rows),"high_risk_count":high,"category_counts":dict(counts),"entries":rows,"public_upload_allowed":high==0}
  out=pathlib.Path(args.output);out.parent.mkdir(parents=True,exist_ok=True)
  out.write_text(json.dumps(report,indent=2,ensure_ascii=False),encoding="utf-8")
  print(json.dumps({"files":len(rows),"high_risk_count":high,"counts":dict(counts),"report_path":str(out),"safe_to_publish_automatically":False},ensure_ascii=False))
  if high > 0:
    raise SystemExit("HIGH-RISK CODE SECRET PATTERN DETECTED")
if __name__=="__main__": main()
