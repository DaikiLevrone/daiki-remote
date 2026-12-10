# Daiki Remote MCP: Windows startup repair for an already owner-approved pairing.
# Visible scheduled task; no extra resident service. Never enrolls, grants file
# permissions, or overrides an administrator-disabled task.
[CmdletBinding()]
param([switch]$CheckOnly)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$base='https://daiki-remote-mcp-installer.vercel.app'
$data=Join-Path $env:ProgramData 'DaikiRemoteMCP'
$configPath=Join-Path $data 'agent.json'
$updaterPath=Join-Path $data 'auto-update.ps1'
$service=Get-Service -Name 'DaikiRemoteMCP' -ErrorAction SilentlyContinue
if(-not $service){Write-Output 'DAIKI_LOADER_REPAIR_REQUIRED missing_service';return}
if($service.Status -ne 'Running'){Write-Output 'DAIKI_LOADER_REPAIR_REQUIRED service_not_running';return}
if(-not(Test-Path -LiteralPath $configPath -PathType Leaf)){Write-Output 'DAIKI_LOADER_REPAIR_REQUIRED missing_owner_config';return}
$cfg=$null
try{$cfg=Get-Content -LiteralPath $configPath -Raw | ConvertFrom-Json}catch{}
if(-not $cfg -or -not $cfg.DeviceId -or -not $cfg.JobRoot -or @($cfg.AllowedRoots).Count -lt 1 -or
   -not $cfg.Server -or ([uri]$cfg.Server).Scheme -ne 'https'){
 Write-Output 'DAIKI_LOADER_REPAIR_REQUIRED invalid_owner_config';return
}
$needsRestore= -not(Test-Path -LiteralPath $updaterPath -PathType Leaf)
if(-not $needsRestore){
 $parseErrors=$null
 [Management.Automation.Language.Parser]::ParseFile($updaterPath,[ref]$null,[ref]$parseErrors)|Out-Null
 if($parseErrors){$needsRestore=$true}
}
if($CheckOnly){
 Write-Output ('DAIKI_LOADER_CHECK '+$(if($needsRestore){'missing_or_invalid_updater'}else{'updater_present'}))
 return
}
if($needsRestore){
 $manifest=Invoke-RestMethod -Uri ($base+'/manifest.json') -TimeoutSec 25
 $expected=[string]$manifest.files.'auto-update.ps1'.sha256
 if($expected -notmatch '^[A-Fa-f0-9]{64}$'){throw 'Invalid official updater checksum'}
 $temp=Join-Path $env:TEMP ('DaikiUpdaterRepair-'+[guid]::NewGuid().ToString('N')+'.ps1')
 try{
  $uri=$base+'/auto-update.ps1'
  if(Get-Command curl.exe -ErrorAction SilentlyContinue){
   & curl.exe --fail --location --retry 2 --connect-timeout 12 --max-time 90 --silent --show-error --output $temp $uri
   if($LASTEXITCODE -ne 0){throw 'Official updater download failed'}
  }else{Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $temp -TimeoutSec 60}
  if((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $expected){throw 'Downloaded updater checksum mismatch'}
  $parseErrors=$null
  [Management.Automation.Language.Parser]::ParseFile($temp,[ref]$null,[ref]$parseErrors)|Out-Null
  if($parseErrors){throw 'Downloaded updater has invalid PowerShell syntax'}
  $new=$updaterPath+'.repair-new'
  Copy-Item -LiteralPath $temp -Destination $new -Force
  Move-Item -LiteralPath $new -Destination $updaterPath -Force
  Write-Output 'DAIKI_LOADER_UPDATER_RESTORED'
 }finally{Remove-Item -LiteralPath $temp -Force -ErrorAction SilentlyContinue}
}
# The updater validates the original pairing and restores only its own tasks.
& powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $updaterPath -RepairOnly
if($LASTEXITCODE -ne 0){throw 'RepairOnly returned a failed status'}
Write-Output 'DAIKI_LOADER_COMPLETE'
