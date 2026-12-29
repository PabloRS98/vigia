﻿$ErrorActionPreference = "SilentlyContinue"

$installDir = Join-Path $env:LOCALAPPDATA "Programs\Vigia"
$programsDir = [Environment]::GetFolderPath("Programs")
$lnkPath = Join-Path $programsDir "Vigía.lnk"
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Vigia"
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$ifeoKey = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe"

if (Test-Path $ifeoKey) {
    $dbg = (Get-ItemProperty -Path $ifeoKey -Name "Debugger" -ErrorAction SilentlyContinue).Debugger
    if ($dbg -and $dbg -like "*vigia.exe*") {
        try {
            Remove-ItemProperty -Path $ifeoKey -Name "Debugger" -ErrorAction Stop
            Write-Host "Reemplazo del Administrador de tareas restaurado." -ForegroundColor Green
        } catch {
            Write-Error "El reemplazo del Administrador de tareas (taskmgr.exe) sigue activo y se necesitan permisos de administrador para restaurarlo. Desactívalo desde Vigía -> Ajustes o ejecuta este script como administrador."
            exit 1
        }
    }
}

Remove-ItemProperty -Path $runKey -Name "Vigia" -ErrorAction SilentlyContinue
Remove-Item -Path $lnkPath -Force -ErrorAction SilentlyContinue
Remove-Item -Path $uninstKey -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -Path $installDir -Recurse -Force -ErrorAction SilentlyContinue

Write-Host "Vigía desinstalado." -ForegroundColor Green
