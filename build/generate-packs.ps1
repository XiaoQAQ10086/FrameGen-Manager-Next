[CmdletBinding()]
param(
    [string]$OldRoot = $env:FGM_OLD_PROJECT_ROOT,
    [string]$FluxMotionRoot = $env:FGM_FLUXMOTION_ROOT,
    [string]$RepoRoot = '',
    [switch]$FrameGenOnly,
    [switch]$FluxMotionOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not $FrameGenOnly -and -not $FluxMotionOnly -and [string]::IsNullOrWhiteSpace($OldRoot)) {
    throw 'Pass -OldRoot or set FGM_OLD_PROJECT_ROOT to the legacy asset source directory.'
}
if ($FluxMotionOnly -and [string]::IsNullOrWhiteSpace($FluxMotionRoot)) {
    throw 'Pass -FluxMotionRoot or set FGM_FLUXMOTION_ROOT to the FluxMotion release directory.'
}

if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $RepoRoot = Split-Path -Parent $PSScriptRoot
}

# dlssg_for_sm86 0.4.3-bugfix2 (dlssg-release-0.4.3-bugfix2-x64.zip,
# sha256 032735c063d372d52961ca4583d449fa2f800be74d5d6373da3ee9b574bc0860),
# extracted here with the default version.dll and alternatives\ layout.
$fgRoot = Join-Path $RepoRoot 'build\vendor\dlssg-0.4.3-bugfix2\extracted'
$requiredRoots = @()
if ($FluxMotionOnly) {
    $requiredRoots += @($FluxMotionRoot)
} elseif ($FrameGenOnly) {
    $requiredRoots += @($fgRoot)
} else {
    $dlss5Root = Join-Path $OldRoot 'apps\electron\bundled-dlss5'
    $gitcRoot = Join-Path $RepoRoot 'build\vendor\gitc-2.0.0\extracted'
    $requiredRoots += @($fgRoot, $dlss5Root, $gitcRoot)
    if (-not [string]::IsNullOrWhiteSpace($FluxMotionRoot)) {
        $requiredRoots += @($FluxMotionRoot)
    }
}

foreach ($path in $requiredRoots) {
    if (-not (Test-Path -LiteralPath $path -PathType Container)) {
        throw "Asset root not found: $path"
    }
}

$manifestRoot = Join-Path $RepoRoot 'packs'
$payloadRoot = Join-Path $RepoRoot 'assets\packs'
New-Item -ItemType Directory -Path $manifestRoot -Force | Out-Null
New-Item -ItemType Directory -Path $payloadRoot -Force | Out-Null

