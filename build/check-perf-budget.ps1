#!/usr/bin/env pwsh
[CmdletBinding()]
param(
    [string]$ExePath = "",
    [int]$MaxFirstRenderMs = 400,
    [int]$MaxReadyToShowMs = 600,
    [int]$MaxBootLongTaskMs = 250,
    [int]$MaxInteractionLongTaskMs = 80,
    [int]$MaxPageSwitchSyncMs = 35,
    [int]$TimeoutSeconds = 18
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $ExePath) {
    $ExePath = Join-Path $root "artifacts\portable-electron\FrameGen-Manager-Next\FrameGen-Manager-Next.exe"
}
if (-not (Test-Path $ExePath)) {
    throw "Portable executable not found at '$ExePath'. Run build\publish-electron.ps1 first or pass -ExePath."
}

$exeDir = Split-Path -Parent $ExePath
$perfLog = Join-Path $exeDir "userdata\logs\perf.log"

Get-Process -Name "FrameGen-Manager-Next" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
if (Test-Path $perfLog) {
    Remove-Item $perfLog -Force
}

$prevPerf = $env:FGM_PERF
$prevNav = $env:FGM_PERF_NAV
$env:FGM_PERF = "1"
$env:FGM_PERF_NAV = "1"

try {
    $proc = Start-Process -FilePath $ExePath -PassThru
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $done = $false
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 400
        if (Test-Path $perfLog) {
            $raw = Get-Content -Path $perfLog -Raw -ErrorAction SilentlyContinue
            if ($raw -and $raw.Contains('"perf-nav-done"')) {
                $done = $true
                break
            }
        }
    }
    if (-not $done) {
        Write-Warning "Timed out waiting for perf-nav-done after ${TimeoutSeconds}s; evaluating collected metrics."
    }
}
finally {
    Get-Process -Name "FrameGen-Manager-Next" -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 300
    $env:FGM_PERF = $prevPerf
    $env:FGM_PERF_NAV = $prevNav
}

if (-not (Test-Path $perfLog)) {
    throw "No perf.log produced at $perfLog"
}

$entries = @()
foreach ($line in (Get-Content -Path $perfLog)) {
    if ($line.Trim()) {
        $entries += ($line | ConvertFrom-Json)
    }
}

$firstRender = ($entries | Where-Object { $_.source -eq "renderer" -and $_.name -eq "first-page-rendered" } | Select-Object -First 1).at
$readyToShow = ($entries | Where-Object { $_.source -eq "main" -and $_.name -eq "ready-to-show" } | Select-Object -First 1).at
$longTasks = @($entries | Where-Object { $_.source -eq "renderer" -and $_.name -eq "longtask" })
$maxBootLongTask = 0
$maxInteractionLongTask = 0
foreach ($lt in $longTasks) {
    $dur = [double]($lt.detail.duration)
    $at = [double]($lt.at)
    if ($at -le 600) {
        if ($dur -gt $maxBootLongTask) { $maxBootLongTask = $dur }
    } else {
        if ($dur -gt $maxInteractionLongTask) { $maxInteractionLongTask = $dur }
    }
}
$switches = @($entries | Where-Object { $_.source -eq "renderer" -and $_.name -eq "page-switch-sync" })
$maxSwitch = 0
$slowestSwitch = ""
foreach ($sw in $switches) {
    $ms = [double]($sw.detail.ms)
    if ($ms -gt $maxSwitch) {
        $maxSwitch = $ms
        $slowestSwitch = [string]$sw.detail.section
    }
}
$errors = @($entries | Where-Object { $_.name -in @("renderer-error", "renderer-rejection", "page-error") })

Write-Host ""
Write-Host "=== Performance Budget Report ===" -ForegroundColor Cyan
Write-Host ("  first-page-rendered     : {0} ms (budget <= {1} ms)" -f [math]::Round([double]$firstRender, 1), $MaxFirstRenderMs)
Write-Host ("  ready-to-show           : {0} ms (budget <= {1} ms)" -f [math]::Round([double]$readyToShow, 1), $MaxReadyToShowMs)
Write-Host ("  max boot longtask       : {0} ms (budget <= {1} ms)" -f [math]::Round($maxBootLongTask, 1), $MaxBootLongTaskMs)
Write-Host ("  max interaction longtask: {0} ms (budget <= {1} ms)" -f [math]::Round($maxInteractionLongTask, 1), $MaxInteractionLongTaskMs)
Write-Host ("  max page-switch-sync    : {0} ms ({1}) across {2} switch(es) (budget <= {3} ms)" -f [math]::Round($maxSwitch, 1), $slowestSwitch, $switches.Count, $MaxPageSwitchSyncMs)
Write-Host ("  renderer/page errors    : {0} (budget == 0)" -f $errors.Count)

$failures = @()
if (-not $done) {
    $failures += "timed out before perf-nav-done after ${TimeoutSeconds}s"
}
if ($switches.Count -eq 0) {
    $failures += "no page-switch-sync samples recorded"
}
if ($null -eq $firstRender -or [double]$firstRender -gt $MaxFirstRenderMs) {
    $failures += "first-page-rendered ($firstRender ms) > $MaxFirstRenderMs ms"
}
if ($null -eq $readyToShow -or [double]$readyToShow -gt $MaxReadyToShowMs) {
    $failures += "ready-to-show ($readyToShow ms) > $MaxReadyToShowMs ms"
}
if ($maxBootLongTask -gt $MaxBootLongTaskMs) {
    $failures += "max boot longtask ($maxBootLongTask ms) > $MaxBootLongTaskMs ms"
}
if ($maxInteractionLongTask -gt $MaxInteractionLongTaskMs) {
    $failures += "max interaction longtask ($maxInteractionLongTask ms) > $MaxInteractionLongTaskMs ms"
}
if ($maxSwitch -gt $MaxPageSwitchSyncMs) {
    $failures += "max page-switch-sync ($maxSwitch ms on $slowestSwitch) > $MaxPageSwitchSyncMs ms"
}
if ($errors.Count -gt 0) {
    $failures += "renderer/page errors detected ($($errors.Count))"
}

if ($failures.Count -gt 0) {
    throw "Performance budget violated: $($failures -join '; ')"
}

Write-Host "Performance budget PASSED." -ForegroundColor Green
