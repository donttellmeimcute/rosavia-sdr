param([ValidateSet('windows','android')][string]$Target='windows')
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
function Check-Result { if ($LASTEXITCODE -ne 0) { throw "Falló el comando ($LASTEXITCODE)" } }
flutter pub get
Check-Result
if ($Target -eq 'windows') {
    cargo +1.100.1 build --manifest-path core/Cargo.toml --release --locked --lib
    Check-Result
    flutter build windows --release
    Check-Result
} else {
    $sdk=if($env:ANDROID_HOME){$env:ANDROID_HOME}else{"$env:LOCALAPPDATA\Android\Sdk"}
    $ndk=Join-Path $sdk "ndk\28.2.13676358\toolchains\llvm\prebuilt\windows-x86_64\bin"
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=Join-Path $ndk 'aarch64-linux-android28-clang.cmd'
    if (!(Test-Path $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER)){throw "Instala NDK 28.2.13676358 en el SDK de Android"}
    cargo +1.100.1 build --manifest-path core/Cargo.toml --release --locked --lib --target aarch64-linux-android
    Check-Result
    $deps=& (Join-Path $ndk 'llvm-readelf.exe') --dynamic 'core/target/aarch64-linux-android/release/librosavia.so'
    Check-Result
    if (!($deps -match 'NEEDED.*\[libc\.so\]') -or ($deps -match 'NEEDED.*\[libc\+\+_shared\.so\]')) {
        throw 'Enlace de Android incorrecto. Se necesitan libc del sistema y libc++ estática.'
    }
    $dest='android/app/src/main/jniLibs/arm64-v8a'
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item -LiteralPath core/target/aarch64-linux-android/release/librosavia.so -Destination $dest
    flutter build apk --release --target-platform android-arm64
    Check-Result
}
