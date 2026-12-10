# Daiki Remote MCP - Instalacion independiente con aprobacion en navegador.
# Ejecutar en PowerShell como administrador. Solo equipos propios o autorizados.
param([switch]$VerifyOnly)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$base = if ($env:DAIKI_ENROLLMENT_SERVICE_URL) { $env:DAIKI_ENROLLMENT_SERVICE_URL.TrimEnd('/') } else { 'https://example.invalid' }
$binarySha256 = 'F539A4959CD4C3C50E27AEA6E4C263C4B3ACA9597CBBFBD5084E0DE3233CB0B4'
$tmp = Join-Path $env:TEMP ('DaikiRemoteAgent-' + [guid]::NewGuid().ToString('N') + '.exe')
$serviceName = 'DaikiRemoteMCP'
$freshInstall = $false
$complete = $false
try {
    $bundledAgent = if ($PSScriptRoot) { Join-Path $PSScriptRoot 'DaikiRemoteAgent.exe' } else { $null }
    if ($bundledAgent -and (Test-Path -LiteralPath $bundledAgent)) {
        Copy-Item -LiteralPath $bundledAgent -Destination $tmp -Force
    } else {
        Invoke-WebRequest -Uri 'https://daiki-remote-mcp-installer.vercel.app/DaikiRemoteAgent.exe' -OutFile $tmp -TimeoutSec 120 -UseBasicParsing
    }
    if ((Get-FileHash -LiteralPath $tmp -Algorithm SHA256).Hash -ne $binarySha256) {
        throw 'La firma SHA-256 no coincide. Se cancelo la instalacion.'
    }
    if ($VerifyOnly) { Write-Output 'DAIKI_INSTALLER_BINARY_OK'; return }

    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Ejecuta PowerShell como administrador.'
    }
    if (![Environment]::Is64BitOperatingSystem) { throw 'Solo se admite Windows x64.' }
    if (Get-Service -Name $serviceName -ErrorAction SilentlyContinue) {
        Write-Output 'DaikiRemoteMCP ya esta instalado en esta PC. No se altero su configuracion ni su identidad.'
        return
    }

    $freshInstall = $true
    $dataDir = Join-Path $env:ProgramData 'DaikiRemoteMCP'
    $appDir = Join-Path $env:ProgramFiles 'DaikiRemoteMCP'
    New-Item -ItemType Directory -Path $dataDir,$appDir -Force | Out-Null
    & icacls.exe $dataDir /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'No se pudieron proteger los archivos de la cuenta del agente.' }

    $exe = Join-Path $appDir 'DaikiRemoteAgent.exe'
    Copy-Item -LiteralPath $tmp -Destination $exe -Force
    $workDir = Join-Path $dataDir 'work'
    New-Item -ItemType Directory -Path $workDir,(Join-Path $workDir 'jobs') -Force | Out-Null
    $pcName = ($env:COMPUTERNAME.ToLowerInvariant() -replace '[^a-z0-9-]','-')
    if ($pcName.Length -gt 40) { $pcName = $pcName.Substring(0,40) }
    $deviceId = $pcName + '-' + ([guid]::NewGuid().ToString('N')).Substring(0,8)
    $configPath = Join-Path $dataDir 'agent.json'
    $config = @{
        Server = $base
        DeviceId = $deviceId
        AllowedRoots = @($workDir)
        FileAccessMode = 'workdir_only'
        AllowedExecutables = @('DaikiReadTools.exe','DaikiFileTransfer.exe','cmd.exe','powershell.exe')
        JobRoot = (Join-Path $workDir 'jobs')
    }
    $config | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $configPath -Encoding UTF8

    $provisionOutput = @(& $exe --provision-machine)
    if ($LASTEXITCODE -ne 0) { throw 'El agente no pudo generar su identidad local.' }
    $tokenLine = $provisionOutput | Where-Object { $_ -match '^TOKEN_SHA256=[0-9A-Fa-f]{64}$' } | Select-Object -First 1
    if (!$tokenLine) { throw 'No se recibio una huella de identidad valida del agente.' }
    $tokenHash = ($tokenLine -split '=',2)[1].ToLowerInvariant()

    $reqBody = @{
        device_id = $deviceId
        name = $env:COMPUTERNAME
        token_sha256 = $tokenHash
    } | ConvertTo-Json -Compress
    $registration = Invoke-RestMethod -Uri "$base/api/enrollment/start" -Method POST -ContentType 'application/json' -Body $reqBody -TimeoutSec 25
    $approvalUri = [Uri]$registration.approval_url
    if ($approvalUri.Scheme -ne 'https' -or $approvalUri.Host -ne ([Uri]$base).Host) {
        throw 'La URL de aprobacion no pertenece al servidor esperado.'
    }
    Write-Output ('Tu PC: ' + $env:COMPUTERNAME)
    Write-Output 'Abriendo la pagina de Daiki Remote MCP en el navegador predeterminado...'
    Write-Output ('Si no se abre, visita: ' + $approvalUri.AbsoluteUri)
    Start-Process -FilePath $approvalUri.AbsoluteUri
    Write-Output 'Introduce tu contrasena de vinculacion en la pagina. No tienes que copiar ni enviarme el token.'

    $deadline = (Get-Date).AddMinutes(19)
    $approved = $false
    $pollCycle = 0
    do {
        Start-Sleep -Seconds 4
        $poll = "$base/api/enrollment/status?ticket=$([Uri]::EscapeDataString($registration.ticket))&poll_key=$([Uri]::EscapeDataString($registration.poll_key))"
        $status = Invoke-RestMethod -Uri $poll -TimeoutSec 20
        if ($status.status -eq 'rejected') { throw 'El propietario rechazo la vinculacion de esta PC.' }
        if ($status.status -eq 'approved') { $approved = $true; break }
        $pollCycle++
        if (($pollCycle % 5) -eq 0) {
            try {
                $null = Invoke-WebRequest -Uri $approvalUri.AbsoluteUri -UseBasicParsing -TimeoutSec 12
            } catch {
                $code = if ($_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 0 }
                if ($code -eq 429) { throw 'Se agotaron los cinco intentos de contrasena. El registro se cancelo sin habilitar el equipo. Ejecuta el instalador de nuevo para solicitar otra autorizacion.' }
                if ($code -eq 410) { throw 'El enlace de vinculacion caduco. Ejecuta el instalador otra vez para crear una solicitud nueva.' }
            }
        }
    } while ((Get-Date) -lt $deadline)
    if (!$approved) {
        throw 'No se recibio la aprobacion a tiempo. El servicio NO se ha creado ni iniciado. Repite la instalacion.'
    }

    # Both signed-by-hash components must be present before service registration.
    # This closes the window where a newly enrolled PC accepts MCP jobs without the helper.
    $helperSource = Join-Path $PSScriptRoot 'DaikiReadTools.exe'
    $helperDest = Join-Path $appDir 'DaikiReadTools.exe'
    $helperSha256 = '2AB55D0EBE980AF5F0DD81D03F1B2902B3B82A446ACF589F6DEB26DEEB9FA76B'
    if (!(Test-Path -LiteralPath $helperSource -PathType Leaf)) { throw 'Falta DaikiReadTools.exe en el paquete de instalacion.' }
    if ((Get-FileHash -LiteralPath $helperSource -Algorithm SHA256).Hash -ne $helperSha256) { throw 'DaikiReadTools.exe no coincide con SHA-256.' }
    Copy-Item -LiteralPath $helperSource -Destination $helperDest -Force
    if ((Get-FileHash -LiteralPath $helperDest -Algorithm SHA256).Hash -ne $helperSha256) { throw 'DaikiReadTools.exe no se copio correctamente.' }
    $helperTest = & $helperDest --operation get_agent_version --json '{}'
    if ($LASTEXITCODE -ne 0 -or [string]$helperTest -notmatch 'DaikiReadTools') { throw 'DaikiReadTools.exe no responde a la autoprueba.' }

    # The transfer client runs only when explicitly requested. Ship it globally.
    $transferSource=Join-Path $PSScriptRoot 'DaikiFileTransfer.exe'
    $transferDest=Join-Path $appDir 'DaikiFileTransfer.exe'
    $transferHash='CEB35ABC246CA822E04681F8F2D3C8CCA3F2CD68736CAE904D148C399858A497'
    if(!(Test-Path -LiteralPath $transferSource -PathType Leaf)){throw 'Falta DaikiFileTransfer.exe'}
    if((Get-FileHash -LiteralPath $transferSource -Algorithm SHA256).Hash -ne $transferHash){throw 'DaikiFileTransfer hash no valido'}
    Copy-Item -LiteralPath $transferSource -Destination $transferDest -Force
    if((Get-FileHash -LiteralPath $transferDest -Algorithm SHA256).Hash -ne $transferHash){throw 'DaikiFileTransfer copia invalida'}
    $transferQA=@(& $transferDest selftest 2>&1)
    if($LASTEXITCODE -ne 0 -or ($transferQA -join ' ') -notmatch 'DAIKI_TRANSFER_QA_OK'){throw 'DaikiFileTransfer autoprueba invalida'}

    # Only an owner-approved device receives full local volume access.
    # Volumes are detected by the .NET agent at request time; no drive letters are persisted.
    $config.FileAccessMode = 'all_local_volumes'
    $config | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $configPath -Encoding UTF8
    $serviceBinary = '"' + $exe + '" --service "' + $configPath + '"'
    New-Service -Name $serviceName -BinaryPathName $serviceBinary -DisplayName 'Daiki Remote MCP' -StartupType Automatic | Out-Null
    # Recuperacion de fallos inesperados: tres intentos, no reinicio forzado ante una detencion administrativa.
    & sc.exe failure $serviceName reset= 86400 actions= restart/5000/restart/15000/restart/60000 | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Windows no pudo configurar la recuperacion de fallos del servicio.' }

    # Refuerzo solicitado: tarea de Windows ejecutada como SYSTEM al inicio del equipo.
    $taskName = 'DaikiRemoteMCP - Startup'
    $taskAction = New-ScheduledTaskAction -Execute "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -Argument '-NoProfile -NonInteractive -WindowStyle Hidden -Command "Start-Service -Name DaikiRemoteMCP -ErrorAction SilentlyContinue"'
    $taskTrigger = New-ScheduledTaskTrigger -AtStartup
    $taskPrincipal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    Register-ScheduledTask -TaskName $taskName -Action $taskAction -Trigger $taskTrigger -Principal $taskPrincipal -Description 'Inicia Daiki Remote MCP al encender Windows' -Force | Out-Null
    if (-not (Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue)) { throw 'No se pudo verificar la tarea de inicio del servicio.' }
    Start-Service -Name $serviceName
    $state = (Get-Service -Name $serviceName).Status
    if ($state -ne 'Running') { throw 'El servicio se creo pero todavia no esta ejecutandose.' }
    $complete = $true
    Write-Output ('DAIKI_REMOTE_MCP_READY DeviceId=' + $deviceId)
    Write-Output ('Servicio: ' + $state + ' | Inicio: Automatic | Tarea: ' + $taskName)
    Write-Output 'En ChatGPT pide a Daiki Remote MCP: list_devices para comprobar la conexion.'
}
finally {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    if ($freshInstall -and -not $complete) {
        $existing = Get-Service -Name $serviceName -ErrorAction SilentlyContinue
        if ($existing) {
            Stop-Service -Name $serviceName -Force -ErrorAction SilentlyContinue
            & sc.exe delete $serviceName | Out-Null
        }
        Unregister-ScheduledTask -TaskName 'DaikiRemoteMCP - Startup' -Confirm:$false -ErrorAction SilentlyContinue
        if ($appDir -and (Test-Path -LiteralPath $appDir)) {
            Remove-Item -LiteralPath $appDir -Recurse -Force -ErrorAction SilentlyContinue
        }
        if ($dataDir -and (Test-Path -LiteralPath $dataDir)) {
            Remove-Item -LiteralPath $dataDir -Recurse -Force -ErrorAction SilentlyContinue
        }
        Write-Output 'DAIKI_MCP_ROLLBACK: enrollment incomplete; no service or identity retained.'
    }
}