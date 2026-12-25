#!/usr/bin/env pwsh
[CmdletBinding()]
param(
    [string]$InnoCompiler = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$app = Join-Path $root "ui-electron"
$portableRoot = Join-Path $root "artifacts/portable-electron"
$portable = Join-Path $portableRoot "FrameGen-Manager-Next"

if ([string]::IsNullOrWhiteSpace($InnoCompiler)) {
    $command = Get-Command iscc -ErrorAction SilentlyContinue
    if ($null -ne $command) {
        $InnoCompiler = $command.Source
    } else {
        $programFilesX86 = [Environment]::GetFolderPath("ProgramFilesX86")
        $InnoCompiler = Join-Path $programFilesX86 "Inno Setup 6/ISCC.exe"
    }
}
if (-not (Test-Path $InnoCompiler)) {
    throw "ISCC.exe not found. Pass -InnoCompiler or install Inno Setup 6."
}

Push-Location $app
try {
    if (-not (Test-Path "node_modules")) {
        & npm ci --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { throw "npm ci failed" }
    }
    & npm run package
    if ($LASTEXITCODE -ne 0) { throw "electron package failed" }
}
finally { Pop-Location }

if (Get-Process -Name "FrameGen-Manager-Next" -ErrorAction SilentlyContinue) {
    throw "FrameGen-Manager-Next.exe is running; close it before updating the portable folder."
}

$userdata = Join-Path $portable "userdata"
$userdataKeep = Join-Path $root "artifacts/.portable-userdata-keep"
$movedUserdata = $false
if (Test-Path $userdataKeep) {
    throw "Leftover $userdataKeep exists from an interrupted publish run; inspect and restore it manually before retrying."
}
if (Test-Path $userdata) {
    Move-Item -LiteralPath $userdata -Destination $userdataKeep -Force
    $movedUserdata = $true
}
try {
    if (Test-Path $portableRoot) { Remove-Item $portableRoot -Recurse -Force }
    New-Item -ItemType Directory -Path $portableRoot -Force | Out-Null
    Copy-Item (Join-Path $app "dist/FrameGen-Manager-Next") $portable -Recurse -Force
    Set-Content -LiteralPath (Join-Path $portable 'portable.flag') -Value 'FrameGen Manager-Next portable build' -Encoding ascii
} finally {
    if ($movedUserdata -and (Test-Path $userdataKeep)) {
        if (-not (Test-Path $portable)) {
            New-Item -ItemType Directory -Path $portable -Force | Out-Null
        }
        Move-Item -LiteralPath $userdataKeep -Destination $userdata -Force
    }
}

$releases = Join-Path $root "artifacts/installer-electron/releases"
if (Test-Path $releases) { Remove-Item $releases -Recurse -Force }

Write-Host "==> compiling installer" -ForegroundColor Cyan
& $InnoCompiler (Join-Path $PSScriptRoot "installer-electron.iss")
if ($LASTEXITCODE -ne 0) { throw "Inno Setup compile failed" }

$installer = Get-ChildItem $releases -Filter "*.exe" | Select-Object -First 1
if ($null -eq $installer) { throw "installer output not found in $releases" }
Write-Host ""
Write-Host "Portable folder: $portable" -ForegroundColor Green
Write-Host "Installer:       $($installer.FullName)" -ForegroundColor Green
