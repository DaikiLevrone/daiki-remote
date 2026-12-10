[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Artifacts)
$ErrorActionPreference='Stop'
$folder=(Resolve-Path -LiteralPath $Artifacts -ErrorAction Stop).ProviderPath
$files=@(Get-ChildItem -LiteralPath $folder -File -Recurse -Filter '*.exe')
if($files.Count -eq 0){throw 'No EXE artifacts found'}
$results=@()
foreach($file in $files){
 $s=Get-AuthenticodeSignature -LiteralPath $file.FullName
 $ok=$s.Status -eq 'Valid'
 $results += [pscustomobject]@{Name=$file.Name;Authenticode=[string]$s.Status;
  SHA256=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant();
  Signer=if($s.SignerCertificate){$s.SignerCertificate.Subject}else{''}}
}
$results|Format-Table -Auto
if(@($results|Where-Object Authenticode -ne 'Valid').Count -gt 0){throw 'Release verification failed: unsigned or untrusted artifact'}
Write-Output 'Release signatures are valid. Additional Smart App Control canary QA is still required.'
