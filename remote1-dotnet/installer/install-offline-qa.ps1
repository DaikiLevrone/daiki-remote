# Daiki Remote 1: isolated, offline installation QA. NOT a production installer.
# Copies only source-built reviewed files into a NEW, named folder in the
# Windows temp directory. Never registers services, credentials or Chrome hosts.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][string]$PackageRoot,
 [Parameter(Mandatory=$true)][string]$SandboxRoot,
 [switch]$CheckOnly
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
function Assert-QASandboxTarget([string]$raw) {
 $temp=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
 $target=[IO.Path]::GetFullPath($raw).TrimEnd('\','/')
 $parent=[IO.Path]::GetDirectoryName($target)
 $leaf=[IO.Path]::GetFileName($target)
 if(-not [string]::Equals($parent,$temp,[StringComparison]::OrdinalIgnoreCase) -or
    $leaf -cnotmatch '^daiki-remote1-qa-[0-9a-f]{32}$'){
  throw 'qa_target_must_be_a_new_guid_named_child_of_system_temp'
 }
 return $target
}
$target=Assert-QASandboxTarget $SandboxRoot
$source=(Resolve-Path -LiteralPath $PackageRoot -ErrorAction Stop).Path
$verify=Join-Path $PSScriptRoot 'verify-release-package.ps1'
if(-not(Test-Path -LiteralPath $verify -PathType Leaf)){throw 'package_verifier_missing'}
$validation=@(& $verify -PackageRoot $source)
$success=$false
foreach($line in $validation){
 if([string]$line -match '"ok":true' -and [string]$line -match '"executables":5'){$success=$true}
}
if(-not $success){throw 'package_validation_not_confirmed'}
$manifest=Get-Content -LiteralPath (Join-Path $source 'source-build-manifest.json') -Raw -ErrorAction Stop|ConvertFrom-Json
$files=@($manifest.files.PSObject.Properties)
if($files.Count -lt 30){throw 'incomplete_qa_package'}
if(Test-Path -LiteralPath $target){throw 'qa_sandbox_already_exists_refusing_to_overwrite'}
if($CheckOnly){
 [ordered]@{ok=$true;check_only=$true;files=$files.Count;would_install_to=$target;production_changes=$false}|ConvertTo-Json -Compress
 return
}
$created=$false
try{
 New-Item -Path $target -ItemType Directory -ErrorAction Stop|Out-Null
 $created=$true
 $relatives=New-Object System.Collections.Generic.List[string]
 foreach($entry in $files) {
  $name=[string]$entry.Name
  if($name -notmatch '^[a-zA-Z0-9._/-]+$' -or $name.Contains('..') -or $name.StartsWith('/')){
   throw ('unsafe_qa_file_name='+$name)
  }
  $relative=$name.Replace('/','\')
  $src=Join-Path $source $relative
  $dst=Join-Path $target $relative
  $parent=Split-Path -Parent $dst
  New-Item -Path $parent -ItemType Directory -Force|Out-Null
  Copy-Item -LiteralPath $src -Destination $dst -ErrorAction Stop
  $expect=[string]$entry.Value.sha256
  $digest=(Get-FileHash -LiteralPath $dst -Algorithm SHA256).Hash
  if($expect -cne $digest){throw ('sandbox_copy_digest_mismatch='+$name)}
  $relatives.Add($name)
 }
 Copy-Item -LiteralPath (Join-Path $source 'source-build-manifest.json') -Destination (Join-Path $target 'source-build-manifest.json')
 $marker=[ordered]@{
  kind='DAIKI_REMOTE1_OFFLINE_QA_SANDBOX'
  version=[string]$manifest.version
  installation_type='temporary_files_only'
  production_services_modified=$false
  chrome_registration_modified=$false
  source_file_count=$files.Count
  file_names=@($relatives)
  manifest_sha256=(Get-FileHash -LiteralPath (Join-Path $target 'source-build-manifest.json') -Algorithm SHA256).Hash
 }
 $marker|ConvertTo-Json -Depth 7 | Set-Content -LiteralPath (Join-Path $target 'qa-sandbox-state.json') -Encoding UTF8
 [ordered]@{ok=$true;installed_files=$files.Count;version=[string]$manifest.version;temporary_sandbox=$true;production_changes=$false}|ConvertTo-Json -Compress
}catch{
 if($created -and (Test-Path -LiteralPath $target)){
  Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
 }
 throw
}
