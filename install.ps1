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

function Remove-LegacyLayout {
    param([Parameter(Mandatory)][string]$PluginDir, [Parameter(Mandatory)][string[]]$LegacyFiles)
    $LegacyBin = Join-Path $PluginDir "bin\64bit"
    try {
        foreach ($name in $LegacyFiles) {
            $oldFile = Join-Path $LegacyBin $name
            if (Test-Path $oldFile) {
                Remove-Item -Path $oldFile -Force
            }
        }
        if ((Test-Path $LegacyBin) -and -not (Get-ChildItem -Path $LegacyBin -Force -ErrorAction SilentlyContinue)) {
            Remove-Item -Path $LegacyBin -Force
        }
        $BinDir = Join-Path $PluginDir "bin"
        if ((Test-Path $BinDir) -and -not (Get-ChildItem -Path $BinDir -Force -ErrorAction SilentlyContinue)) {
            Remove-Item -Path $BinDir -Force
        }
        $StrayLicense = Join-Path $PluginDir "LICENSE"
        if (Test-Path $StrayLicense) {
            Remove-Item -Path $StrayLicense -Force
        }
    } catch {
        throw "The new flattened plugin DLL is installed and SHA-256 verified at '$PluginDir', but removing the obsolete legacy files under '$LegacyBin' failed ($($_.Exception.Message)). Re-run install.ps1 from an elevated Administrator PowerShell or run the Windows .exe installer to finish removing the legacy bin\64bit files."
    }
}

$Specs = @()
if ($Target -in @("All", "Suite")) {
    $Specs += @{ Name = "obs-captions-suite"; Display = "OBS Captions Suite"; Locale = "data\locale\en-US.ini" }
}
if ($Target -in @("All", "Mini")) {
    $Specs += @{ Name = "obs-captions-mini"; Display = "OBS Captions Mini"; Locale = "data\locale-mini\en-US.ini" }
}

$obsProc = Get-Process obs64 -ErrorAction SilentlyContinue
if ($obsProc -and -not $Force) {
    throw "OBS Studio (obs64.exe) is currently running (PID: $($obsProc.Id -join ', ')). Please close OBS Studio first."
}

if (-not $SkipBuild) {
    & (Join-Path $RepoRoot "scripts\build.ps1") -Target $Target
}

$FontSrc = Join-Path $RepoRoot "data\fonts\OpenDyslexic-Regular.otf"
if (-not (Test-Path $FontSrc) -or (Get-Item $FontSrc).Length -le 0) {
    throw "Font file not found at $FontSrc."
}

foreach ($s in $Specs) {
    $PluginName = $s.Name
    $DllPath = Join-Path $BuildDir "$PluginName.dll"
    $LocaleSrc = Join-Path $RepoRoot $s.Locale
    $InstallRoot = "C:\ProgramData\obs-studio\plugins\$PluginName"

    if (-not (Test-Path $DllPath) -or (Get-Item $DllPath).Length -le 0) {
        throw "Plugin DLL not found at $DllPath. Run scripts\build.ps1 first."
    }
    if (-not (Test-Path $LocaleSrc) -or (Get-Item $LocaleSrc).Length -le 0) {
        throw "Locale file not found at $LocaleSrc."
    }

    $DestDll = Join-Path $InstallRoot "$PluginName.dll"
    $DestFont = Join-Path $InstallRoot "data\fonts\OpenDyslexic-Regular.otf"
    $DestLocale = Join-Path $InstallRoot "data\locale\en-US.ini"
    $ExpectedHash = (Get-FileHash -Path $DllPath -Algorithm SHA256).Hash

    New-Item -ItemType Directory -Force -Path $InstallRoot | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $InstallRoot "data\fonts") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $InstallRoot "data\locale") | Out-Null

    Copy-IfChanged -Source $DllPath -Destination $DestDll
    Copy-IfChanged -Source $FontSrc -Destination $DestFont
    Copy-IfChanged -Source $LocaleSrc -Destination $DestLocale

    if (-not (Test-Path $DestDll) -or (Get-FileHash -Path $DestDll -Algorithm SHA256).Hash -ne $ExpectedHash) {
        throw "SHA-256 verification failed for $DestDll"
    }
    if (-not (Test-Path $DestFont) -or (Get-Item $DestFont).Length -le 0) {
        throw "Font verification failed for $DestFont"
    }
    if (-not (Test-Path $DestLocale) -or (Get-Item $DestLocale).Length -le 0) {
        throw "Locale verification failed for $DestLocale"
    }

    Remove-LegacyLayout -PluginDir $InstallRoot -LegacyFiles @("$PluginName.dll")

    Write-Host "[install] Installed $($s.Display) to $InstallRoot"
}

if ($obsProc) {
    Write-Host "[install] NOTE: Restart OBS Studio to load the newly installed plugin(s)."
}
