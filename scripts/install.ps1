$ErrorActionPreference = "Stop"

$exeLocal = Join-Path $PSScriptRoot "..\vigia.exe"
$exeTarget = Join-Path $PSScriptRoot "..\target\release\vigia.exe"

if (Test-Path $exeLocal) {
    $exeSrc = (Resolve-Path $exeLocal).Path
} elseif (Test-Path $exeTarget) {
    $exeSrc = (Resolve-Path $exeTarget).Path
} else {
    Write-Host "Compilando Vigía en modo release..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "Error al compilar Vigía." }
    $exeSrc = (Resolve-Path $exeTarget).Path
}

$installDir = Join-Path $env:LOCALAPPDATA "Programs\Vigia"
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

$exeDst = Join-Path $installDir "vigia.exe"
Copy-Item -Path $exeSrc -Destination $exeDst -Force

$uninstSrc = Join-Path $PSScriptRoot "uninstall.ps1"
$uninstDst = Join-Path $installDir "uninstall.ps1"
Copy-Item -Path $uninstSrc -Destination $uninstDst -Force

# Shortcut in Start Menu
$programsDir = [Environment]::GetFolderPath("Programs")
$lnkPath = Join-Path $programsDir "Vigía.lnk"
$ws = New-Object -ComObject WScript.Shell
$sc = $ws.CreateShortcut($lnkPath)
$sc.TargetPath = $exeDst
$sc.WorkingDirectory = $installDir
$sc.IconLocation = "$exeDst,0"
$sc.Description = "Vigía — Administrador de tareas y optimizador"
$sc.Save()

# Register in Settings -> Apps (HKCU Uninstall)
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Vigia"
New-Item -Path $uninstKey -Force | Out-Null
$sizeKb = [int]((Get-Item $exeDst).Length / 1KB)
Set-ItemProperty -Path $uninstKey -Name "DisplayName" -Value "Vigía"
Set-ItemProperty -Path $uninstKey -Name "DisplayIcon" -Value "$exeDst,0"
Set-ItemProperty -Path $uninstKey -Name "Publisher" -Value "Vigía"
Set-ItemProperty -Path $uninstKey -Name "DisplayVersion" -Value "0.4.0"
Set-ItemProperty -Path $uninstKey -Name "EstimatedSize" -Value $sizeKb -Type DWord
Set-ItemProperty -Path $uninstKey -Name "InstallLocation" -Value $installDir
Set-ItemProperty -Path $uninstKey -Name "UninstallString" -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$uninstDst`""

# Optional startup & background tracking prompts (interactive mode only)
if ([Environment]::UserInteractive) {
    $ansStart = Read-Host "¿Quieres que Vigía se inicie al arrancar Windows? (s/N)"
    if ($ansStart -match '^(s|S|y|Y)$') {
        $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        New-Item -Path $runKey -Force | Out-Null
        Set-ItemProperty -Path $runKey -Name "Vigia" -Value "`"$exeDst`""
        Write-Host "Inicio con Windows activado." -ForegroundColor Cyan
    }

    $ansBg = Read-Host "¿Quieres activar el seguimiento en segundo plano (histórico 1 h / 24 h)? (s/N)"
    if ($ansBg -match '^(s|S|y|Y)$') {
        $dataDir = Join-Path $env:LOCALAPPDATA "Vigia"
        New-Item -ItemType Directory -Force -Path $dataDir | Out-Null
        $cfgPath = Join-Path $dataDir "settings.json"
        if (Test-Path $cfgPath) {
            $cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json
            $cfg | Add-Member -NotePropertyName "background_tracking" -NotePropertyValue $true -Force
            $cfg | ConvertTo-Json -Depth 4 | Set-Content $cfgPath -Encoding UTF8
        } else {
            @{ background_tracking = $true } | ConvertTo-Json | Set-Content $cfgPath -Encoding UTF8
        }
        Write-Host "Seguimiento en segundo plano activado." -ForegroundColor Cyan
    }
}

Write-Host "Vigía instalado correctamente en $installDir" -ForegroundColor Green
