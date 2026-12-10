# Daiki Remote 1 - read-only verification of unsigned/signed source-built releases.
# QA sandbox mode copies files and cleans them up. Neither mode installs services or modifies Chrome.
[CmdletBinding()]
param(
 [string]$PackageRoot=(Join-Path $PSScriptRoot '..'),
 [switch]$SandboxCopy
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $PackageRoot).Path
$manifestFile=Join-Path $root 'source-build-manifest.json'
if(-not(Test-Path -LiteralPath $manifestFile -PathType Leaf)){throw 'release_manifest_missing'}
$manifest=Get-Content -LiteralPath $manifestFile -Raw|ConvertFrom-Json
if($manifest.platform -cne 'win-x64'){throw 'wrong_platform'}
$required=@('DaikiRemoteAgent.exe','DaikiReadTools.exe','DaikiFileTransfer.exe','DaikiScreenHost.exe','DaikiChromeBridge.exe')
$records=@($manifest.files.PSObject.Properties)
foreach($name in $required){if($records.Name -cnotcontains $name){throw ('required_binary_missing='+$name)}}
$extensions=@($records |Where-Object {$_.Name -like 'chrome-extension/*'})
if($extensions.Count -ne 18){throw 'chrome_extension_incomplete'}
if($records.Name -cnotcontains 'native-host-manifest.template.json'){throw 'native_manifest_missing'}
$rootPrefix=$root.TrimEnd('\')+'\'
$checked=New-Object System.Collections.Generic.List[object]
foreach($record in $records){
 $rel=[string]$record.Name
 if($rel -notmatch '^[A-Za-z0-9._/-]+$' -or $rel.StartsWith('/') -or $rel.Contains('..') -or $rel.Contains('//')){
  throw ('unsafe_archive_path='+$rel)
 }
 $full=[IO.Path]::GetFullPath((Join-Path $root ($rel.Replace('/','\'))))
 if(-not $full.StartsWith($rootPrefix,[StringComparison]::OrdinalIgnoreCase)){throw 'directory_traversal_rejected'}
 $file=Get-Item -LiteralPath $full -ErrorAction Stop
 if($file.Attributes -band [IO.FileAttributes]::ReparsePoint){throw ('symlink_rejected='+$rel)}
 if($file.Length -ne [long]$record.Value.size){throw ('size_mismatch='+$rel)}
 $hash=(Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
 if($hash -cne ([string]$record.Value.sha256).ToLowerInvariant()){throw ('hash_mismatch='+$rel)}
 $checked.Add([pscustomobject]@{relative=$rel;path=$full;hash=$hash})|Out-Null
}
$sig=@($required|ForEach-Object{
 [pscustomobject]@{name=$_;status=[string](Get-AuthenticodeSignature -LiteralPath (Join-Path $root $_)).Status}
})
$copyVerified=$false
if($SandboxCopy){
 $tmp=Join-Path $env:TEMP ('daiki-remote1-sandbox-'+[Guid]::NewGuid().ToString('N'))
 New-Item -ItemType Directory -Path $tmp -ErrorAction Stop|Out-Null
 try {
  foreach($item in $checked){
   $destination=Join-Path $tmp ($item.relative.Replace('/','\'))
   $parent=Split-Path -Parent $destination
   New-Item -ItemType Directory -Path $parent -Force|Out-Null
   Copy-Item -LiteralPath $item.path -Destination $destination -ErrorAction Stop
   $digest=(Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
   if($digest -cne $item.hash){throw ('sandbox_hash_changed='+$item.relative)}
  }
  $copyVerified=$true
 }finally{Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue}
}
[ordered]@{ok=$true;verified_files=$checked.Count;executables=$required.Count;chrome_extension_files=$extensions.Count;all_signed=(@($sig|Where-Object {$_.status -cne 'Valid'}).Count -eq 0);sandbox_copy_verified=$copyVerified;modifies_production=$false}|ConvertTo-Json -Compress
