<#
.SYNOPSIS
    Packages OBS Captions into dist\:
      - obs-captions-suite-<ver>-windows-x64.zip  (portable Suite ZIP)
      - obs-captions-mini-<ver>-windows-x64.zip   (portable Mini ZIP)
      - obs-captions-<ver>-windows-x64-installer.exe (unified Suite/Mini Inno Setup installer)
      - SHA256SUMS.txt
#>
[CmdletBinding()]
param(
    [string]$Version = "1.1.3",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = $PSScriptRoot
$BuildDir = Join-Path $RepoRoot ".build\suite-msvc"
$DistDir = Join-Path $RepoRoot "dist"
$StageRoot = Join-Path $DistDir "stage"

$Specs = @(
    @{
        Name = "obs-captions-suite"
        Locale = "data\locale\en-US.ini"
    },
    @{
        Name = "obs-captions-mini"
        Locale = "data\locale-mini\en-US.ini"
    }
)

if (-not $SkipBuild) {
    $missing = $Specs | Where-Object { -not (Test-Path (Join-Path $BuildDir "$($_.Name).dll")) }
    if ($missing) {
        & (Join-Path $RepoRoot "scripts\build.ps1") -Target All
    }
}

foreach ($s in $Specs) {
    $dll = Join-Path $BuildDir "$($s.Name).dll"
    if (-not (Test-Path $dll)) {
        throw "Missing built DLL at $dll"
    }
}

if (Test-Path $DistDir) {
    Get-ChildItem -Path (Join-Path $DistDir "*") -Force | Remove-Item -Recurse -Force
} else {
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
}

New-Item -ItemType Directory -Force -Path $StageRoot | Out-Null
Copy-Item -Path (Join-Path $RepoRoot "README.md") -Destination (Join-Path $StageRoot "README.md") -Force
Copy-Item -Path (Join-Path $RepoRoot "LICENSE") -Destination (Join-Path $StageRoot "LICENSE") -Force

foreach ($s in $Specs) {
    $PluginName = $s.Name
    $PluginStage = Join-Path $StageRoot $PluginName
    $BuildDll = Join-Path $BuildDir "$PluginName.dll"

    New-Item -ItemType Directory -Force -Path (Join-Path $PluginStage "bin\64bit") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $PluginStage "data\fonts") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $PluginStage "data\locale") | Out-Null

    Copy-Item -Path $BuildDll -Destination (Join-Path $PluginStage "bin\64bit\$PluginName.dll") -Force
    Copy-Item -Path (Join-Path $RepoRoot "data\fonts\OpenDyslexic-Regular.otf") -Destination (Join-Path $PluginStage "data\fonts\OpenDyslexic-Regular.otf") -Force
    Copy-Item -Path (Join-Path $RepoRoot $s.Locale) -Destination (Join-Path $PluginStage "data\locale\en-US.ini") -Force
    Copy-Item -Path (Join-Path $RepoRoot "LICENSE") -Destination (Join-Path $PluginStage "LICENSE") -Force

    # Sanity check: ensure no huge model files accidentally staged
    $huge = Get-ChildItem -Path $PluginStage -Recurse -File | Where-Object { $_.Extension -in ".bin", ".onnx" }
    if ($huge) {
        throw "Refusing to bundle model file(s): $($huge.Name -join ', ')"
    }

    # Separate portable ZIP per edition
    $ZipPath = Join-Path $DistDir "$PluginName-$Version-windows-x64.zip"
    Compress-Archive -Path $PluginStage -DestinationPath $ZipPath -Force
    Write-Host "[package] Created $ZipPath"
}

# Unified Inno Setup installer (choose Suite or Mini during setup)
$Iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if ($Iscc) {
    $Iss = Join-Path $RepoRoot "installer\obs-captions.iss"
    & $Iscc "/DAppVersion=$Version" "/DStageRoot=$StageRoot" "/DOutputDir=$DistDir" $Iss
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
} else {
    Write-Warning "Inno Setup 6 not found; skipped unified .exe installer compilation."
}

# Remove staging dir so dist\ only has release artifacts
if (Test-Path $StageRoot) {
    Remove-Item -Recurse -Force $StageRoot
}

# SHA256SUMS.txt
$Artifacts = Get-ChildItem -Path $DistDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name
$SumLines = foreach ($f in $Artifacts) {
    $hash = (Get-FileHash -Path $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $($f.Name)"
}
$SumPath = Join-Path $DistDir "SHA256SUMS.txt"
[System.IO.File]::WriteAllText($SumPath, (($SumLines -join "`n") + "`n"), [System.Text.UTF8Encoding]::new($false))
Write-Host "[package] Wrote $SumPath"
Get-ChildItem -Path $DistDir -File | Select-Object Name,Length
