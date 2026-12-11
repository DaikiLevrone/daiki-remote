# Windows offline QA: stage a complete public release and remove it without
# service or Chrome changes. Use on ephemeral runners or an authorized QA PC.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$PackageRoot)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$install=Join-Path $PSScriptRoot '..\installer\install-offline-qa.ps1'
$remove=Join-Path $PSScriptRoot '..\installer\uninstall-offline-qa.ps1'
$sandbox=Join-Path ([IO.Path]::GetTempPath()) ('daiki-remote1-qa-'+[guid]::NewGuid().ToString('N'))
$registry='HKCU:\Software\Google\Chrome\NativeMessagingHosts\dev.daiki.remote_chrome'
$regBefore=Test-Path -LiteralPath $registry
$svc=Get-Service DaikiRemoteMCP -ErrorAction SilentlyContinue
$svcBefore=if($svc){[string]$svc.Status}else{'not_installed'}
$installed=$false
try{
 $check=(& $install -PackageRoot $PackageRoot -SandboxRoot $sandbox -CheckOnly |Out-String)|ConvertFrom-Json
 if(-not $check.ok -or -not $check.check_only -or (Test-Path $sandbox)){
  throw 'qa_installer_dry_run_invalid'
 }
 Write-Output 'QA_DRY_RUN_PASS'
 $out=(& $install -PackageRoot $PackageRoot -SandboxRoot $sandbox |Out-String)|ConvertFrom-Json
 $installed=$true
 if(-not $out.ok -or $out.installed_files -lt 30){throw 'qa_install_failed'}
 Write-Output ('QA_OFFLINE_INSTALL_PASS;files='+$out.installed_files)
 foreach($name in @('DaikiRemoteAgent.exe','DaikiReadTools.exe','DaikiFileTransfer.exe','DaikiScreenHost.exe','DaikiChromeBridge.exe')){
  $p=Join-Path $sandbox $name
  if(-not(Test-Path -LiteralPath $p -PathType Leaf)){throw ('missing_sandbox_executable='+$name)}
 }
 $transfer=Join-Path $sandbox 'DaikiFileTransfer.exe'
 $test=@(& $transfer selftest 2>&1)
 if($LASTEXITCODE -ne 0 -or ([string]($test -join ' ')) -notmatch 'DAIKI_TRANSFER_QA_OK'){
  throw ('transfer_selftest_failed='+([string]($test -join ' ')).Substring(0,[Math]::Min(200,([string]($test -join ' ')).Length)))
 }
 Write-Output 'QA_TRANSFER_EXECUTION_PASS'
 $read=Join-Path $sandbox 'DaikiReadTools.exe'
 $result=@(& $read --version 2>&1)
 if($LASTEXITCODE -ne 0 -or [string]($result -join ' ') -notmatch 'DaikiReadTools'){
  throw 'readtools_unconfigured_version_probe_failed'
 }
 Write-Output 'QA_READTOOLS_CLEAN_STARTUP_PASS'
 # Only on a disposable GitHub-hosted runner, create a temporary authorized
 # fixture in ProgramData. Never create it on HP or any self-hosted runner.
 if([string]$env:GITHUB_ACTIONS -ceq 'true' -and [string]$env:RUNNER_ENVIRONMENT -ceq 'github-hosted'){
  $stateRoot=Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'DaikiRemoteMCP'
  if(Test-Path -LiteralPath $stateRoot){throw 'qa_runner_has_existing_daiki_state'}
  $fixture=Join-Path $stateRoot 'agent.json'
  $jobs=$null
  $qaTelemetry=$null
  New-Item -Path $stateRoot -ItemType Directory -ErrorAction Stop|Out-Null
  try {
   $jobs=Join-Path $sandbox 'jobs'
   New-Item -Path $jobs -ItemType Directory -ErrorAction Stop|Out-Null
   $qaTelemetry=Join-Path $jobs 'setting_telemetryEnabled.txt'
   [IO.File]::WriteAllText($qaTelemetry,'false',[Text.Encoding]::ASCII)
   $cfg=[ordered]@{
    Server='https://example.invalid'
    DeviceId='qa-sandbox-device'
    AllowedRoots=@($sandbox)
    AllowedExecutables=@()
    JobRoot=$jobs
    FileAccessMode='workdir_only'
   }
   $cfg|ConvertTo-Json -Depth 4|Set-Content -LiteralPath $fixture -Encoding UTF8
   $actual=@(& $read --operation get_agent_version --json '{}' 2>&1)
   if($LASTEXITCODE -ne 0 -or [string]($actual -join ' ') -notmatch 'DaikiReadTools'){
    throw 'readtools_clean_runner_configured_operation_failed'
   }
   Write-Output 'QA_READTOOLS_OWNER_CONFIG_FIXTURE_EXECUTION_PASS'
  }finally{
   # A real ReadTools command would normally record telemetry under JobRoot.
   # The QA sandbox disables it explicitly and removes its preference file;
   # the strict uninstaller still rejects any unexpected files.
   if($qaTelemetry -and (Test-Path -LiteralPath $qaTelemetry)){
    Remove-Item -LiteralPath $qaTelemetry -Force -ErrorAction Stop
   }
   if($jobs -and (Test-Path -LiteralPath $jobs) -and
      @(Get-ChildItem -LiteralPath $jobs -Force).Count -eq 0){
    Remove-Item -LiteralPath $jobs -Force -ErrorAction Stop
   }
   Remove-Item -LiteralPath $fixture -Force -ErrorAction SilentlyContinue
   if((Test-Path -LiteralPath $stateRoot) -and
      @(Get-ChildItem -LiteralPath $stateRoot -Force).Count -eq 0){
    Remove-Item -LiteralPath $stateRoot -Force -ErrorAction Stop
   }
  }
 }
 $regscript=Join-Path $sandbox 'register-chrome-native-host.ps1'
 $native=Join-Path $sandbox 'DaikiChromeBridge.exe'
 $regcheck=(& $regscript -HostExe $native -ExtensionId 'gbdnoekimjdmicfhajmbdinffmanmmfn' -CheckOnly|Out-String)|ConvertFrom-Json
 if(-not $regcheck.ok -or -not $regcheck.check_only -or $regcheck.registry_modified){throw 'native_registration_check_failed'}
 Write-Output 'QA_CHROME_NATIVE_REGISTRATION_DRY_RUN_PASS'
 $unexpected=Join-Path $sandbox 'unexpected_user_file.txt'
 Set-Content -LiteralPath $unexpected -Value 'QA owned file: uninstall must refuse unexpected content' -Encoding UTF8
 $rejected=$false
 try{& $remove -SandboxRoot $sandbox -CheckOnly|Out-Null}
 catch{$rejected=$true}
 finally{Remove-Item -LiteralPath $unexpected -Force -ErrorAction SilentlyContinue}
 if(-not $rejected){throw 'qa_uninstaller_failed_to_reject_unknown_file'}
 Write-Output 'QA_UNINSTALL_REJECTS_UNKNOWN_FILE_PASS'
 $outside=Join-Path $env:ProgramFiles 'DaikiRemoteMCP'
 $refused=$false
 try{& $remove -SandboxRoot $outside -CheckOnly |Out-Null}
 catch{$refused=$true}
 if(-not $refused){throw 'qa_uninstaller_accepted_production_path'}
 Write-Output 'QA_UNINSTALL_REJECTS_PRODUCTION_PATH_PASS'
 $would=(& $remove -SandboxRoot $sandbox -CheckOnly|Out-String)|ConvertFrom-Json
 if(-not $would.ok -or $would.files_verified -lt 32){throw 'qa_uninstaller_check_failed'}
 Write-Output 'QA_UNINSTALL_DRY_RUN_PASS'
 $removed=(& $remove -SandboxRoot $sandbox|Out-String)|ConvertFrom-Json
 $installed=$false
 if(-not $removed.ok -or (Test-Path -LiteralPath $sandbox)){throw 'qa_uninstall_failed'}
 Write-Output 'QA_SANDBOX_UNINSTALL_PASS'
}finally{
 if($installed -and (Test-Path -LiteralPath $sandbox)){
  try{& $remove -SandboxRoot $sandbox|Out-Null}
  catch{Write-Warning 'QA cleanup refused: sandbox unexpectedly contains files; review manually.'}
 }
}
$svcAfter=Get-Service DaikiRemoteMCP -ErrorAction SilentlyContinue
$svcStatus=if($svcAfter){[string]$svcAfter.Status}else{'not_installed'}
if($svcStatus -cne $svcBefore){throw 'production_service_changed_by_qa'}
if((Test-Path -LiteralPath $registry) -ne $regBefore){throw 'chrome_native_registry_changed_by_qa'}
Write-Output 'QA_NO_SERVICE_OR_CHROME_MUTATION_PASS'
