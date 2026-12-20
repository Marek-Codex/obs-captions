<#
.SYNOPSIS
    Bootstraps OBS 33 headers/libs, Qt 6.11.1, whisper.cpp v1.9.1, and OpenDyslexic font
    into this repository for local Windows x64 builds.
    Pass -CacheRoot to copy from an existing local dependency cache; otherwise downloads
    Qt6 and whisper.cpp directly from their official upstream releases.
#>
[CmdletBinding()]
param(
    [string]$CacheRoot = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$DepsDir = Join-Path $RepoRoot ".deps"
$ObsDir = Join-Path $DepsDir "obs"
$ObsInc = Join-Path $ObsDir "include"
$ObsLib = Join-Path $ObsDir "lib"
$QtLink = Join-Path $DepsDir "qt6"
$WhisperDir = Join-Path $RepoRoot "deps\whisper.cpp"
$FontsDir = Join-Path $RepoRoot "data\fonts"

New-Item -ItemType Directory -Force -Path $ObsInc, $ObsLib, (Join-Path $RepoRoot "deps"), $FontsDir | Out-Null

# 1. OBS 33.0.0 headers & Release import libs
if (-not ((Test-Path (Join-Path $ObsInc "obs-module.h")) -and (Test-Path (Join-Path $ObsLib "obs.lib")))) {
    $CacheObsSrc = if ($CacheRoot) { Join-Path $CacheRoot ".deps\obs-studio-33.0.0" } else { "" }
    if ($CacheObsSrc -and (Test-Path (Join-Path $CacheObsSrc "libobs\obs-module.h")) -and (Test-Path (Join-Path $CacheObsSrc "build_x64\libobs\Release\obs.lib"))) {
        Write-Host "[bootstrap] Copying OBS 33.0.0 headers & import libs from local cache..."
        Copy-Item -Path (Join-Path $CacheObsSrc "libobs\*.h") -Destination $ObsInc -Force
        foreach ($sub in @("callback", "util", "graphics", "media-io", "opts-parser")) {
            $srcSub = Join-Path $CacheObsSrc "libobs\$sub"
            if (Test-Path $srcSub) {
                $dstSub = Join-Path $ObsInc $sub
                New-Item -ItemType Directory -Force -Path $dstSub | Out-Null
                Copy-Item -Path "$srcSub\*" -Destination $dstSub -Recurse -Force -Include "*.h","*.hpp"
            }
        }
        $cfgDir = Join-Path $CacheObsSrc "build_x64\config"
        if (Test-Path $cfgDir) {
            Copy-Item -Path (Join-Path $cfgDir "*.h") -Destination $ObsInc -Force
        }
        Copy-Item -Path (Join-Path $CacheObsSrc "frontend\api\obs-frontend-api.h") -Destination $ObsInc -Force
        Copy-Item -Path (Join-Path $CacheObsSrc "build_x64\libobs\Release\obs.lib") -Destination $ObsLib -Force
        Copy-Item -Path (Join-Path $CacheObsSrc "build_x64\frontend\api\Release\obs-frontend-api.lib") -Destination $ObsLib -Force
    } else {
        Write-Error "OBS 33 headers/import libs not found in .deps\obs\. Build obs-studio 33.x libobs/obs-frontend-api (or pass -CacheRoot pointing at a prebuilt cache) and place headers in .deps\obs\include and libs in .deps\obs\lib."
    }
} else {
    Write-Host "[bootstrap] OBS 33 headers & import libs already present."
}

# 2. Qt 6.11.1 (obs-deps-qt6-2026-10-23-x64)
if (-not (Test-Path (Join-Path $QtLink "lib\cmake\Qt6\Qt6Config.cmake"))) {
    $CacheQt = if ($CacheRoot) { Join-Path $CacheRoot ".deps\obs-deps-qt6-2026-10-23-x64" } else { "" }
    if ($CacheQt -and (Test-Path (Join-Path $CacheQt "lib\cmake\Qt6\Qt6Config.cmake"))) {
        if (Test-Path $QtLink) { Remove-Item -Recurse -Force $QtLink }
        Write-Host "[bootstrap] Creating directory junction for Qt 6.11.1 -> $CacheQt"
        New-Item -ItemType Junction -Path $QtLink -Target $CacheQt | Out-Null
    } else {
        $qtZip = Join-Path $DepsDir "windows-deps-qt6-2026-10-23-x64.zip"
        $qtUrl = "https://github.com/obsproject/obs-deps/releases/download/2026-10-23/windows-deps-qt6-2026-10-23-x64.zip"
        Write-Host "[bootstrap] Downloading Qt6 deps from $qtUrl ..."
        Invoke-WebRequest -Uri $qtUrl -OutFile $qtZip
        New-Item -ItemType Directory -Force -Path $QtLink | Out-Null
        Expand-Archive -Path $qtZip -DestinationPath $QtLink -Force
    }
} else {
    Write-Host "[bootstrap] Qt 6.11.1 already present."
}

# 3. whisper.cpp v1.9.1 (includes parakeet + ggml-vulkan)
if (-not (Test-Path (Join-Path $WhisperDir "CMakeLists.txt"))) {
    $CacheWhisper = if ($CacheRoot) { Join-Path $CacheRoot "deps\whisper.cpp" } else { "" }
    if ($CacheWhisper -and (Test-Path (Join-Path $CacheWhisper "CMakeLists.txt"))) {
        Write-Host "[bootstrap] Copying whisper.cpp v1.9.1 from local cache..."
        New-Item -ItemType Directory -Force -Path $WhisperDir | Out-Null
        & robocopy $CacheWhisper $WhisperDir /E /XD .git build models samples /NFL /NDL /NJH /NJS /NC /NS | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "robocopy failed with exit code $LASTEXITCODE" }
        $global:LASTEXITCODE = 0
    } else {
        Write-Host "[bootstrap] Cloning whisper.cpp v1.9.1 from GitHub..."
        git clone --branch v1.9.1 --depth 1 https://github.com/ggml-org/whisper.cpp $WhisperDir
        if ($LASTEXITCODE -ne 0) { throw "git clone whisper.cpp failed" }
    }
} else {
    Write-Host "[bootstrap] whisper.cpp already present."
}

