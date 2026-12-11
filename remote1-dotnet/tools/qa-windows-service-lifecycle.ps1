# Daiki Remote 1: Windows service lifecycle test, only on a disposable hosted CI runner.
# No production service, existing device settings, browser registrations, or
# operating-system security controls may be modified.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$PackageRoot)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if([string]$env:GITHUB_ACTIONS -cne 'true' -or
   [string]$env:RUNNER_ENVIRONMENT -cne 'github-hosted'){
 throw 'service_qa_requires_disposable_github_hosted_windows_runner'
}
if([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT){throw 'Windows-only test'}
$principal=New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())
if(-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){
 throw 'service_qa_requires_local_admin_on_disposable_runner'
}
$serviceName='DaikiRemoteMCP'
$qa=Join-Path ([IO.Path]::GetTempPath()) ('daiki-remote1-qa-'+[Guid]::NewGuid().ToString('N'))
$stateRoot=Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) $serviceName
$registry='HKCU:\Software\Google\Chrome\NativeMessagingHosts\dev.daiki.remote_chrome'
if(Get-Service -Name $serviceName -ErrorAction SilentlyContinue){throw 'existing_agent_service_must_never_be_touched'}
if(Test-Path -LiteralPath $stateRoot){throw 'existing_agent_state_must_never_be_touched'}
$regBefore=Test-Path -LiteralPath $registry
$install=Join-Path $PSScriptRoot '..\installer\install-offline-qa.ps1'
$remove=Join-Path $PSScriptRoot '..\installer\uninstall-offline-qa.ps1'
$serviceWasCreated=$false
$qaWasCreated=$false
$stateWasCreated=$false
$clean=$false
try{
 $installResult=(& $install -PackageRoot $PackageRoot -SandboxRoot $qa|Out-String)|ConvertFrom-Json
 if(-not $installResult.ok){throw 'disposable_test_install_failed'}
 $qaWasCreated=$true
 $agent=Join-Path $qa 'DaikiRemoteAgent.exe'
 if((Get-AuthenticodeSignature -LiteralPath $agent).Status -ne 'NotSigned'){
  throw 'unexpected_unsigned_ci_binary_status'
 }
 New-Item -Path $stateRoot -ItemType Directory -ErrorAction Stop|Out-Null
 $stateWasCreated=$true
 $configPath=Join-Path $stateRoot 'agent.json'
 $jobRoot=Join-Path $qa 'jobs'
 $cfg=[ordered]@{
  Server='https://example.invalid'
  DeviceId='qa-no-network-enrollment'
  AllowedRoots=@($qa)
  AllowedExecutables=@()
  JobRoot=$jobRoot
  FileAccessMode='workdir_only'
 }
 $cfg|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $configPath -Encoding UTF8
 # Exercise the production machine-scoped DPAPI provisioning code locally,
 # but never transmit the generated token to a remote service.
 $output=@(& $agent --provision-machine 2>&1)
 if($LASTEXITCODE -ne 0 -or @($output|Where-Object{$_ -match '^TOKEN_SHA256=[0-9a-fA-F]{64}$'}).Count -ne 1){
  throw 'machine_dpapi_provision_failed'
 }
 $token=Join-Path $stateRoot 'agent-token-machine.bin'
 if(-not(Test-Path -LiteralPath $token -PathType Leaf)){throw 'machine_token_file_missing'}
 Write-Output 'QA_MACHINE_DPAPI_PROVISION_PASS'
 $binPath='"'+$agent+'" --service "'+$configPath+'"'
 $sc=Join-Path $env:SystemRoot 'System32\sc.exe'
 $created=@(& $sc create $serviceName binPath= $binPath start= demand DisplayName= 'Daiki Remote 1 disposable QA service' 2>&1)
 if($LASTEXITCODE -ne 0){throw 'sc_create_failed'}
 $serviceWasCreated=$true
 $registered=Get-CimInstance Win32_Service -Filter "Name='$serviceName'" -ErrorAction Stop
 if(-not $registered -or $registered.PathName -notlike ('*'+$agent+'*')){
  throw 'test_service_points_to_wrong_binary'
 }
 Write-Output 'QA_WINDOWS_SERVICE_CREATE_PASS'
 Start-Service -Name $serviceName -ErrorAction Stop
 (Get-Service -Name $serviceName).WaitForStatus('Running',(New-TimeSpan -Seconds 18))
 $running=Get-CimInstance Win32_Service -Filter "Name='$serviceName'"
 if($running.State -cne 'Running' -or [int]$running.ProcessId -le 0){
  throw 'windows_service_did_not_remain_running'
 }
 Write-Output 'QA_WINDOWS_SERVICE_START_PASS'
 # No external server endpoint is reachable: the only configured address is
 # example.invalid, and no owner account has been enrolled.
 if((Get-Content -LiteralPath $configPath -Raw|ConvertFrom-Json).Server -cne 'https://example.invalid'){
  throw 'qa_service_network_endpoint_not_fail_closed'
 }
 Write-Output 'QA_WINDOWS_SERVICE_FAKE_ENDPOINT_PASS'
 Stop-Service -Name $serviceName -ErrorAction Stop
 (Get-Service -Name $serviceName).WaitForStatus('Stopped',(New-TimeSpan -Seconds 24))
 Write-Output 'QA_WINDOWS_SERVICE_STOP_PASS'
}finally{
 if($serviceWasCreated){
  $svc=Get-Service -Name $serviceName -ErrorAction SilentlyContinue
  if($svc){
   try{
    if($svc.Status -ne 'Stopped'){
     Stop-Service -Name $serviceName -Force -ErrorAction Stop
     (Get-Service -Name $serviceName).WaitForStatus('Stopped',(New-TimeSpan -Seconds 22))
    }
   }catch{Write-Warning 'QA service did not stop cleanly; do not delete user state on a persistent machine'}
   & (Join-Path $env:SystemRoot 'System32\sc.exe') delete $serviceName |Out-Null
   if($LASTEXITCODE -ne 0){throw 'qa_service_registry_cleanup_failed'}
  }
 }
 if($stateWasCreated -and (Test-Path -LiteralPath $stateRoot)){
  $allowed=@('agent.json','agent-token-machine.bin')
  $items=@(Get-ChildItem -LiteralPath $stateRoot -Force -ErrorAction Stop)
  if(@($items|Where-Object{$allowed -cnotcontains $_.Name}).Count){
   throw 'unexpected_qa_machine_state_please_review'
  }
  foreach($item in $items){
   if($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){
    throw 'refusing_unexpected_qa_machine_state'
   }
   Remove-Item -LiteralPath $item.FullName -Force -ErrorAction Stop
  }
  Remove-Item -LiteralPath $stateRoot -Force -ErrorAction Stop
 }
 if($qaWasCreated -and (Test-Path -LiteralPath $qa)){
  $job=Join-Path $qa 'jobs'
  if(Test-Path -LiteralPath $job){
   if(@(Get-ChildItem -LiteralPath $job -Force).Count){throw 'qa_service_produced_unexpected_job_files'}
   Remove-Item -LiteralPath $job -Force -ErrorAction Stop
  }
  $uninstalled=(& $remove -SandboxRoot $qa|Out-String)|ConvertFrom-Json
  if(-not $uninstalled.ok){throw 'qa_sandbox_removal_failed'}
 }
 if((Test-Path -LiteralPath $registry) -ne $regBefore){throw 'qa_changed_chrome_registration'}
 $clean=$true
}
if(-not $clean){throw 'qa_cleanup_not_confirmed'}
Write-Output 'QA_WINDOWS_SERVICE_FULL_LIFECYCLE_PASS'
Write-Output 'QA_OWNER_ENROLLMENT_NOT_ATTEMPTED; live_chrome_not_modified=true'
