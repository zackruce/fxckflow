<#
.SYNOPSIS
    Builds the Rust JNI native libraries (libfxckflow_jni.so) and assembles the FxckFlow Android APK.

.DESCRIPTION
    Portable build script with zero hardcoded personal paths. Resolves the Android SDK, NDK,
    Gradle, and cargo-ndk from repo-local .tools/ first, then standard environment variables
    (ANDROID_HOME, ANDROID_SDK_ROOT, LOCALAPPDATA\Android\Sdk) and PATH.

.EXAMPLE
    .\build-android.ps1
    .\build-android.ps1 -Variant beta -Abi arm64-v8a
    .\build-android.ps1 -Variant debug -SkipRust
#>
[CmdletBinding()]
param(
    [ValidateSet("debug", "beta", "release")]
    [string]$Variant = "beta",

    [ValidateSet("arm64-v8a", "x86_64", "universal")]
    [string]$Abi = "arm64-v8a",

    [switch]$SkipRust,
    [switch]$BuildOfflineWhisper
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

# 2. Resolve Android NDK
$ndkRoot = Join-Path $androidSdk "ndk"
$ndkDir = $null
if (Test-Path (Join-Path $ndkRoot "27.2.12479018")) {
    $ndkDir = Join-Path $ndkRoot "27.2.12479018"
} elseif (Test-Path $ndkRoot) {
    $ndkDir = (Get-ChildItem -Path $ndkRoot -Directory | Sort-Object Name -Descending | Select-Object -First 1).FullName
}
if (-not $ndkDir -and $env:ANDROID_NDK_HOME -and (Test-Path $env:ANDROID_NDK_HOME)) {
    $ndkDir = $env:ANDROID_NDK_HOME
}
if (-not $ndkDir) {
    throw "Android NDK not found under $ndkRoot. Install NDK 27.2.12479018 or set ANDROID_NDK_HOME."
}
$env:ANDROID_NDK_HOME = $ndkDir

# 3. Ensure android-app/local.properties points to resolved SDK
$androidAppDir = Join-Path $root "android-app"
$localProps = Join-Path $androidAppDir "local.properties"
$escapedSdk = $androidSdk.Replace("\", "\\").Replace(":", "\:")
Set-Content -Path $localProps -Value "sdk.dir=$escapedSdk" -Encoding ASCII

# 4. Build Rust JNI native libraries (libfxckflow_jni.so) via `cargo ndk`
if (-not $SkipRust) {
    $toolsBin = Join-Path $root ".tools\bin"
    if (Test-Path $toolsBin) {
        $env:PATH = "$toolsBin;$env:PATH"
    }
    $cargoNdkCmd = Get-Command cargo-ndk -ErrorAction SilentlyContinue
    if (-not $cargoNdkCmd) {
        throw "cargo-ndk not found on PATH or in .tools\bin. Install with: cargo install cargo-ndk"
    }

    $abiList = if ($Abi -eq "universal") { @("arm64-v8a", "x86_64") } else { @($Abi) }
    $jniOutDir = Join-Path $androidAppDir "app\src\main\jniLibs"
    New-Item -ItemType Directory -Force -Path $jniOutDir | Out-Null

    Write-Host "=== Building Rust JNI (libfxckflow_jni.so) for: $($abiList -join ', ') ===" -ForegroundColor Cyan
    $ndkArgs = @("ndk")
    foreach ($a in $abiList) {
        $ndkArgs += @("-t", $a)
    }
    $ndkArgs += @("--platform", "33", "-o", $jniOutDir, "build", "-p", "fxckflow-jni", "--release")

    Push-Location $root
    try {
        & cargo @ndkArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo ndk build failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
}

# 5. Optional: Build offline whisper.cpp JNI library
if ($BuildOfflineWhisper) {
    $offlineScript = Join-Path $root "build-offline.ps1"
    if (-not (Test-Path $offlineScript)) { throw "build-offline.ps1 not found." }
    Write-Host "=== Building offline whisper.cpp native libraries ===" -ForegroundColor Cyan
    & $offlineScript
    if ($LASTEXITCODE -ne 0) { throw "build-offline.ps1 failed with exit code $LASTEXITCODE" }
}

# 6. Resolve Gradle executable
$gradleExe = $null
$gradlewBat = Join-Path $androidAppDir "gradlew.bat"
if (Test-Path $gradlewBat) {
    $gradleExe = $gradlewBat
} else {
    $toolsGradle = Join-Path $root ".tools\gradle"
    if (Test-Path $toolsGradle) {
        $found = Get-ChildItem -Path $toolsGradle -Filter "gradle.bat" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) { $gradleExe = $found.FullName }
    }
    if (-not $gradleExe) {
        $cmd = Get-Command gradle -ErrorAction SilentlyContinue
        if ($cmd) { $gradleExe = $cmd.Source }
    }
}
if (-not $gradleExe) {
    throw "Gradle not found. Provide gradlew.bat, .tools\gradle\*\bin\gradle.bat, or install gradle on PATH."
}

# 7. Assemble Android APK
$gradleTask = switch ($Variant) {
    "debug"   { ":app:assembleDebug" }
    "beta"    { ":app:assembleBeta" }
    "release" { ":app:assembleRelease" }
}

Write-Host "=== Running Gradle $gradleTask (-PfxckflowAbi=$Abi) ===" -ForegroundColor Cyan
Push-Location $androidAppDir
try {
    & $gradleExe $gradleTask "-PfxckflowAbi=$Abi"
    if ($LASTEXITCODE -ne 0) { throw "Gradle $gradleTask failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$apkDir = Join-Path $androidAppDir "app\build\outputs\apk\$Variant"
$apks = Get-ChildItem -Path $apkDir -Filter "*.apk" -ErrorAction SilentlyContinue
if ($apks) {
    Write-Host "=== Build complete ===" -ForegroundColor Green
    foreach ($apk in $apks) {
        $mb = [math]::Round($apk.Length / 1MB, 2)
        Write-Host "  APK: $($apk.FullName) ($mb MB)" -ForegroundColor Green
    }
} else {
    Write-Host "Build succeeded. Check outputs in: $apkDir" -ForegroundColor Green
}