# 4. OpenDyslexic font
$DstFont = Join-Path $FontsDir "OpenDyslexic-Regular.otf"
if (-not (Test-Path $DstFont)) {
    $CacheFont = if ($CacheRoot) { Join-Path $CacheRoot "data\fonts\OpenDyslexic-Regular.otf" } else { "" }
    if ($CacheFont -and (Test-Path $CacheFont)) {
        Write-Host "[bootstrap] Copying OpenDyslexic-Regular.otf..."
        Copy-Item -Path $CacheFont -Destination $DstFont -Force
    } else {
        Write-Warning "OpenDyslexic-Regular.otf not found. Place it in data\fonts\OpenDyslexic-Regular.otf before building."
    }
}

Write-Host "[bootstrap] Done! Summary:"
Write-Host "  obs.h:          $(Test-Path (Join-Path $ObsInc 'obs.h'))"
Write-Host "  obsconfig.h:    $(Test-Path (Join-Path $ObsInc 'obsconfig.h'))"
Write-Host "  obs-frontend:   $(Test-Path (Join-Path $ObsInc 'obs-frontend-api.h'))"
Write-Host "  obs.lib:        $(Test-Path (Join-Path $ObsLib 'obs.lib'))"
Write-Host "  frontend.lib:   $(Test-Path (Join-Path $ObsLib 'obs-frontend-api.lib'))"
Write-Host "  Qt6Config:      $(Test-Path (Join-Path $QtLink 'lib\cmake\Qt6\Qt6Config.cmake'))"
Write-Host "  whisper.cpp:    $(Test-Path (Join-Path $WhisperDir 'CMakeLists.txt'))"
Write-Host "  parakeet.h:     $(Test-Path (Join-Path $WhisperDir 'include\parakeet.h'))"
Write-Host "  OpenDyslexic:   $(Test-Path $DstFont)"
