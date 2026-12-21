<#
.SYNOPSIS
    Reproducible full-workspace Rust test runner for OBS Captions (auto-bootstraps deps and builds native C/C++ static libs).
#>
[CmdletBinding()]
param(
    [switch]$Release
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$BuildDir = Join-Path $RepoRoot ".build\suite-msvc"
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH

if (-not (Test-Path (Join-Path $RepoRoot ".deps\qt6\lib\cmake\Qt6\Qt6Config.cmake")) -or
    -not (Test-Path (Join-Path $RepoRoot ".deps\obs\lib\obs.lib"))) {
    & (Join-Path $PSScriptRoot "bootstrap-deps.ps1")
}

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) {
    throw "Visual Studio 2022 BuildTools (VCTools) not found."
}
$vsDevCmd = Join-Path $vsPath "Common7\Tools\VsDevCmd.bat"
$cmakeExe = Join-Path $vsPath "Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
$ninjaExe = Join-Path $vsPath "Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja\ninja.exe"
if (-not (Test-Path $cmakeExe)) { $cmakeExe = "cmake" }
if (-not (Test-Path $ninjaExe)) { $ninjaExe = "ninja" }

$vulkanRoot = $null
if ($env:VULKAN_SDK -and (Test-Path (Join-Path $env:VULKAN_SDK "Lib\vulkan-1.lib"))) {
    $vulkanRoot = $env:VULKAN_SDK
} elseif (Test-Path "C:\VulkanSDK\1.4.370.0\Lib\vulkan-1.lib") {
    $vulkanRoot = "C:\VulkanSDK\1.4.370.0"
}
$vulkanArg = ""
if ($vulkanRoot) {
    $env:VULKAN_SDK = $vulkanRoot
    $vkFwd = $vulkanRoot.Replace('\', '/')
    $vulkanArg = "-DVulkan_INCLUDE_DIR=$vkFwd/Include -DVulkan_LIBRARY=$vkFwd/Lib/vulkan-1.lib -DVulkan_GLSLC_EXECUTABLE=$vkFwd/Bin/glslc.exe"
}

if (-not (Test-Path (Join-Path $BuildDir "build.ninja"))) {
    Write-Host "[test] Configuring CMake (Ninja + MSVC) for native ASR bridge libs..."
    cmd /c "`"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && `"$cmakeExe`" -S `"$RepoRoot`" -B `"$BuildDir`" -G Ninja -DCMAKE_MAKE_PROGRAM=`"$ninjaExe`" -DCMAKE_BUILD_TYPE=Release $vulkanArg"
    if ($LASTEXITCODE -ne 0) { throw "CMake configure failed" }
}

Write-Host "[test] Building native static library target (asr_bridge + whisper/parakeet/ggml)..."
cmd /c "`"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && `"$cmakeExe`" --build `"$BuildDir`" --target asr_bridge --parallel"
if ($LASTEXITCODE -ne 0) { throw "Native asr_bridge build failed" }

$WhisperSrc = Join-Path $BuildDir "deps\whisper.cpp\src"
$GgmlSrc = Join-Path $BuildDir "deps\whisper.cpp\ggml\src"
$GgmlVkSrc = Join-Path $GgmlSrc "ggml-vulkan"
$ObsLibDir = Join-Path $RepoRoot ".deps\obs\lib"

$flags = @(
    "-L native=$BuildDir",
    "-L native=$WhisperSrc",
    "-L native=$GgmlSrc",
    "-L native=$ObsLibDir",
    "-l static=asr_bridge",
    "-l static=whisper",
    "-l static=parakeet",
    "-l static=ggml",
    "-l static=ggml-base",
    "-l static=ggml-cpu"
)
if ($vulkanRoot -and (Test-Path (Join-Path $GgmlVkSrc "ggml-vulkan.lib"))) {
    $flags += "-L native=$GgmlVkSrc"
    $flags += "-L native=$(Join-Path $vulkanRoot 'Lib')"
    $flags += "-l static=ggml-vulkan"
    $flags += "-l dylib=vulkan-1"
    $flags += "-C link-arg=/DELAYLOAD:vulkan-1.dll"
}
$flags += @(
    "-l dylib=obs",
    "-l dylib=obs-frontend-api",
    "-C link-arg=/DELAYLOAD:obs.dll",
    "-C link-arg=/DELAYLOAD:obs-frontend-api.dll",
    "-l dylib=delayimp",
    "-l dylib=advapi32",
    "-l dylib=ws2_32",
    "-l dylib=userenv",
    "-l dylib=bcrypt",
    "-l dylib=ntdll",
    "-l dylib=crypt32",
    "-l dylib=secur32",
    "-l dylib=ncrypt",
    "-l dylib=gdi32",
    "-l dylib=ole32",
    "-l dylib=shell32",
    "-l dylib=synchronization",
    "-C link-arg=/NODEFAULTLIB:LIBCMT",
    "-C link-arg=/NODEFAULTLIB:LIBCMTD"
)
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $flags -join " "

$profileFlag = if ($Release) { "--release" } else { "" }
$label = if ($Release) { "release" } else { "debug" }
Write-Host "[test] Running full workspace tests ($label)..."
cmd /c "cd /d `"$RepoRoot`" && `"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && cargo test --workspace --target x86_64-pc-windows-msvc $profileFlag"
if ($LASTEXITCODE -ne 0) {
    throw "cargo test --workspace ($label) failed with exit code $LASTEXITCODE"
}
