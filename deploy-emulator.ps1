param(
    [string]$Serial = 'emulator-5554'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$adb = Join-Path $root '.tools\android-sdk\platform-tools\adb.exe'
$apk = Join-Path $root 'android-app\app\build\outputs\apk\debug\app-debug.apk'

if (-not (Test-Path $apk)) { throw "APK not found at $apk. Run .\build-android.ps1 first." }

Write-Host "Waiting for device ($Serial)..." -ForegroundColor Cyan
& $adb -s $Serial wait-for-device
while ((& $adb -s $Serial shell getprop sys.boot_completed).Trim() -ne '1') {
    Start-Sleep -Seconds 2
}

Write-Host "Installing FxckFlow APK on $Serial..." -ForegroundColor Cyan
& $adb -s $Serial install -r $apk

Write-Host "Launching FxckFlow MainActivity on $Serial..." -ForegroundColor Cyan
& $adb -s $Serial shell am start -n com.fxckflow.app/.ui.MainActivity
Write-Host "FxckFlow deployed to $Serial! Grant Mic, Overlay, and Accessibility in the Android UI if prompted." -ForegroundColor Green
