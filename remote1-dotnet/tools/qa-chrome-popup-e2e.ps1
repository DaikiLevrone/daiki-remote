# Disposable Windows Chrome integration QA; never runs on user's installed browsers.
# Uses a fresh Chrome profile and a temporary native messaging registry entry.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$PackageRoot)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if([string]$env:GITHUB_ACTIONS -cne 'true' -or
   [string]$env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
   [Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT){
 throw 'chrome_e2e_requires_disposable_github_hosted_windows'
}
$package=(Resolve-Path -LiteralPath $PackageRoot -ErrorAction Stop).Path
$exe=Join-Path $package 'DaikiChromeBridge.exe'
$extension=Join-Path $package 'chrome-extension'
if(-not(Test-Path -LiteralPath $exe -PathType Leaf) -or
   -not(Test-Path -LiteralPath (Join-Path $extension 'manifest.json') -PathType Leaf)){
 throw 'missing_reviewed_chrome_source_build_artifact'
}
# Branded Chrome 137+ ignores --load-extension; use the isolated Chrome for Testing
# installed by this QA job rather than the Windows runner's normal Chrome.
$browser=[string]$env:DAIKI_QA_CHROME_FOR_TESTING
if([string]::IsNullOrWhiteSpace($browser) -or -not(Test-Path -LiteralPath $browser -PathType Leaf)){
 throw 'chrome_for_testing_not_installed_on_disposable_runner'
}
$node=@(& node --version 2>&1) -join ''
if($LASTEXITCODE -ne 0){throw 'node_js_missing_from_hosted_runner'}
if($node -notmatch '^v(2[2-9]|[3-9][0-9])\.'){throw ('Node 22+ required for native WebSocket CDP: '+$node)}
$extensionId='gbdnoekimjdmicfhajmbdinffmanmmfn'
$alias='qa_chrome_'+[guid]::NewGuid().ToString('N').Substring(0,12)
$temp=Join-Path $env:RUNNER_TEMP ('daiki-chrome-qa-'+[guid]::NewGuid().ToString('N'))
$profile=Join-Path $temp 'profile'
$nativeDirectory=Join-Path $temp 'native'
$manifestFile=Join-Path $nativeDirectory 'dev.daiki.remote_chrome.json'
$tokenFile=Join-Path $nativeDirectory 'bridge.token'
$registry='HKCU:\Software\Google\Chrome\NativeMessagingHosts\dev.daiki.remote_chrome'
$service=Get-Service -Name DaikiRemoteMCP -ErrorAction SilentlyContinue
$serviceBefore=if($service){[string]$service.Status}else{'not_installed'}
if(Test-Path -LiteralPath $registry){throw 'existing_native_chrome_host_must_not_be_modified'}
if(Test-Path -LiteralPath $temp){throw 'qa_temp_folder_collision'}
$chromeProcess=$null
$registryCreated=$false
$oldToken=$env:DAIKI_BRIDGE_TOKEN_FILE
try{
 New-Item -Path $nativeDirectory,$profile -ItemType Directory -ErrorAction Stop|Out-Null
 $randomBytes=New-Object byte[] 32
 $rng=[Security.Cryptography.RandomNumberGenerator]::Create()
 try{$rng.GetBytes($randomBytes)}finally{$rng.Dispose()}
 $token=([BitConverter]::ToString($randomBytes)).Replace('-','').ToLowerInvariant()
 [Array]::Clear($randomBytes,0,$randomBytes.Length)
 [IO.File]::WriteAllText($tokenFile,$token,[Text.Encoding]::ASCII)
 $env:DAIKI_BRIDGE_TOKEN_FILE=$tokenFile
 $manifest=[ordered]@{
  name='dev.daiki.remote_chrome'
  description='Daiki Remote 1 isolated browser integration QA'
  path=$exe
  type='stdio'
  allowed_origins=@('chrome-extension://'+$extensionId+'/')
 }
 [IO.File]::WriteAllText($manifestFile,($manifest|ConvertTo-Json -Depth 3),[Text.UTF8Encoding]::new($false))
 New-Item -Path $registry -Force -ErrorAction Stop|Out-Null
 $registryCreated=$true
 Set-Item -LiteralPath $registry -Value $manifestFile -ErrorAction Stop
 $args=@(
  ('--user-data-dir="'+$profile+'"'),
  '--remote-debugging-port=0',
  '--remote-debugging-address=127.0.0.1',
  '--headless=new',
  '--disable-background-networking',
  '--disable-sync',
  '--no-first-run',
  '--no-default-browser-check',
  ('--disable-extensions-except="'+$extension+'"'),
  ('--load-extension="'+$extension+'"'),
  'about:blank'
 )
 $chromeProcess=Start-Process -FilePath $browser -ArgumentList $args -PassThru -ErrorAction Stop
 $script=Join-Path $PSScriptRoot 'qa-chrome-popup-e2e.mjs'
 & node $script $profile $exe $alias $extensionId
 if($LASTEXITCODE -ne 0){throw 'chrome_popup_native_integration_qa_failed'}
 Write-Output 'QA_REAL_CHROME_EXTENSION_AND_NATIVE_HOST_PASS'
}finally{
 if($chromeProcess){
  $processId=[int]$chromeProcess.Id
  & (Join-Path $env:SystemRoot 'System32\taskkill.exe') /PID $processId /T /F 2>$null |Out-Null
 }
 $testHosts=@(Get-CimInstance Win32_Process -Filter "Name='DaikiChromeBridge.exe'" -ErrorAction SilentlyContinue|
  Where-Object{$_.CommandLine -and $_.CommandLine.Contains($exe)})
 foreach($hostProcess in $testHosts){
  Stop-Process -Id $hostProcess.ProcessId -Force -ErrorAction SilentlyContinue
 }
 if($registryCreated -and (Test-Path -LiteralPath $registry)){
  $current=[string](Get-Item -LiteralPath $registry -ErrorAction Stop).GetValue('')
  if($current -cne $manifestFile){throw 'qa_registry_was_changed_by_external_process'}
  Remove-Item -LiteralPath $registry -Force -ErrorAction Stop
 }
 $env:DAIKI_BRIDGE_TOKEN_FILE=$oldToken
 if(Test-Path -LiteralPath $temp){
  Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
 }
}
if(Test-Path -LiteralPath $registry){throw 'qa_chrome_registry_cleanup_failed'}
$after=Get-Service -Name DaikiRemoteMCP -ErrorAction SilentlyContinue
$svcAfter=if($after){[string]$after.Status}else{'not_installed'}
if($svcAfter -cne $serviceBefore){throw 'qa_modified_windows_service'}
Write-Output 'QA_CHROME_PROFILE_AND_REGISTRY_CLEANUP_PASS'