function ConvertTo-PackPath {
    param([string]$Path)
    return $Path.Replace('\', '/')
}

function New-PackWorkspace {
    param([string]$Id)

    $manifestDir = Join-Path $manifestRoot $Id
    $payloadDir = Join-Path $payloadRoot $Id

    if (Test-Path -LiteralPath $manifestDir) {
        Remove-Item -LiteralPath $manifestDir -Recurse -Force
    }

    if (Test-Path -LiteralPath $payloadDir) {
        Remove-Item -LiteralPath $payloadDir -Recurse -Force
    }

    New-Item -ItemType Directory -Path $manifestDir -Force | Out-Null
    New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null

    return [pscustomobject]@{
        ManifestDir = $manifestDir
        PayloadDir = $payloadDir
    }
}

function Get-FileFingerprint {
    param([string]$Path)

    $hash = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    $size = (Get-Item -LiteralPath $Path).Length
    return [pscustomobject]@{
        Sha256 = $hash
        Size = [long]$size
    }
}

function Copy-PayloadOnly {
    param(
        [string]$SourceRoot,
        [string]$SourceRelative,
        [string]$PayloadDir
    )

    $sourcePath = Join-Path $SourceRoot $SourceRelative.Replace('/', '\')
    if (-not (Test-Path -LiteralPath $sourcePath -PathType Leaf)) {
        throw "Missing asset: $sourcePath"
    }

    $payloadPath = Join-Path $PayloadDir $SourceRelative.Replace('/', '\')
    $parent = Split-Path -Parent $payloadPath
    if ($parent) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }

    Copy-Item -LiteralPath $sourcePath -Destination $payloadPath -Force
    return Get-FileFingerprint -Path $payloadPath
}

function Copy-PackFile {
    param(
        [string]$SourceRoot,
        [string]$SourceRelative,
        [string]$TargetRelative,
        [string]$Role,
        [string]$PayloadDir,
        [System.Collections.Generic.List[object]]$Files,
        [bool]$ProxySlot = $false,
        [bool]$Required = $true
    )

    $fingerprint = Copy-PayloadOnly -SourceRoot $SourceRoot -SourceRelative $SourceRelative -PayloadDir $PayloadDir
    $Files.Add([ordered]@{
        source = ConvertTo-PackPath $SourceRelative
        target = ConvertTo-PackPath $TargetRelative
        role = $Role
        required = $Required
        proxySlot = $ProxySlot
        sha256 = $fingerprint.Sha256
        size = $fingerprint.Size
    })
}

function Add-PackTree {
    param(
        [string]$SourceRoot,
        [string]$SourceRelativeRoot,
        [scriptblock]$TargetResolver,
        [scriptblock]$RoleResolver,
        [string]$PayloadDir,
        [System.Collections.Generic.List[object]]$Files
    )

    $absoluteRoot = Join-Path $SourceRoot $SourceRelativeRoot.Replace('/', '\')
    if (-not (Test-Path -LiteralPath $absoluteRoot -PathType Container)) {
        throw "Asset tree not found: $absoluteRoot"
    }

    $rootFull = [IO.Path]::GetFullPath($absoluteRoot).TrimEnd('\')
    $rootPrefix = $rootFull + '\'
    $treeFiles = Get-ChildItem -LiteralPath $absoluteRoot -Recurse -File | Sort-Object FullName

    foreach ($file in $treeFiles) {
        $full = [IO.Path]::GetFullPath($file.FullName)
        if (-not $full.StartsWith($rootPrefix, [StringComparison]::OrdinalIgnoreCase)) {
            throw "Unexpected file outside asset tree: $full"
        }

        $relativeWithin = $full.Substring($rootPrefix.Length).Replace('\', '/')
        $sourceRelative = (ConvertTo-PackPath $SourceRelativeRoot).TrimEnd('/') + '/' + $relativeWithin
        $targetRelative = & $TargetResolver $sourceRelative
        $role = & $RoleResolver $sourceRelative

        Copy-PackFile `
            -SourceRoot $SourceRoot `
            -SourceRelative $sourceRelative `
            -TargetRelative $targetRelative `
            -Role $role `
            -PayloadDir $PayloadDir `
            -Files $Files
    }
}

function New-IniBlock {
    param(
        [string]$SourceRoot,
        [string]$TemplateSourceRelative,
        [string]$TargetRelative,
        [string]$PayloadDir,
        [object[]]$StockValues
    )

    $fingerprint = Copy-PayloadOnly -SourceRoot $SourceRoot -SourceRelative $TemplateSourceRelative -PayloadDir $PayloadDir

    $stock = @()
    foreach ($item in $StockValues) {
        $stock += [ordered]@{
            section = $item.Section
            key = $item.Key
            value = $item.Value
        }
    }

    return [ordered]@{
        target = ConvertTo-PackPath $TargetRelative
        template = ConvertTo-PackPath $TemplateSourceRelative
        mode = 'merge'
        templateSha256 = $fingerprint.Sha256
        templateSize = $fingerprint.Size
        stockValues = $stock
    }
}

function Write-PackManifest {
    param(
        [string]$Id,
        [string]$Version,
        [string]$DisplayName,
        [string[]]$GpuRoutes,
        [System.Collections.Generic.List[object]]$Files,
        [string[]]$OwnedDirectories = @(),
        [object]$Ini,
        [object[]]$Steps,
        [string]$ManifestDir,
        [string]$PayloadDir
    )

    $pack = [ordered]@{
        schemaVersion = 1
        id = $Id
        version = $Version
        displayName = $DisplayName
        minAppVersion = '2.0.0'
        gpuRoutes = @($GpuRoutes)
        files = @($Files)
        steps = @($Steps)
        trust = 'bundled'
    }

    if ($null -ne $OwnedDirectories -and $OwnedDirectories.Count -gt 0) {
        $pack['ownedDirectories'] = @($OwnedDirectories)
    }

    if ($null -ne $Ini) {
        $pack['ini'] = $Ini
    }

    $json = ($pack | ConvertTo-Json -Depth 20).Replace("`r`n", "`n")
    $manifestPath = Join-Path $ManifestDir 'pack.json'
    [IO.File]::WriteAllText($manifestPath, $json, [Text.UTF8Encoding]::new($false))
    Copy-Item -LiteralPath $manifestPath -Destination (Join-Path $PayloadDir 'pack.json') -Force

    $totalBytes = 0
    foreach ($file in $Files) {
        $totalBytes += [long]$file['size']
    }

    Write-Host ("  {0} {1}: {2} files, {3:N1} MB" -f $Id, $Version, $Files.Count, ($totalBytes / 1MB))
}

function Build-FluxMotionPack {
    param([string]$SourceRoot)

    $manifestPath = Join-Path $SourceRoot 'manifest.json'
    $version = '0.1.1-preview'
    if (Test-Path -LiteralPath $manifestPath -PathType Leaf) {
        $upstream = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if (-not [string]::IsNullOrWhiteSpace($upstream.version)) {
            $version = [string]$upstream.version
        }
    }

    Write-Host "Generating Smooth Motion (FluxMotion $version) pack..." -ForegroundColor Cyan
    $workspace = New-PackWorkspace -Id 'smooth-motion.fluxmotion'
    $files = [System.Collections.Generic.List[object]]::new()

    $fluxProxies = [ordered]@{
        'version.dll'            = 'version.dll'
        'winmm.dll'              = 'alternatives/winmm.dll'
        'dxgi.dll'               = 'alternatives/dxgi.dll'
        'dbghelp.dll'            = 'alternatives/dbghelp.dll'
        'dinput8.dll'            = 'alternatives/dinput8.dll'
        'FluxMotion.asi'         = 'alternatives/FluxMotion.asi'
        'plugins/FluxMotion.asi' = 'alternatives/FluxMotion.asi'
    }
    foreach ($entry in $fluxProxies.GetEnumerator()) {
        Copy-PackFile `
            -SourceRoot $SourceRoot `
            -SourceRelative $entry.Value `
            -TargetRelative $entry.Key `
            -Role 'proxy' `
            -ProxySlot $true `
            -PayloadDir $workspace.PayloadDir `
            -Files $files
    }

    Copy-PackFile `
        -SourceRoot $SourceRoot `
        -SourceRelative 'fluxmotion/fluxmotion_core.dll' `
        -TargetRelative 'fluxmotion/fluxmotion_core.dll' `
        -Role 'runtime' `
        -PayloadDir $workspace.PayloadDir `
        -Files $files

    $fluxStock = @(
        [pscustomobject]@{ Section = 'General'; Key = 'Enabled'; Value = '1' },
        [pscustomobject]@{ Section = 'Overlay'; Key = 'Enabled'; Value = '1' },
        [pscustomobject]@{ Section = 'Overlay'; Key = 'ToggleKey'; Value = 'F10' },
        [pscustomobject]@{ Section = 'Overlay'; Key = 'PosX'; Value = '16' },
        [pscustomobject]@{ Section = 'Overlay'; Key = 'PosY'; Value = '16' },
        [pscustomobject]@{ Section = 'Overlay'; Key = 'Opacity'; Value = '215' },
        [pscustomobject]@{ Section = 'Logging'; Key = 'Level'; Value = '2' },
        [pscustomobject]@{ Section = 'Logging'; Key = 'Directory'; Value = 'fluxmotion\logs' },
        [pscustomobject]@{ Section = 'Logging'; Key = 'PeriodicStatsSeconds'; Value = '10' }
    )
    $fluxIni = New-IniBlock `
        -SourceRoot $SourceRoot `
        -TemplateSourceRelative 'fluxmotion.ini' `
        -TargetRelative 'fluxmotion.ini' `
        -PayloadDir $workspace.PayloadDir `
        -StockValues $fluxStock

    if (Test-Path -LiteralPath $manifestPath -PathType Leaf) {
        Copy-Item -LiteralPath $manifestPath -Destination (Join-Path $workspace.PayloadDir 'manifest.json') -Force
    }

    Write-PackManifest `
        -Id 'smooth-motion.fluxmotion' `
        -Version $version `
        -DisplayName "Smooth Motion (FluxMotion $version)" `
        -GpuRoutes @('Sm86', 'Sm75') `
        -OwnedDirectories @('fluxmotion') `
        -Files $files `
        -Ini $fluxIni `
        -Steps @([ordered]@{ type = 'copyFiles' }, [ordered]@{ type = 'writeIni' }) `
        -ManifestDir $workspace.ManifestDir `
        -PayloadDir $workspace.PayloadDir
}

if ($FluxMotionOnly) {
    Build-FluxMotionPack -SourceRoot $FluxMotionRoot
    Write-Host ''
    Write-Host "Pack manifests: $manifestRoot" -ForegroundColor Green
    Write-Host "Pack payloads:  $payloadRoot" -ForegroundColor Green
    Write-Host 'Validate a pack with: fgm-next pack validate assets\packs\smooth-motion.fluxmotion' -ForegroundColor Green
    return
}

$frameGenStock = @(
    [pscustomobject]@{ Section = 'General'; Key = 'Enabled'; Value = '1' },
    [pscustomobject]@{ Section = 'FrameGeneration'; Key = 'Engine'; Value = 'DLSS' },
    [pscustomobject]@{ Section = 'FrameGeneration'; Key = 'MaxGeneratedFrames'; Value = '3' },
    [pscustomobject]@{ Section = 'DLSSG'; Key = 'Optimized'; Value = '1' },
    [pscustomobject]@{ Section = 'DLSSG'; Key = 'Mode'; Value = 'Quality' },
    [pscustomobject]@{ Section = 'DLSSG'; Key = 'Preset'; Value = 'A' },
    [pscustomobject]@{ Section = 'XeSSFG'; Key = 'Mode'; Value = 'Quality' },
    [pscustomobject]@{ Section = 'XeSSFG'; Key = 'FlowResolution'; Value = 'Middle' },
    [pscustomobject]@{ Section = 'XeSSFG'; Key = 'UseHudless'; Value = 'Auto' },
    [pscustomobject]@{ Section = 'Logging'; Key = 'Level'; Value = '1' },
    [pscustomobject]@{ Section = 'Logging'; Key = 'Directory'; Value = 'dlssg_sm86\logs' },
    [pscustomobject]@{ Section = 'Runtime'; Key = 'Mode'; Value = 'Bundled' },
    [pscustomobject]@{ Section = 'SuperResolution'; Key = 'Mode'; Value = 'Off' },
    [pscustomobject]@{ Section = 'RayReconstruction'; Key = 'Mode'; Value = 'Off' }
)

Write-Host 'Generating FrameGen pack...' -ForegroundColor Cyan
$workspace = New-PackWorkspace -Id 'framegen.sm86'
$files = [System.Collections.Generic.List[object]]::new()

# 0.4.3-bugfix2 keeps the default proxy at the package root and moves the five
# alternatives under alternatives\; the deployed layout is unchanged.
$proxySources = [ordered]@{
    'version.dll' = 'version.dll'
    'winmm.dll'   = 'alternatives/winmm.dll'
    'dbghelp.dll' = 'alternatives/dbghelp.dll'
    'dinput8.dll' = 'alternatives/dinput8.dll'
    'dxgi.dll'    = 'alternatives/dxgi.dll'
    'd3d12.dll'   = 'alternatives/d3d12.dll'
}

foreach ($entry in $proxySources.GetEnumerator()) {
    Copy-PackFile `
        -SourceRoot $fgRoot `
        -SourceRelative $entry.Value `
        -TargetRelative $entry.Key `
        -Role 'proxy' `
        -ProxySlot $true `
        -PayloadDir $workspace.PayloadDir `
        -Files $files
}

Add-PackTree `
    -SourceRoot $fgRoot `
    -SourceRelativeRoot 'dlssg_sm86' `
    -TargetResolver { param($rel) $rel } `
    -RoleResolver { param($rel) if ($rel -like 'dlssg_sm86/sr/*') { 'sr' } else { 'runtime' } } `
    -PayloadDir $workspace.PayloadDir `
    -Files $files

$ini = New-IniBlock `
    -SourceRoot $fgRoot `
    -TemplateSourceRelative 'dlssg_sm86.ini' `
    -TargetRelative 'dlssg_sm86.ini' `
    -PayloadDir $workspace.PayloadDir `
    -StockValues $frameGenStock

Write-PackManifest `
    -Id 'framegen.sm86' `
    -Version '0.4.3-bugfix2' `
    -DisplayName 'FrameGen SM86 (assets 0.4.3-bugfix2, runtime 310.9.16)' `
    -GpuRoutes @('Sm86', 'Sm75', 'NotNeeded') `
    -OwnedDirectories @('dlssg_sm86') `
    -Files $files `
    -Ini $ini `
    -Steps @([ordered]@{ type = 'copyFiles' }, [ordered]@{ type = 'writeIni' }) `
    -ManifestDir $workspace.ManifestDir `
    -PayloadDir $workspace.PayloadDir

if ($FrameGenOnly) {
    Write-Host ''
    Write-Host "Pack manifests: $manifestRoot" -ForegroundColor Green
    Write-Host "Pack payloads:  $payloadRoot" -ForegroundColor Green
    Write-Host 'Validate a pack with: fgm-next pack validate <pack-dir>' -ForegroundColor Green
    return
}

if (-not [string]::IsNullOrWhiteSpace($FluxMotionRoot)) {
    Build-FluxMotionPack -SourceRoot $FluxMotionRoot
}

Write-Host 'Generating DLSS5 pack...' -ForegroundColor Cyan
$workspace = New-PackWorkspace -Id 'dlss5.reshade-gitc'
$files = [System.Collections.Generic.List[object]]::new()
foreach ($item in @(
    [pscustomobject]@{ Root = $gitcRoot; Source = 'Addons/gitc-uplift.addon64'; Target = 'gitc-uplift.addon64'; Role = 'addon' },
    [pscustomobject]@{ Root = $gitcRoot; Source = 'Addons/gitc-uplift.addon32'; Target = 'gitc-uplift.addon32'; Role = 'addon' },
    [pscustomobject]@{ Root = $gitcRoot; Source = 'Addons/gitc-uplift-helper64.exe'; Target = 'gitc-uplift-helper64.exe'; Role = 'other' },
    [pscustomobject]@{ Root = $gitcRoot; Source = 'Shaders/Uplift.fx'; Target = 'reshade-shaders/Shaders/GITC-Uplift/Uplift.fx'; Role = 'shader' },
    [pscustomobject]@{ Root = $gitcRoot; Source = 'Shaders/UpliftMask.fx'; Target = 'reshade-shaders/Shaders/GITC-Uplift/UpliftMask.fx'; Role = 'shader' },
    [pscustomobject]@{ Root = $dlss5Root; Source = 'nvngx_dlssnr.dll'; Target = 'GITC-Uplift/nvngx_dlssnr.dll'; Role = 'model' }
)) {
    Copy-PackFile `
        -SourceRoot $item.Root `
        -SourceRelative $item.Source `
        -TargetRelative $item.Target `
        -Role $item.Role `
        -PayloadDir $workspace.PayloadDir `
        -Files $files
}

Add-PackTree `
    -SourceRoot $dlss5Root `
    -SourceRelativeRoot 'effects' `
    -TargetResolver { param($rel) 'reshade-shaders/' + $rel.Substring('effects/'.Length) } `
    -RoleResolver {
        param($rel)
        if ($rel -like 'effects/Shaders/*') { 'shader' }
        elseif ($rel -like 'effects/Textures/*') { 'texture' }
        else { 'other' }
    } `
    -PayloadDir $workspace.PayloadDir `
    -Files $files

$installerRelative = 'ReShade_Setup_6.9.0_Addon.exe'
$installer = Copy-PayloadOnly `
    -SourceRoot (Join-Path $RepoRoot 'build\vendor\reshade-6.9.0') `
    -SourceRelative $installerRelative `
    -PayloadDir $workspace.PayloadDir

Write-PackManifest `
    -Id 'dlss5.reshade-gitc' `
    -Version '7.60900.20100' `
    -DisplayName 'DLSS5 ReShade 6.9.0 + GITC Uplift 2.1.0' `
    -GpuRoutes @('Sm86', 'Sm75') `
    -OwnedDirectories @('GITC-Uplift') `
    -Files $files `
    -Ini $null `
    -Steps @(
        [ordered]@{ type = 'copyFiles' },
        [ordered]@{
            type = 'runInstaller'
            arguments = [ordered]@{
                source = $installerRelative
                sha256 = $installer.Sha256
                arguments = '--headless --api {api}'
            }
        }
    ) `
    -ManifestDir $workspace.ManifestDir `
    -PayloadDir $workspace.PayloadDir

Write-Host ''
Write-Host "Pack manifests: $manifestRoot" -ForegroundColor Green
Write-Host "Pack payloads:  $payloadRoot" -ForegroundColor Green
Write-Host 'Validate a pack with: fgm-next pack validate <pack-dir>' -ForegroundColor Green
