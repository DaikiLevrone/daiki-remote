# Build a signing-only artifact directory with precisely the six reviewed Remote 1 files.
# No production install, service changes, browser activation or Windows security changes.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][string]$UnsignedRoot,
 [Parameter(Mandatory=$true)][string]$OutputDirectory
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$source=(Resolve-Path -LiteralPath $UnsignedRoot -ErrorAction Stop).Path
$verification=Join-Path $PSScriptRoot '..\remote1-dotnet\installer\verify-release-package.ps1'
& $verification -PackageRoot $source -SandboxCopy | Out-Null
$manifest=Get-Content (Join-Path $source 'source-build-manifest.json') -Raw|ConvertFrom-Json
$target=@('DaikiRemoteAgent.exe','DaikiReadTools.exe','DaikiFileTransfer.exe','DaikiScreenHost.exe','DaikiChromeBridge.exe','register-chrome-native-host.ps1')
if(Test-Path -LiteralPath $OutputDirectory){throw 'Refusing to overwrite an existing signing staging directory'}
New-Item -Path $OutputDirectory -ItemType Directory -ErrorAction Stop|Out-Null
foreach($name in $target){
 if($manifest.files.PSObject.Properties.Name -cnotcontains $name){throw ('missing_manifest_record='+$name)}
 $file=Join-Path $source $name
 $item=Get-Item -LiteralPath $file -ErrorAction Stop
 if($item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'symlink_rejected'}
 $expected=[string]$manifest.files.$name.sha256
 $actual=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
 if($actual -cne $expected){throw ('hash_mismatch='+$name)}
 if((Get-AuthenticodeSignature -LiteralPath $file).Status -ne 'NotSigned'){
  throw ('signing_input_not_unsigned='+$name)
 }
 Copy-Item -LiteralPath $file -Destination (Join-Path $OutputDirectory $name)
}
$names=@(Get-ChildItem -LiteralPath $OutputDirectory -File|Select-Object -ExpandProperty Name)
if($names.Count -ne $target.Count){throw 'unexpected_signing_payload_count'}
foreach($n in $target){if($names -cnotcontains $n){throw ('missing_signing_input='+$n)}}
[ordered]@{
  ok=$true;component_count=5;registered_host_script=1;package_file_count=6;
  owner_config_modified=$false;excluded_private_bootstrap=$true;signpath_approved=$false
}|ConvertTo-Json -Compress
