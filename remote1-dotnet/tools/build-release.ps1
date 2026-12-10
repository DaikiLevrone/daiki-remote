# Rebuild all four unsigned Daiki Windows binaries from the checked-in source.
# Requires Windows, .NET 10 SDK and .NET Native AOT build tools.
[CmdletBinding()]
param([string]$Version='0.6.40')
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT){throw 'Windows is required for win-x64 Native AOT builds.'}
if($Version -notmatch '^\d+\.\d+\.\d+$'){throw 'Version must be x.y.z'}
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
& (Join-Path $PSScriptRoot 'check-public-source.ps1') -Root $root
$out=Join-Path $root '.artifacts\unsigned'
if(Test-Path $out){Remove-Item -LiteralPath $out -Recurse -Force}
New-Item -ItemType Directory -Path $out -Force|Out-Null
$parts=@(
 @{project='agent\DaikiRemoteAgent.csproj';name='DaikiRemoteAgent.exe'},
 @{project='readtools\DaikiReadTools.csproj';name='DaikiReadTools.exe'},
 @{project='transfer\DaikiFileTransfer.csproj';name='DaikiFileTransfer.exe'},
 @{project='screenhost\DaikiScreenHost.csproj';name='DaikiScreenHost.exe'}
)
$manifest=[ordered]@{version=$Version;platform='win-x64';source='GitHub Actions';files=@{}}
foreach($part in $parts){
 $intermediate=Join-Path $root ('.artifacts\intermediate\'+[IO.Path]::GetFileNameWithoutExtension($part.name))
 if(Test-Path $intermediate){Remove-Item -LiteralPath $intermediate -Recurse -Force}
 $project=Join-Path $root $part.project
 Write-Output ('BUILDING='+$part.name)
 & dotnet restore $project --runtime win-x64 --locked-mode --verbosity minimal
 if($LASTEXITCODE -ne 0){throw ('Locked restore failed: '+$part.name)}
 & dotnet publish $project --configuration Release --runtime win-x64 --self-contained true -p:PublishAot=true -p:Version=$Version -p:DebugType=none --no-restore --output $intermediate
 if($LASTEXITCODE -ne 0){throw ('Build failed: '+$part.name)}
 $exe=Join-Path $intermediate $part.name
 if(-not(Test-Path -LiteralPath $exe)){throw ('Output missing: '+$part.name)}
 Copy-Item -LiteralPath $exe -Destination (Join-Path $out $part.name)
 $hash=(Get-FileHash -LiteralPath (Join-Path $out $part.name) -Algorithm SHA256).Hash
 $manifest.files[$part.name]=@{sha256=$hash;size=(Get-Item (Join-Path $out $part.name)).Length}
 Write-Output ('BUILD_OK='+$part.name+';SHA256='+$hash)
}
foreach($name in @('install.ps1','auto-update.ps1','agent-bootstrap.ps1','repair-loader.ps1','uninstall.ps1')){
 $src=Join-Path (Join-Path $root 'installer') $name
 if(-not(Test-Path $src)){throw ('Missing script '+$name)}
 Copy-Item -LiteralPath $src -Destination (Join-Path $out $name)
 $hash=(Get-FileHash -LiteralPath (Join-Path $out $name) -Algorithm SHA256).Hash
 $manifest.files[$name]=@{sha256=$hash;size=(Get-Item (Join-Path $out $name)).Length}
}
$manifest|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $out 'source-build-manifest.json') -Encoding UTF8
$zip=Join-Path $root '.artifacts\daiki-remote-mcp-unsigned-win-x64.zip'
if(Test-Path $zip){Remove-Item -LiteralPath $zip -Force}
Compress-Archive -Path (Join-Path $out '*') -DestinationPath $zip -CompressionLevel Optimal
Write-Output ('DAIKI_PUBLIC_BUILD_OK;modules=4;archive='+$zip)
Write-Output 'NOTE: Outputs are UNSIGNED. Do not represent them as signed SignPath Foundation releases.'
