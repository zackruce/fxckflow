
$ErrorActionPreference='Stop'
$p=Split-Path -Parent $MyInvocation.MyCommand.Path
$s="$p\.tools\android-sdk"
$w="$p\.tools\whisper.cpp"
$pin='197887742188b0ca0368e350b6815e57a80e1375'
if(!(Test-Path "$w\CMakeLists.txt")) {
    git clone https://github.com/ggml-org/whisper.cpp.git $w
    if($LASTEXITCODE -ne 0){throw 'Whisper sources unavailable'}
    git -C $w checkout --detach $pin
    if($LASTEXITCODE -ne 0){throw 'Whisper source pin unavailable'}
}
if((git -C $w rev-parse HEAD) -ne $pin){throw 'Whisper source revision does not match project pin'}
$c="$s\cmake\3.22.1\bin\cmake.exe"
$n="$s\cmake\3.22.1\bin\ninja.exe"
$tc="$s\ndk\27.2.12479018\build\cmake\android.toolchain.cmake"
foreach($abi in 'arm64-v8a','x86_64'){
    $t="$p\fxckflow-design\native-$abi"
    $o="$p\android-app\app\src\main\jniLibs\$abi"
    New-Item -ItemType Directory -Force $o | Out-Null
    & $c -S "$p\android-app\app\src\main\cpp\offline" -B $t -G Ninja "-DCMAKE_MAKE_PROGRAM=$n" "-DCMAKE_TOOLCHAIN_FILE=$tc" "-DANDROID_ABI=$abi" "-DANDROID_PLATFORM=android-33" "-DANDROID_STL=c++_static" "-DCMAKE_BUILD_TYPE=Release" "-DWHISPER_SRC=$w"
    if($LASTEXITCODE -ne 0){throw "CMake failed for $abi"}
    & $c --build $t --config Release --parallel 5
    if($LASTEXITCODE -ne 0){throw "Build failed for $abi"}
    Copy-Item -LiteralPath "$t\libfxckflow_whisper.so" -Destination $o -Force
}

