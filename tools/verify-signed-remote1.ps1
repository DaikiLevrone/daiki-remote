# Verify an approved SignPath Remote 1 signing output and generate new hashes AFTER signing.
# Does not install or run any executable.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][string]$SignedDirectory,
 [string]$ExpectedSigner='SignPath Foundation'
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $SignedDirectory -ErrorAction Stop).Path
$files=@('DaikiRemoteAgent.exe','DaikiReadTools.exe','DaikiFileTransfer.exe','DaikiScreenHost.exe','DaikiChromeBridge.exe','register-chrome-native-host.ps1')
$lines=@()
foreach($name in $files){
 $path=Join-Path $root $name
 if(-not(Test-Path -LiteralPath $path -PathType Leaf)){throw ('missing_signed_file='+$name)}
 $s=Get-AuthenticodeSignature -LiteralPath $path
 if($s.Status -ne 'Valid'){throw ('invalid_signature='+$name+' status='+$s.Status)}
 if(-not $s.SignerCertificate -or $s.SignerCertificate.Subject -notlike ('*'+$ExpectedSigner+'*')){
  throw ('unexpected_signer='+$name)
 }
 $hash=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
 $lines+=($hash+'  '+$name)
}
$previous=Join-Path $root 'SHA256SUMS-signed.txt'
if(Test-Path -LiteralPath $previous){throw 'Do not overwrite an existing signed hash manifest'}
[IO.File]::WriteAllLines($previous,$lines,[Text.Encoding]::ASCII)
[ordered]@{
 ok=$true;signed_executable_count=5;signed_registration_scripts=1;
 signature_status='Valid';signed_hashes_generated_after_signing=$true;
 signing_requires_foundation_approval=$true
}|ConvertTo-Json -Compress
