#!/usr/bin/env pwsh
[CmdletBinding()]
param(
    [switch]$SkipPackage,
    [switch]$PerfCheck
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

function Invoke-Step {
    param([string]$Name, [scriptblock]$Action)
    Write-Host "==> $Name" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) { throw "$Name failed with exit code $LASTEXITCODE" }
}

Push-Location (Join-Path $root "rust")
try {
    Invoke-Step "cargo fmt" { cargo fmt --all -- --check }
    Invoke-Step "cargo clippy" { cargo clippy --workspace --all-targets --all-features -- -D warnings }
    Invoke-Step "cargo test" { cargo test --workspace }
}
finally { Pop-Location }

Push-Location (Join-Path $root "ui-electron")
try {
    if (-not (Test-Path "node_modules")) {
        Invoke-Step "npm ci" { npm ci --no-audit --no-fund }
    }
    Invoke-Step "npm run check" { npm run check }
    Invoke-Step "npm run build:native" { npm run build:native }
    Invoke-Step "npm test" { npm test }
    if (-not $SkipPackage) {
        Invoke-Step "npm run package" { npm run package }
    }
}
finally { Pop-Location }

function Get-PhysicalLineCount {
    param([string]$FilePath)
    $raw = Get-Content -Path $FilePath -Raw
    if (-not $raw) { return 0 }
    return ($raw -split "`r?`n").Count
}

$electronRoot = Join-Path $root "ui-electron"
$overHard = @()
Get-ChildItem -Path $electronRoot -Recurse -File -Include *.js, *.css | Where-Object {
    $_.FullName -notmatch '\\(node_modules|dist|native|data)\\' -and
    $_.FullName -notmatch '\\renderer\\l10n\.js$'
} | ForEach-Object {
    $count = Get-PhysicalLineCount $_.FullName
    $rel = $_.FullName.Replace("$root\", "")
    if ($count -gt 500) {
        $overHard += "${rel} (${count} lines)"
    } elseif ($count -gt 400) {
        Write-Host "WARN: ${rel} has ${count} lines (soft limit 400)" -ForegroundColor Yellow
    }
}
Get-ChildItem -Path (Join-Path $root "rust\crates") -Recurse -File -Filter *.rs | Where-Object {
    $_.FullName -match '\\src\\' -and
    $_.FullName -notmatch '\\(tests|target)\\' -and
    $_.Name -notmatch 'tests.*\.rs$'
} | ForEach-Object {
    $count = Get-PhysicalLineCount $_.FullName
    $rel = $_.FullName.Replace("$root\", "")
    if ($count -gt 500) {
        $overHard += "${rel} (${count} lines)"
    } elseif ($count -gt 400) {
        Write-Host "WARN: ${rel} has ${count} lines (soft limit 400)" -ForegroundColor Yellow
    }
}
if ($overHard.Count -gt 0) {
    throw "Source file(s) exceed 500-line hard limit: $($overHard -join ', ')"
}

Write-Host ""
Write-Host "File limits OK (Rust src + Electron tree)" -ForegroundColor Green
if ($PerfCheck) {
    Invoke-Step "runtime perf budget" {
        & (Join-Path $PSScriptRoot "check-perf-budget.ps1")
    }
}
Write-Host "Rust + Electron gate passed." -ForegroundColor Green
