<#
.SYNOPSIS
    Builds and packages the unpackaged WinUI 3 native Brulion desktop shell for Windows.

.DESCRIPTION
    Builds blood/native-shells/windows-winui3/Brulion.WinUI.csproj as a self-contained,
    unpackaged WinUI 3 executable (no MSIX signing certificate required), stages both
    brulion_blood.dll and brulion_platform_ffi.dll beside Brulion.WinUI.exe, verifies all
    required artifacts are present and non-empty, and packs
    brulion-native-<version>-windows-<arch>.zip.

.PARAMETER Version
    Package SemVer (for example, 0.55.0). Defaults to <Version> in Brulion.WinUI.csproj.

.PARAMETER Platform
    Target architecture: x64 (default, produces windows-x86_64.zip) or ARM64 (windows-arm64.zip).

.PARAMETER Configuration
    MSBuild configuration (default: Release).

.PARAMETER BloodDll
    Path to prebuilt brulion_blood.dll. Falls back to $env:BRULION_BLOOD_LIB, or builds
    brulion_cabi via `blood build` if `blood` is on PATH.

.PARAMETER RustFfiDll
    Path to prebuilt brulion_platform_ffi.dll. Falls back to $env:BRULION_RUST_FFI_LIB, or builds
    brulion-platform-ffi via `cargo build --release` if `cargo` is on PATH.

.PARAMETER OutDir
    Destination directory for the final zip archive (default: <repo>/dist-native-windows).
#>
[CmdletBinding()]
param(
    [string]$Version = '',
    [ValidateSet('x64', 'ARM64')]
    [string]$Platform = 'x64',
    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Release',
    [string]$BloodDll = '',
    [string]$RustFfiDll = '',
    [string]$OutDir = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.IO.Compression.FileSystem

function Assert-NonEmptyFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Label
    )
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Missing required $Label at '$Path'."
    }
    $len = (Get-Item -LiteralPath $Path).Length
    if ($len -le 0) {
        throw "Required $Label at '$Path' is empty (0 bytes)."
    }
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$projectDir = Join-Path $repoRoot 'blood\native-shells\windows-winui3'
$csprojPath = Join-Path $projectDir 'Brulion.WinUI.csproj'
Assert-NonEmptyFile -Path $csprojPath -Label 'WinUI 3 project file'

if ([string]::IsNullOrWhiteSpace($Version)) {
    [xml]$csprojXml = Get-Content -LiteralPath $csprojPath -Raw
    $verNode = $csprojXml.SelectSingleNode('//*[local-name()="PropertyGroup"]/*[local-name()="Version"]')
    if (-not $verNode -or [string]::IsNullOrWhiteSpace($verNode.InnerText)) {
        throw "Could not determine <Version> from '$csprojPath'; pass -Version explicitly."
    }
    $Version = $verNode.InnerText
}
$Version = $Version.Trim().TrimStart('v')
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$') {
    throw "Invalid SemVer version '$Version'."
}

if ($Platform -eq 'x64') {
    $rid = 'win-x64'
    $zipArch = 'x86_64'
    $rustTarget = 'x86_64-pc-windows-msvc'
} else {
    $rid = 'win-arm64'
    $zipArch = 'arm64'
    $rustTarget = 'aarch64-pc-windows-msvc'
}

if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $repoRoot 'dist-native-windows'
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("brulion-native-win-pack-" + [Guid]::NewGuid().ToString('N'))
$stageDir = Join-Path $tempRoot 'stage'
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

