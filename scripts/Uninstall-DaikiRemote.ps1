#requires -RunAsAdministrator
<#
 Local, reviewable uninstaller. Preserves ProgramData, tokens and work directories.
 Running this file requires an explicit operator action on the device.
#>
[CmdletBinding(SupportsShouldProcess=$true,ConfirmImpact='High')]
param(
 [ValidateSet('Remote1','Remote2')][string]$Product='Remote2',
 [switch]$RemoveProgramBinaries
)
$ErrorActionPreference='Stop'
$service=if($Product -eq 'Remote1'){'DaikiRemoteMCP'}else{'DaikiRemote2Personal'}
$program=if($Product -eq 'Remote1'){'C:\Program Files\DaikiRemoteMCP'}else{'C:\Program Files\DaikiRemote2Personal'}
$serviceInfo=Get-Service -Name $service -ErrorAction SilentlyContinue
if($serviceInfo -and $PSCmdlet.ShouldProcess($service,'Stop service and unregister it')){
 if($serviceInfo.Status -ne 'Stopped') {
  Stop-Service -Name $service -ErrorAction Stop
  (Get-Service $service).WaitForStatus('Stopped',[TimeSpan]::FromSeconds(20))
 }
 & sc.exe delete $service | Out-Null
 if($LASTEXITCODE -ne 0){throw "Could not unregister $service"}
 Write-Output "Service $service unregistered; Windows may require a reboot to release its handle."
}
if($Product -eq 'Remote2'){
 foreach($name in @('DaikiRemote2 - Desktop Personal al iniciar sesion','DaikiRemote2 Signed AutoUpdate')){
  $task=Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
  if($task -and $PSCmdlet.ShouldProcess($name,'Remove owned scheduled task')){
   Unregister-ScheduledTask -TaskName $name -Confirm:$false
  }
 }
}
if($RemoveProgramBinaries -and (Test-Path $program) -and $PSCmdlet.ShouldProcess($program,'Remove installed binaries')){
 Remove-Item -LiteralPath $program -Recurse -Force
}
Write-Output 'Completed. ProgramData and all user files, credentials and work directories were preserved.'
