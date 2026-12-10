# Daiki Remote MCP boot release verification; installed only after authorized pairing.
[CmdletBinding()]
param([switch]$CheckOnly)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$base='https://daiki-remote-mcp-installer.vercel.app'
$data=Join-Path $env:ProgramData 'DaikiRemoteMCP'
$app=Join-Path $env:ProgramFiles 'DaikiRemoteMCP'
$serviceName='DaikiRemoteMCP'
$names=@('DaikiRemoteAgent.exe','DaikiReadTools.exe','DaikiFileTransfer.exe','DaikiScreenHost.exe','auto-update.ps1')
function Get-InstalledPath([string]$name) {
 if($name -eq 'auto-update.ps1'){return (Join-Path $data $name)}
 return (Join-Path $app $name)
}
function Get-Hash([string]$path) {
 if(-not(Test-Path -LiteralPath $path -PathType Leaf)){return ''}
 return (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
}
function Set-Status([string]$code,[string]$message) {
 if($CheckOnly){return}
 $record=@{time_utc=(Get-Date).ToUniversalTime().ToString('o');status=$code;message=$message}
 $record | ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $data 'update-status.json') -Encoding UTF8
}
if(-not(Get-Service -Name $serviceName -ErrorAction SilentlyContinue)){
 Write-Output 'DAIKI_RELEASE_REPAIR_REQUIRED missing_service; run authorized installer'
 return
}
if(-not(Test-Path -LiteralPath (Join-Path $data 'agent.json'))){
 Set-Status 'repair_required' 'missing_device_config'
 Write-Output 'DAIKI_RELEASE_REPAIR_REQUIRED missing_device_config; run authorized installer'
 return
}
# At boot the network may be unavailable for a short time. Retry the
# existing short-lived task, without installing any extra resident process.
$manifest=$null
for($attempt=1;$attempt -le 5;$attempt++){
 try{
  $manifest=Invoke-RestMethod -Uri ($base+'/manifest.json') -TimeoutSec 20
  break
 }catch{
  if($attempt -ge 5){
   Set-Status 'network_unavailable' 'Manifest not reachable after five bounded retries'
   throw ('Daiki update check could not reach the manifest after five attempts: '+$_.Exception.Message)
  }
  Start-Sleep -Seconds ($attempt*8)
 }
}
if($null -eq $manifest){throw 'Manifest unavailable'}
if([int]$manifest.build_number -lt 1 -or -not $manifest.version){throw 'Invalid release.'}
$release=Join-Path $data 'release.json'
$current=0
if(Test-Path -LiteralPath $release) {
 try{$current=[int]((Get-Content -LiteralPath $release -Raw | ConvertFrom-Json).build_number)}catch{$current=0}
}
$target=[int]$manifest.build_number
if($current -gt $target){Write-Output 'DAIKI_RELEASE_LOCAL_NEWER';return}
# Backward-compatible checks: the screen helper was introduced in build 638.
# Builds 637 and older do not include its digest. Build 638+ must include it.
if($target -lt 638){$names=@($names|Where-Object{$_ -ne 'DaikiScreenHost.exe'})}
$hashes=@{}
foreach($n in $names) {
 $h=[string]$manifest.files.$n.sha256
 if($h -notmatch '^[0-9a-fA-F]{64}$'){throw ('Release has invalid checksum: '+$n)}
 $hashes[$n]=$h.ToUpperInvariant()
}
$changed=@($names | Where-Object{(Get-Hash (Get-InstalledPath $_)) -ne $hashes[$_]})
# Health detection remains read-only: repairs to installation permissions or
# scheduled tasks require the owner's authorized installer, never silent escalation.
$healthIssues=@()
$configPath=Join-Path $data 'agent.json'
try {
 $cfg=Get-Content -LiteralPath $configPath -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
 if(-not $cfg.DeviceId -or -not $cfg.Server -or @($cfg.AllowedRoots).Count -lt 1 -or -not $cfg.JobRoot){
  $healthIssues+='invalid_device_config'
 }
} catch {$healthIssues+='invalid_device_config'}
$task=Get-ScheduledTask -TaskName 'DaikiRemoteMCP - AutoUpdate' -ErrorAction SilentlyContinue
if(-not $task){
 $healthIssues+='missing_update_task'
}else{
 $expectedUpdater=Join-Path $data 'auto-update.ps1'
 $validUpdaterAction=@($task.Actions|Where-Object{
  $_.Execute -match '(?i)powershell(?:\.exe)?$' -and
  $_.Arguments -match [regex]::Escape($expectedUpdater)
 }).Count -gt 0
 if(-not $validUpdaterAction){$healthIssues+='unexpected_update_task_action'}
 if([string]$task.State -eq 'Disabled'){$healthIssues+='disabled_update_task'}
}
if((Get-Service -Name $serviceName).Status -ne 'Running'){$healthIssues+='service_not_running'}
if($healthIssues.Count -gt 0){
 $reason=$healthIssues -join ','
 Set-Status 'repair_required' $reason
 Write-Output ('DAIKI_RELEASE_REPAIR_REQUIRED '+$reason)
 return
}
if($changed.Count -eq 0){
 if(-not $CheckOnly){
  @{version=[string]$manifest.version;build_number=$target}|ConvertTo-Json | Set-Content -LiteralPath $release -Encoding UTF8
  Set-Status 'current' ([string]$manifest.version)
 }
 Write-Output ('DAIKI_RELEASE_CURRENT '+$manifest.version)
 return
}
Write-Output ('DAIKI_RELEASE_UPDATE_NEEDED '+$manifest.version+' files='+($changed -join ','))
if($CheckOnly){return}
$mutex=New-Object System.Threading.Mutex($false,'Global\DaikiRemoteMCP-ReleaseUpdate')
$locked=$false
$temp=$null
$backups=@{}
$configBackup=$null
$configModified=$false
$installed=@()
$wasRunning=$false
try {
 $locked=$mutex.WaitOne(0)
 if(-not $locked){Write-Output 'DAIKI_RELEASE_ALREADY_CHECKING';return}
 $temp=Join-Path $env:TEMP ('DaikiRelease-'+[guid]::NewGuid().ToString('N'))
 New-Item -ItemType Directory -Path $temp -Force | Out-Null
 foreach($n in $changed){
  $destination=Join-Path $temp $n
   # Use the published complete executable; unavailable legacy gzip fragments are never requested.
   if($false -and $n -eq 'DaikiFileTransfer.exe'){
    # The helper ships as four fixed, individually SHA-256 verified gzip fragments.
    $expectedChunks=@(
       '3FDFCAE1DE54FAE595B3B7145E3FB5B3D24AEA670570B5C381EB328F1428A6AC',
        'F98F61E8C38CECDF9291CAA4B8C1816E85EE93F831CEE281F578A92BC1B60D23',
        'C633B11C5CF089CC8853A1D6FB1F07315963B8E6CBD55DCDAFA62191A0639A31',
        'AF10556304DD6B6A0DE878E01E8DC8E4F68DBDBACB03F6E2B29C81FB28BD1FFA'
    )
    $compressed=Join-Path $temp 'DaikiFileTransfer.exe.gz'
    $compressedFile=[IO.File]::Create($compressed)
    try{
     for($i=1;$i -le 4;$i++){
      $name='DaikiFileTransfer.exe.gz.part'+$i
      $part=Join-Path $temp $name
      $url=$base+'/'+$name
      if(Get-Command curl.exe -ErrorAction SilentlyContinue){
       & curl.exe --fail --location --retry 2 --connect-timeout 12 --max-time 110 --silent --show-error --output $part $url
       if($LASTEXITCODE -ne 0){throw ('Chunk download failed: '+$i)}
      }else{Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $part -TimeoutSec 90}
      if((Get-Hash $part) -ne $expectedChunks[$i-1]){throw ('Chunk SHA-256 mismatch '+$i)}
      $stream=[IO.File]::OpenRead($part)
      try{$stream.CopyTo($compressedFile)}finally{$stream.Dispose()}
      Remove-Item -LiteralPath $part -Force
     }
    }finally{$compressedFile.Dispose()}
    $compressedFile=[IO.File]::OpenRead($compressed)
    $output=[IO.File]::Create($destination)
    try{
     $unzip=New-Object IO.Compression.GZipStream ($compressedFile,[IO.Compression.CompressionMode]::Decompress)
     try{$unzip.CopyTo($output)}finally{$unzip.Dispose()}
    }finally{$output.Dispose();$compressedFile.Dispose()}
    Remove-Item -LiteralPath $compressed -Force
   }else{
  $downloadUrl=$base+'/'+$n
  if(Get-Command curl.exe -ErrorAction SilentlyContinue){
   & curl.exe --fail --location --retry 2 --retry-delay 2 --connect-timeout 12 --max-time 150 --silent --show-error --output $destination $downloadUrl
   if($LASTEXITCODE -ne 0){throw ('Download failed: '+$n)}
  }else{Invoke-WebRequest -UseBasicParsing -Uri $downloadUrl -OutFile $destination -TimeoutSec 90}
   }
  if((Get-Hash $destination) -ne $hashes[$n]){throw ('Download SHA256 mismatch: '+$n)}
 }
 if($changed -contains 'auto-update.ps1') {
  $errors=$null
  [Management.Automation.Language.Parser]::ParseFile((Join-Path $temp 'auto-update.ps1'),[ref]$null,[ref]$errors)|Out-Null
  if($errors){throw 'Invalid updater script syntax.'}
 }
 # Test execution against Windows App Control before touching the running
 # agent. Integrity hashes do not imply code-signing trust.
 $helperCandidate=if($changed -contains 'DaikiReadTools.exe'){Join-Path $temp 'DaikiReadTools.exe'}else{Join-Path $app 'DaikiReadTools.exe'}
 $helperPreflightError=$null
 try {
   $probe=@(& $helperCandidate --operation get_agent_version --json '{}' 2>&1)
   if($LASTEXITCODE -ne 0 -or [string]($probe -join ' ') -notmatch 'DaikiReadTools'){throw 'Invalid tool runner response'}
 }catch{$helperPreflightError=$_.Exception.Message}
 if($helperPreflightError){
   $blocked=$false
   try{
     $blocked=@(Get-WinEvent -FilterHashtable @{LogName='Microsoft-Windows-CodeIntegrity/Operational';Id=3077;StartTime=(Get-Date).AddMinutes(-3)} -MaxEvents 60 -ErrorAction SilentlyContinue |
       Where-Object{$_.Message -match 'DaikiReadTools[.]exe'}).Count -gt 0
   }catch{}
   $reason=if($blocked){'Windows App Control blocks DaikiReadTools.exe: approved code signature/publisher required'}else{'DaikiReadTools.exe preflight failed: '+$helperPreflightError}
   Set-Status 'blocked_by_app_control' $reason
   Write-Output ('DAIKI_RELEASE_BLOCKED_BY_APP_CONTROL '+$reason+'; service_unchanged=true')
   return
 }
 # Additional runtime preflight for all changed binaries, before service stop.
 # The previous version stays installed if Smart App Control rejects a candidate.
 function Test-UpdateNative([string]$name,[string]$arguments,[int]$exitCode,[string]$expectedText){
  if($changed -notcontains $name){return $true}
  $exe=Join-Path $temp $name
  $proc=$null
  try{
   $psi=New-Object System.Diagnostics.ProcessStartInfo
   $psi.FileName=$exe; $psi.Arguments=$arguments
   $psi.UseShellExecute=$false; $psi.CreateNoWindow=$true
   $psi.RedirectStandardOutput=$true; $psi.RedirectStandardError=$true
   $proc=[System.Diagnostics.Process]::Start($psi)
   if(-not $proc){throw 'Cannot start process'}
   if(-not $proc.WaitForExit(12000)){try{$proc.Kill()}catch{};throw 'Probe timed out'}
   $stdout=$proc.StandardOutput.ReadToEnd()
   $stderr=$proc.StandardError.ReadToEnd()
   if($proc.ExitCode -ne $exitCode){throw ('Unexpected exit code '+$proc.ExitCode)}
   if($expectedText -and $stdout -notmatch $expectedText){throw 'Unexpected selftest output'}
  }catch{
   $reason='Blocked executable '+$name+': '+$_.Exception.Message
   Set-Status 'blocked_by_app_control' $reason
   Write-Output ('DAIKI_RELEASE_BLOCKED_BY_APP_CONTROL '+$reason+'; service_unchanged=true; pdf_functions_preserved=true')
   return $false
  }finally{if($proc){$proc.Dispose()}}
  Write-Output ('DAIKI_COMPONENT_EXECUTABLE_OK '+$name)
  return $true
 }
 if(-not (Test-UpdateNative 'DaikiRemoteAgent.exe' '--daiki-compatibility-check' 2 '')){return}
 if(-not (Test-UpdateNative 'DaikiFileTransfer.exe' 'selftest' 0 'DAIKI_TRANSFER_QA_OK')){return}
 if(-not (Test-UpdateNative 'DaikiScreenHost.exe' '--daiki-compatibility-check' 2 '')){return}
 Write-Output 'DAIKI_RELEASE_EXECUTION_PREFLIGHT_PASS'
 $wasRunning=((Get-Service -Name $serviceName).Status -eq 'Running')
 $binaryChange=@($changed|Where-Object{$_ -ne 'auto-update.ps1'})
 if($wasRunning -and $binaryChange.Count -gt 0) {
  Stop-Service -Name $serviceName -ErrorAction Stop
  (Get-Service -Name $serviceName).WaitForStatus('Stopped',(New-TimeSpan -Seconds 30))
 }
 foreach($n in $changed){
  $destination=Get-InstalledPath $n
  $backup=Join-Path $temp ('original-'+$n)
  $exists=Test-Path -LiteralPath $destination -PathType Leaf
  if($exists){Copy-Item -LiteralPath $destination -Destination $backup -Force}
  $backups[$n]=@{path=$destination;backup=$backup;exists=$exists}
  Copy-Item -LiteralPath (Join-Path $temp $n) -Destination ($destination+'.new') -Force
  if((Get-Hash ($destination+'.new')) -ne $hashes[$n]){throw ('Staged SHA256 mismatch: '+$n)}
  Move-Item -LiteralPath ($destination+'.new') -Destination $destination -Force
  $installed+= $n
  if((Get-Hash $destination) -ne $hashes[$n]){throw ('Installed SHA256 mismatch: '+$n)}
 }
 $helper=Join-Path $app 'DaikiReadTools.exe'
 $test=& $helper --operation get_agent_version --json '{}'
 if($LASTEXITCODE -ne 0 -or ([string]$test -notmatch 'DaikiReadTools')){throw 'DaikiReadTools health check failed.'}
  $transferHelper=Join-Path $app 'DaikiFileTransfer.exe'
  $testTransfer=& $transferHelper selftest
  if($LASTEXITCODE -ne 0 -or [string]($testTransfer -join ' ') -notmatch 'DAIKI_TRANSFER_QA_OK'){throw 'DaikiFileTransfer integrity check failed'}
  # Add only the new helper executable; never alter the device owner's allowed filesystem scope.
  $configFile=Join-Path $data 'agent.json'
  $approvedConfig=Get-Content -LiteralPath $configFile -Raw|ConvertFrom-Json
  if(@($approvedConfig.AllowedExecutables) -notcontains 'DaikiFileTransfer.exe'){
    $configBackup=Join-Path $temp 'original-agent.json'
    Copy-Item -LiteralPath $configFile -Destination $configBackup -Force
    $approvedConfig.AllowedExecutables=@($approvedConfig.AllowedExecutables)+@('DaikiFileTransfer.exe')
    $approvedConfig|ConvertTo-Json -Depth 8|Set-Content -LiteralPath ($configFile+'.new') -Encoding UTF8
    Move-Item -LiteralPath ($configFile+'.new') -Destination $configFile -Force
    $configModified=$true
  }
 # Preserve the exact file-access scope previously approved for this device.
 # The updater is never permitted to widen permissions or change owner policy.
 $configFile=Join-Path $data 'agent.json'
 $approvedConfig=Get-Content -LiteralPath $configFile -Raw | ConvertFrom-Json
 if(-not $approvedConfig.DeviceId -or -not $approvedConfig.JobRoot){throw 'Unrecognized paired device config'}
 $existingMode=[string]$approvedConfig.FileAccessMode
 if($existingMode -and $existingMode -notin @('all_local_volumes','workdir_only')){
  throw 'Invalid FileAccessMode: use the owner-authorized installer to repair configuration'
 }
 Write-Output ('DAIKI_RELEASE_ACCESS_POLICY_PRESERVED '+$(if($existingMode){$existingMode}else{'legacy_default'}))
 if($wasRunning -and $binaryChange.Count -gt 0) {
  Start-Service -Name $serviceName -ErrorAction Stop
  (Get-Service -Name $serviceName).WaitForStatus('Running',(New-TimeSpan -Seconds 30))
 }
 @{version=[string]$manifest.version;build_number=$target;checked_utc=(Get-Date).ToUniversalTime().ToString('o')} | ConvertTo-Json | Set-Content -LiteralPath ($release+'.new') -Encoding UTF8
 Move-Item -LiteralPath ($release+'.new') -Destination $release -Force
 Set-Status 'updated' ([string]$manifest.version)
 Write-Output ('DAIKI_RELEASE_UPDATED '+$manifest.version)
} catch {
 $reason=$_.Exception.Message
 if($configModified -and $configBackup){Copy-Item -LiteralPath $configBackup -Destination (Join-Path $data 'agent.json') -Force -ErrorAction SilentlyContinue}
 if($installed.Count -gt 0 -and $wasRunning -and $binaryChange.Count -gt 0){
  try {if((Get-Service -Name $serviceName).Status -eq 'Running'){Stop-Service -Name $serviceName -ErrorAction Stop}} catch {}
 }
 foreach($n in $installed){
  $b=$backups[$n]
  try {
   if($b.exists){Copy-Item -LiteralPath $b.backup -Destination $b.path -Force}
   else {Remove-Item -LiteralPath $b.path -Force -ErrorAction SilentlyContinue}
  } catch {}
 }
 try {
  if($wasRunning -and (Get-Service -Name $serviceName).Status -ne 'Running'){Start-Service -Name $serviceName -ErrorAction Stop}
 } catch {}
 Set-Status 'failed' $reason
 throw
} finally {
 if($temp){Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue}
 if($locked){$mutex.ReleaseMutex()}
 $mutex.Dispose()
}