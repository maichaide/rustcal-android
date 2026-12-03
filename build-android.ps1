$ErrorActionPreference = "Stop"

$SdkRoot = "$env:LOCALAPPDATA\Android\Sdk"
$NDK = "$SdkRoot\ndk\30.0.16248370"
$BIN = "$NDK\toolchains\llvm\prebuilt\windows-x86_64\bin"
$API = 23
$CC = "$BIN\aarch64-linux-android$API-clang.cmd"

if (-not (Test-Path $CC)) {
    throw "未找到 NDK 编译器: $CC"
}
if (-not (Test-Path "$SdkRoot\build-tools")) {
    throw "未找到 Android SDK build-tools: $SdkRoot\build-tools"
}

$env:ANDROID_HOME = $SdkRoot
$env:ANDROID_NDK_HOME = $NDK
$env:ANDROID_NDK_ROOT = $NDK
Remove-Item Env:ANDROID_SDK_ROOT -ErrorAction SilentlyContinue

[Environment]::SetEnvironmentVariable("CC_aarch64-linux-android", $CC, "Process")
${env:CC_aarch64-linux-android} = $CC
${env:AR_aarch64-linux-android} = "$BIN\llvm-ar.exe"
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $CC
$env:PATH = "$BIN;$env:PATH"

rustup target add aarch64-linux-android

if (-not (Get-Command cargo-apk -ErrorAction SilentlyContinue)) {
    cargo install cargo-apk
}

cargo apk build --target aarch64-linux-android --lib --release
