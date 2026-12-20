<#
.SYNOPSIS
    Installs OBS Captions Suite and/or Mini into C:\ProgramData\obs-studio\plugins\<name>\.
#>
[CmdletBinding()]
param(
    [ValidateSet("All", "Suite", "Mini")]
    [string]$Target = "All",
    [switch]$SkipBuild,
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$RepoRoot = $PSScriptRoot
$BuildDir = Join-Path $RepoRoot ".build\suite-msvc"

function Copy-IfChanged {
    param(
        [Parameter(Mandatory)][string]$Source,
        [Parameter(Mandatory)][string]$Destination
    )
    if (Test-Path $Destination) {
        $srcHash = (Get-FileHash -Path $Source -Algorithm SHA256).Hash
        $dstHash = (Get-FileHash -Path $Destination -Algorithm SHA256).Hash
        if ($srcHash -eq $dstHash) {
            return
        }
    }
    Copy-Item -Path $Source -Destination $Destination -Force
}

$Specs = @()
if ($Target -in @("All", "Suite")) {
    $Specs += @{ Name = "obs-captions-suite"; Display = "OBS Captions Suite"; Locale = "data\locale\en-US.ini" }
}
if ($Target -in @("All", "Mini")) {
    $Specs += @{ Name = "obs-captions-mini"; Display = "OBS Captions Mini"; Locale = "data\locale-mini\en-US.ini" }
}

if (-not $SkipBuild) {
    & (Join-Path $RepoRoot "scripts\build.ps1") -Target $Target
}

$obsProc = Get-Process obs64 -ErrorAction SilentlyContinue

foreach ($s in $Specs) {
    $PluginName = $s.Name
    $DllPath = Join-Path $BuildDir "$PluginName.dll"
    $InstallRoot = "C:\ProgramData\obs-studio\plugins\$PluginName"

    if (-not (Test-Path $DllPath)) {
        throw "Plugin DLL not found at $DllPath. Run scripts\build.ps1 first."
    }

    if ($obsProc -and (Test-Path (Join-Path $InstallRoot "bin\64bit\$PluginName.dll")) -and -not $Force) {
        throw "OBS Studio (obs64) is running and an existing $PluginName.dll is installed. Close OBS first."
    }

    New-Item -ItemType Directory -Force -Path (Join-Path $InstallRoot "bin\64bit") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $InstallRoot "data\fonts") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $InstallRoot "data\locale") | Out-Null

    Copy-IfChanged -Source $DllPath -Destination (Join-Path $InstallRoot "bin\64bit\$PluginName.dll")
    Copy-IfChanged -Source (Join-Path $RepoRoot "data\fonts\OpenDyslexic-Regular.otf") -Destination (Join-Path $InstallRoot "data\fonts\OpenDyslexic-Regular.otf")
    Copy-IfChanged -Source (Join-Path $RepoRoot $s.Locale) -Destination (Join-Path $InstallRoot "data\locale\en-US.ini")

    Write-Host "[install] Installed $($s.Display) to $InstallRoot"
}

if ($obsProc) {
    Write-Host "[install] NOTE: Restart OBS Studio to load the newly installed plugin(s)."
}
