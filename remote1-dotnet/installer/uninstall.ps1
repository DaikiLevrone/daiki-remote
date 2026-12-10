# Daiki Remote MCP owner-requested uninstaller.
# Review before running. Does not disable Windows security controls.
#Requires -RunAsAdministrator
[CmdletBinding(SupportsShouldProcess=$true,ConfirmImpact='Medium')]
param([switch]$PurgeDaikiState)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$serviceName='DaikiRemoteMCP'
$taskName='DaikiRemoteMCP - AutoUpdate'
$installDir=Join-Path $env:ProgramFiles 'DaikiRemoteMCP'
$stateDir=Join-Path $env:ProgramData 'DaikiRemoteMCP'
$expectedInstall=Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'DaikiRemoteMCP'
$expectedState=Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'DaikiRemoteMCP'
if($installDir -ne $expectedInstall -or $stateDir -ne $expectedState){
 throw 'Unexpected installation directories; refusing to uninstall.'
}
$task=Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
if($task -and $PSCmdlet.ShouldProcess($taskName,'Remove scheduled auto-update task')){
 Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction Stop
 Write-Output 'UPDATE_TASK_REMOVED'
}
$svc=Get-Service -Name $serviceName -ErrorAction SilentlyContinue
if($svc){
 if($svc.Status -ne 'Stopped' -and $PSCmdlet.ShouldProcess($serviceName,'Stop Daiki MCP service')){
  Stop-Service -Name $serviceName -ErrorAction Stop
  (Get-Service -Name $serviceName).WaitForStatus('Stopped',(New-TimeSpan -Seconds 30))
  Write-Output 'SERVICE_STOPPED'
 }
 if($PSCmdlet.ShouldProcess($serviceName,'Delete Daiki MCP service registration')){
  & "$env:SystemRoot\System32\sc.exe" delete $serviceName | Write-Output
  if($LASTEXITCODE -ne 0){throw 'Windows service registration deletion failed.'}
  Write-Output 'SERVICE_REMOVED'
 }
}
if((Test-Path -LiteralPath $installDir -PathType Container) -and $PSCmdlet.ShouldProcess($installDir,'Remove Daiki application binaries')){
 Remove-Item -LiteralPath $installDir -Recurse -Force -ErrorAction Stop
 Write-Output 'APPLICATION_FILES_REMOVED'
}
if($PurgeDaikiState -and (Test-Path -LiteralPath $stateDir -PathType Container) -and $PSCmdlet.ShouldProcess($stateDir,'Permanently delete Daiki app state and local authorization tokens')){
 Remove-Item -LiteralPath $stateDir -Recurse -Force -ErrorAction Stop
 Write-Output 'DAIKI_APP_STATE_REMOVED'
}else{
 Write-Output 'DAIKI_APP_STATE_PRESERVED; pass -PurgeDaikiState for explicit purge'
}
Write-Output 'DAIKI_UNINSTALL_COMPLETE; user_documents_not_deleted=true'
