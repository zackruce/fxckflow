<#
.SYNOPSIS
    Starts an Android Emulator AVD for testing FxckFlow.

.DESCRIPTION
    Portable launcher with zero hardcoded personal paths. Resolves the Android SDK emulator
    and AVD home from repo-local .tools/ first, then ANDROID_HOME / ANDROID_SDK_ROOT /
    LOCALAPPDATA\Android\Sdk.

.EXAMPLE
    .\start-emulator.ps1
    .\start-emulator.ps1 -AvdName FxckFlow_API35 -Headless
#>
[CmdletBinding()]
param(
    [string]$AvdName = "FxckFlow_API35",
    [switch]$Headless,
    [switch]$ColdBoot
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
if (-not $root) { $root = Split-Path -Parent $MyInvocation.MyCommand.Path }

# 1. Resolve Android SDK
$sdkCandidates = @(
    (Join-Path $root ".tools\android-sdk"),
    $env:ANDROID_HOME,
    $env:ANDROID_SDK_ROOT,
    (Join-Path $env:LOCALAPPDATA "Android\Sdk")
) | Where-Object { $_ -and (Test-Path $_) }

$androidSdk = $sdkCandidates | Select-Object -First 1
if (-not $androidSdk) {
    throw "Android SDK not found. Set ANDROID_HOME / ANDROID_SDK_ROOT or install into .tools\android-sdk."
}
$env:ANDROID_HOME = $androidSdk
$env:ANDROID_SDK_ROOT = $androidSdk

# 2. Prefer repo-local AVD home if present
$localAvdHome = Join-Path $root ".tools\avd"
if (Test-Path $localAvdHome) {
    $env:ANDROID_AVD_HOME = $localAvdHome
}

$emulatorExe = Join-Path $androidSdk "emulator\emulator.exe"
if (-not (Test-Path $emulatorExe)) {
    $cmd = Get-Command emulator -ErrorAction SilentlyContinue
    if ($cmd) { $emulatorExe = $cmd.Source }
}
if (-not $emulatorExe -or -not (Test-Path $emulatorExe)) {
    throw "Android emulator executable not found at $androidSdk\emulator\emulator.exe."
}

# 3. Verify requested AVD exists (or fall back to first available)
$avds = @(& $emulatorExe -list-avds 2>$null | Where-Object { $_.Trim() -ne "" })
if ($avds.Count -eq 0) {
    throw "No Android Virtual Devices (AVDs) found. Create one via Android Studio or avdmanager."
}
if ($avds -notcontains $AvdName) {
    Write-Warning "AVD '$AvdName' not found. Available AVDs: $($avds -join ', '). Using '$($avds[0])'."
    $AvdName = $avds[0]
}

$emuArgs = @("-avd", $AvdName, "-gpu", "auto", "-no-boot-anim")
if ($Headless) { $emuArgs += @("-no-window", "-no-audio") }
if ($ColdBoot) { $emuArgs += @("-no-snapshot-load") }

Write-Host "Starting Android Emulator AVD '$AvdName'..." -ForegroundColor Cyan
Start-Process -FilePath $emulatorExe -ArgumentList $emuArgs -PassThru | Out-Null
Write-Host "Emulator launched. Run .\deploy-emulator.ps1 once booted." -ForegroundColor Green
