# Explicit per-user registration for an owner-authorized Chrome extension.
# Does not load or activate the extension; never disables Windows security.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][string]$HostExe,
 [Parameter(Mandatory=$true)][string]$ExtensionId,
 [switch]$CheckOnly,
 [switch]$ConfirmOwnerAuthorization
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if($ExtensionId -cnotmatch '^[a-p]{32}$'){throw 'invalid_chrome_extension_id'}
$resolved=(Resolve-Path -LiteralPath $HostExe -ErrorAction Stop).Path
if([IO.Path]::GetFileName($resolved) -cne 'DaikiChromeBridge.exe'){throw 'invalid_bridge_executable_name'}
$signature=(Get-AuthenticodeSignature -LiteralPath $resolved).Status
$manifest=[ordered]@{
 name='dev.daiki.remote_chrome'
 description='Daiki Remote 1 - owner-authorized local Chrome bridge'
 path=$resolved
 type='stdio'
 allowed_origins=@('chrome-extension://'+$ExtensionId+'/')
}
if($CheckOnly){
 [pscustomobject]@{ok=$true;check_only=$true;signature_status=[string]$signature;exe_name=[IO.Path]::GetFileName($resolved);native_manifest_ready=$true;registry_modified=$false}|ConvertTo-Json -Compress
 return
}
if(-not $ConfirmOwnerAuthorization){throw 'owner_confirmation_required'}
if($signature -ne 'Valid'){throw 'trusted_authenticode_signature_required'}
$targetDir=Join-Path $env:LOCALAPPDATA 'DaikiRemoteMCP\chrome-native-host'
New-Item -ItemType Directory -Path $targetDir -Force|Out-Null
$target=Join-Path $targetDir 'dev.daiki.remote_chrome.json'
$json=($manifest|ConvertTo-Json -Depth 4)
[IO.File]::WriteAllText($target,$json,[Text.UTF8Encoding]::new($false))
$reg='HKCU:\Software\Google\Chrome\NativeMessagingHosts\dev.daiki.remote_chrome'
New-Item -Path $reg -Force|Out-Null
Set-Item -LiteralPath $reg -Value $target
Write-Output 'DAIKI_CHROME_NATIVE_HOST_REGISTERED; user_consent=true; signature_valid=true'