try {
    # 1. Resolve or build brulion_blood.dll
    $resolvedBloodDll = ''
    if (-not [string]::IsNullOrWhiteSpace($BloodDll)) {
        $resolvedBloodDll = $BloodDll.Trim()
    } elseif (-not [string]::IsNullOrWhiteSpace($env:BRULION_BLOOD_LIB)) {
        $resolvedBloodDll = $env:BRULION_BLOOD_LIB.Trim()
    } else {
        $bloodCmd = Get-Command blood -ErrorAction SilentlyContinue
        if (-not $bloodCmd) {
            throw "brulion_blood.dll not provided (-BloodDll / BRULION_BLOOD_LIB) and 'blood' was not found on PATH."
        }
        $bloodOutDir = Join-Path $tempRoot 'blood'
        New-Item -ItemType Directory -Force -Path $bloodOutDir | Out-Null
        $resolvedBloodDll = Join-Path $bloodOutDir 'brulion_blood.dll'
        Write-Host "Building brulion_blood.dll via blood..."
        Push-Location (Join-Path $repoRoot 'blood')
        try {
            & $bloodCmd.Source pkg fetch
            if ($LASTEXITCODE -ne 0) { throw "blood pkg fetch failed with exit code $LASTEXITCODE." }
            & $bloodCmd.Source build brulion_cabi --emit cdylib --opt=2 -o $resolvedBloodDll
            if ($LASTEXITCODE -ne 0) { throw "blood build brulion_cabi failed with exit code $LASTEXITCODE." }
        } finally {
            Pop-Location
        }
    }
    Assert-NonEmptyFile -Path $resolvedBloodDll -Label 'brulion_blood.dll'
    $resolvedBloodDll = (Resolve-Path -LiteralPath $resolvedBloodDll).Path

    # 2. Resolve or build brulion_platform_ffi.dll
    $resolvedRustDll = ''
    if (-not [string]::IsNullOrWhiteSpace($RustFfiDll)) {
        $resolvedRustDll = $RustFfiDll.Trim()
    } elseif (-not [string]::IsNullOrWhiteSpace($env:BRULION_RUST_FFI_LIB)) {
        $resolvedRustDll = $env:BRULION_RUST_FFI_LIB.Trim()
    } else {
        $cargoCmd = Get-Command cargo -ErrorAction SilentlyContinue
        if (-not $cargoCmd) {
            throw "brulion_platform_ffi.dll not provided (-RustFfiDll / BRULION_RUST_FFI_LIB) and 'cargo' was not found on PATH."
        }
        $rustManifest = Join-Path $repoRoot 'rust\Cargo.toml'
        $cargoTargetDir = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
            $env:CARGO_TARGET_DIR.Trim()
        } else {
            Join-Path $repoRoot 'rust\target'
        }
        Write-Host "Building brulion_platform_ffi.dll via cargo ($rustTarget)..."
        & $cargoCmd.Source build --release --locked --manifest-path $rustManifest -p brulion-platform-ffi --target $rustTarget --target-dir $cargoTargetDir
        if ($LASTEXITCODE -ne 0) { throw "cargo build brulion-platform-ffi failed with exit code $LASTEXITCODE." }
        $resolvedRustDll = Join-Path $cargoTargetDir "$rustTarget\release\brulion_platform_ffi.dll"
    }
    Assert-NonEmptyFile -Path $resolvedRustDll -Label 'brulion_platform_ffi.dll'
    $resolvedRustDll = (Resolve-Path -LiteralPath $resolvedRustDll).Path

    # 3. Build unpackaged WinUI 3 executable
    # Microsoft.WindowsAppSDK MrtCore.PriGen.targets loads ExpandPriContent from Visual Studio's
    # MSBuildExtensionsPath, which is absent under `dotnet build` SDK folders.
    $msbuildExe = ''
    $msbuildCmd = Get-Command msbuild -ErrorAction SilentlyContinue
    if ($msbuildCmd) {
        $msbuildExe = $msbuildCmd.Source
    } else {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
            $foundMsbuild = (& $vswhere -latest -requires Microsoft.Component.MSBuild -find 'MSBuild\**\Bin\MSBuild.exe' | Select-Object -First 1)
            if ($foundMsbuild -and (Test-Path -LiteralPath $foundMsbuild -PathType Leaf)) {
                $msbuildExe = $foundMsbuild
            }
        }
    }

    Write-Host "Building Brulion.WinUI.csproj ($Configuration, $Platform, $rid, Version=$Version)..."
    if ($msbuildExe) {
        Write-Host "Using MSBuild: $msbuildExe"
        & $msbuildExe $csprojPath `
            /t:Build `
            /restore `
            "/p:Configuration=$Configuration" `
            "/p:Platform=$Platform" `
            "/p:RuntimeIdentifier=$rid" `
            "/p:Version=$Version" `
            /nologo `
            /v:minimal
        if ($LASTEXITCODE -ne 0) {
            throw "MSBuild Brulion.WinUI.csproj failed with exit code $LASTEXITCODE."
        }
    } else {
        Write-Host "MSBuild.exe not found; falling back to dotnet build..."
        & dotnet build $csprojPath `
            -c $Configuration `
            "-p:Platform=$Platform" `
            "-p:Version=$Version" `
            -r $rid `
            --nologo
        if ($LASTEXITCODE -ne 0) {
            throw "dotnet build Brulion.WinUI.csproj failed with exit code $LASTEXITCODE."
        }
    }

    # Locate built Brulion.WinUI.exe
    $expectedExe = Join-Path $projectDir "bin\$Platform\$Configuration\net10.0-windows10.0.19041.0\$rid\Brulion.WinUI.exe"
    if (Test-Path -LiteralPath $expectedExe -PathType Leaf) {
        $exePath = $expectedExe
    } else {
        $foundExe = Get-ChildItem -Path (Join-Path $projectDir 'bin') -Recurse -Filter 'Brulion.WinUI.exe' |
            Where-Object { $_.FullName -like "*\$Configuration\*\$rid\*" } |
            Select-Object -First 1
        if (-not $foundExe) {
            throw "Could not locate built Brulion.WinUI.exe under '$(Join-Path $projectDir 'bin')'."
        }
        $exePath = $foundExe.FullName
    }
    Assert-NonEmptyFile -Path $exePath -Label 'Brulion.WinUI.exe'
    $exeDir = Split-Path -Parent $exePath

    # 4. Stage BOTH native DLLs beside Brulion.WinUI.exe in build output and clean archive stage
    $exeBloodDst = Join-Path $exeDir 'brulion_blood.dll'
    $exeRustDst = Join-Path $exeDir 'brulion_platform_ffi.dll'
    if (-not [string]::Equals($resolvedBloodDll, $exeBloodDst, [System.StringComparison]::OrdinalIgnoreCase)) {
        Copy-Item -LiteralPath $resolvedBloodDll -Destination $exeBloodDst -Force
    }
    if (-not [string]::Equals($resolvedRustDll, $exeRustDst, [System.StringComparison]::OrdinalIgnoreCase)) {
        Copy-Item -LiteralPath $resolvedRustDll -Destination $exeRustDst -Force
    }

    Get-ChildItem -LiteralPath $exeDir -Force | Where-Object {
        $_.Extension -ne '.pdb'
    } | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $stageDir $_.Name) -Recurse -Force
    }
    Copy-Item -LiteralPath $resolvedBloodDll -Destination (Join-Path $stageDir 'brulion_blood.dll') -Force
    Copy-Item -LiteralPath $resolvedRustDll -Destination (Join-Path $stageDir 'brulion_platform_ffi.dll') -Force

    $stagedExe = Join-Path $stageDir 'Brulion.WinUI.exe'
    $stagedBlood = Join-Path $stageDir 'brulion_blood.dll'
    $stagedRust = Join-Path $stageDir 'brulion_platform_ffi.dll'
    Assert-NonEmptyFile -Path $stagedExe -Label 'staged Brulion.WinUI.exe'
    Assert-NonEmptyFile -Path $stagedBlood -Label 'staged brulion_blood.dll'
    Assert-NonEmptyFile -Path $stagedRust -Label 'staged brulion_platform_ffi.dll'

    # 5. Pack archive and verify required entries exist inside the zip
    $zipName = "brulion-native-$Version-windows-$zipArch.zip"
    $zipPath = Join-Path $OutDir $zipName
    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    [System.IO.Compression.ZipFile]::CreateFromDirectory(
        $stageDir,
        $zipPath,
        [System.IO.Compression.CompressionLevel]::Optimal,
        $false)
    Assert-NonEmptyFile -Path $zipPath -Label 'output zip archive'

    $archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        $entryNames = @($archive.Entries | ForEach-Object { $_.FullName -replace '\\', '/' })
        foreach ($required in @('Brulion.WinUI.exe', 'brulion_blood.dll', 'brulion_platform_ffi.dll')) {
            $match = $archive.Entries | Where-Object { ($_.FullName -replace '\\', '/') -eq $required } | Select-Object -First 1
            if (-not $match -or $match.Length -le 0) {
                throw "Zip archive '$zipPath' is missing non-empty entry '$required' (entries count: $($entryNames.Count))."
            }
        }
    } finally {
        $archive.Dispose()
    }

    $zipSize = (Get-Item -LiteralPath $zipPath).Length
    $sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
    Write-Host "PACKED: $zipPath ($zipSize bytes, sha256=$sha256)"
    Write-Host "VERIFIED entries: Brulion.WinUI.exe, brulion_blood.dll, brulion_platform_ffi.dll"
} finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
