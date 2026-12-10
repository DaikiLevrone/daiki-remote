# Fail closed on accidental publication of installed state, credentials or binaries.
[CmdletBinding()]
param([string]$Root=(Join-Path $PSScriptRoot '..'))
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$rootPath=(Resolve-Path -LiteralPath $Root).Path
$forbiddenNames=@('agent.json','agent-token.bin','agent-token-machine.bin','screen-consent.dat','release.json','.env','.env.local')
$forbiddenExtensions=@('.pfx','.p12','.pem','.key','.p8','.snk','.exe','.dll','.pdb','.sqlite','.sqlite3','.db')
$excluded=@('.git','.artifacts','bin','obj','.vercel','node_modules')
$files=Get-ChildItem -LiteralPath $rootPath -Recurse -File -Force|Where-Object {
 $parts=$_.FullName.Substring($rootPath.Length).TrimStart('\').Split('\')
 @($parts|Where-Object {$_ -in $excluded}).Count -eq 0
}
$problems=New-Object System.Collections.Generic.List[string]
foreach($f in $files){
 if($f.Name -in $forbiddenNames -or $f.Extension.ToLowerInvariant() -in $forbiddenExtensions){
  $problems.Add('Forbidden file: '+$f.FullName.Substring($rootPath.Length))
  continue
 }
 $text=Get-Content -LiteralPath $f.FullName -Raw -ErrorAction SilentlyContinue
 if(-not $text){continue}
 foreach($pattern in @(
  '-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----',
  'github_pat_[A-Za-z0-9_]{20,}',
  'gh[pousr]_[A-Za-z0-9]{30,}',
  'sk-proj-[A-Za-z0-9_-]{20,}',
  'AKIA[0-9A-Z]{16}',
  '(?i)(?:api[_-]?key|client[_-]?secret|password)\s*[:=]\s*["\x27][a-z0-9_./+-]{24,}'
  )){
  if([regex]::IsMatch($text,$pattern)){$problems.Add('Sensitive content candidate: '+$f.FullName.Substring($rootPath.Length))}
 }
}
if($problems.Count -gt 0){
 $problems|ForEach-Object{Write-Output ('SOURCE_AUDIT_FAIL: '+$_)}
 throw ('Public source inspection failed: '+$problems.Count+' issue(s)')
}
Write-Output ('SOURCE_AUDIT_PASS; files='+$files.Count+'; credentials=not_detected; forbidden_binaries=none')
