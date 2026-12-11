# Daiki Remote 1: remove only our isolated offline QA sandbox.
# Reject unknown user files, symlinks, unexpected targets, and production paths.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][string]$SandboxRoot,
 [switch]$CheckOnly
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$temp=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
$target=[IO.Path]::GetFullPath($SandboxRoot).TrimEnd('\','/')
$parent=[IO.Path]::GetDirectoryName($target)
$leaf=[IO.Path]::GetFileName($target)
if(-not [string]::Equals($parent,$temp,[StringComparison]::OrdinalIgnoreCase) -or
    $leaf -cnotmatch '^daiki-remote1-qa-[0-9a-f]{32}$'){
 throw 'refusing_to_uninstall_outside_qa_temp'
}
$folder=Get-Item -LiteralPath $target -ErrorAction Stop
if(-not $folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)){
 throw 'qa_folder_must_be_real_directory'
}
$marker=Join-Path $target 'qa-sandbox-state.json'
if(-not(Test-Path -LiteralPath $marker -PathType Leaf)){throw 'missing_qa_sandbox_marker'}
$state=Get-Content -LiteralPath $marker -Raw -ErrorAction Stop|ConvertFrom-Json
if($state.kind -cne 'DAIKI_REMOTE1_OFFLINE_QA_SANDBOX' -or
   $state.installation_type -cne 'temporary_files_only' -or
   $state.production_services_modified -ne $false -or
   $state.chrome_registration_modified -ne $false){
 throw 'qa_marker_not_trusted'
}
$manifest=Join-Path $target 'source-build-manifest.json'
$sha=(Get-FileHash -LiteralPath $manifest -Algorithm SHA256 -ErrorAction Stop).Hash
if($sha -cne [string]$state.manifest_sha256){throw 'qa_manifest_was_modified'}
$expected=@($state.file_names|ForEach-Object{[string]$_})+@('source-build-manifest.json','qa-sandbox-state.json')
if($expected.Count -lt 32){throw 'qa_marker_file_count_invalid'}
$entries=@(Get-ChildItem -LiteralPath $target -Recurse -Force -ErrorAction Stop)
$files=@($entries|Where-Object{ -not $_.PSIsContainer })
foreach($entry in $entries){
 if($entry.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'qa_symlink_detected_refusing_deletion'}
}
if($files.Count -ne $expected.Count){throw 'qa_directory_contains_unrecognized_files'}
$names=@($files|ForEach-Object{$_.FullName.Substring($target.Length+1).Replace('\','/')})
foreach($name in $names){
 if($expected -cnotcontains $name){throw ('qa_directory_contains_unexpected_file='+$name)}
}
foreach($name in $expected){
 if(@($names|Where-Object{$_ -ceq $name}).Count -ne 1){throw ('duplicate_or_missing_qa_file='+$name)}
}
if($CheckOnly){
 [ordered]@{ok=$true;check_only=$true;files_verified=$files.Count;production_changes=$false}|ConvertTo-Json -Compress
 return
}
Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction Stop
if(Test-Path -LiteralPath $target){throw 'qa_sandbox_not_deleted'}
[ordered]@{ok=$true;uninstalled_sandbox=$true;files_removed=$files.Count;production_changes=$false}|ConvertTo-Json -Compress
