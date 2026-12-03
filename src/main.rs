#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    rustcal_android::run_desktop()
}

#[cfg(target_os = "android")]
fn main() {
    // Android 原生库入口由 src/lib.rs 中的 android_main 导出。
}