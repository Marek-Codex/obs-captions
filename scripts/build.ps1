<#
.SYNOPSIS
    Full release build for OBS Captions Suite & Mini (MSVC + Vulkan + Rust staticlib + Qt6 shell).
#>
[CmdletBinding()]
param(
    [ValidateSet("All", "Suite", "Mini")]
    [string]$Target = "All",
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$BuildDir = Join-Path $RepoRoot ".build\suite-msvc"

if (-not (Test-Path (Join-Path $RepoRoot ".deps\qt6\lib\cmake\Qt6\Qt6Config.cmake"))) {
    & (Join-Path $PSScriptRoot "bootstrap-deps.ps1")
}

$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) {
    throw "Visual Studio 2022 BuildTools (VCTools) not found."
}
$vsDevCmd = Join-Path $vsPath "Common7\Tools\VsDevCmd.bat"

# 1. Build Rust workspace (tests + staticlib)
if (-not $SkipTests) {
    Write-Host "[build] Running Rust unit tests (asr-engine + captions-core, release)..."
    cmd /c "cd /d `"$RepoRoot`" && `"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && cargo test -p asr-engine -p captions-core --target x86_64-pc-windows-msvc --release"
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
}

Write-Host "[build] Building Rust staticlib (obs_captions_suite.lib)..."
cmd /c "cd /d `"$RepoRoot`" && `"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && cargo build -p obs-captions-suite --target x86_64-pc-windows-msvc --release"
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

# 2. Configure & build CMake plugin DLL (links whisper/parakeet/ggml-vulkan + Qt6 + Rust staticlib)
$cmakeExe = Join-Path $vsPath "Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
$ninjaExe = Join-Path $vsPath "Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja\ninja.exe"
if (-not (Test-Path $cmakeExe)) { $cmakeExe = "cmake" }
if (-not (Test-Path $ninjaExe)) { $ninjaExe = "ninja" }

$vulkanArg = ""
if (Test-Path "C:\VulkanSDK\1.4.370.0\Bin\glslc.exe") {
    $env:VULKAN_SDK = "C:\VulkanSDK\1.4.370.0"
    $vulkanArg = "-DVulkan_INCLUDE_DIR=C:/VulkanSDK/1.4.370.0/Include -DVulkan_LIBRARY=C:/VulkanSDK/1.4.370.0/Lib/vulkan-1.lib -DVulkan_GLSLC_EXECUTABLE=C:/VulkanSDK/1.4.370.0/Bin/glslc.exe"
}

Write-Host "[build] Configuring CMake (Ninja + MSVC + Vulkan)..."
cmd /c "`"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && `"$cmakeExe`" -S `"$RepoRoot`" -B `"$BuildDir`" -G Ninja -DCMAKE_MAKE_PROGRAM=`"$ninjaExe`" -DCMAKE_BUILD_TYPE=Release $vulkanArg"
if ($LASTEXITCODE -ne 0) { throw "CMake configure failed" }

$cmakeTargets = @()
if ($Target -in @("All", "Suite")) { $cmakeTargets += "obs-captions-suite" }
if ($Target -in @("All", "Mini"))  { $cmakeTargets += "obs-captions-mini" }
$targetArgs = ($cmakeTargets | ForEach-Object { $_ }) -join " "

Write-Host "[build] Compiling $targetArgs..."
cmd /c "`"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && `"$cmakeExe`" --build `"$BuildDir`" --target $targetArgs --parallel"
if ($LASTEXITCODE -ne 0) { throw "CMake build failed" }

foreach ($t in $cmakeTargets) {
    $dll = Join-Path $BuildDir "$t.dll"
    if (-not (Test-Path $dll)) { throw "Expected DLL missing: $dll" }
    $item = Get-Item $dll
    Write-Host ("[build] SUCCESS -> {0} ({1:N0} bytes)" -f $item.FullName, $item.Length)
}
