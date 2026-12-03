#![allow(clippy::needless_return)]

pub mod app;
pub mod db;
pub mod models;
pub mod platform;
pub mod sync;

use app::RustCalController;
use slint::ComponentHandle;

pub fn run_desktop() -> Result<(), slint::PlatformError> {
    let mut controller = RustCalController::new()?;
    controller.run()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );

    // 1. 先初始化 Android JNI 句柄与数据目录环境变量
    crate::platform::init_android_handles(app.vm_as_ptr(), app.activity_as_ptr());

    let mut startup_notes: Vec<String> = Vec::new();

    if let Some(base) = app.internal_data_path() {
        let data_dir = base.join("rustcal");
        if let Err(error) = std::fs::create_dir_all(&data_dir) {
            let msg = format!("Cannot create RustCal data directory {:?}: {error}", data_dir);
            log::error!("{msg}");
            startup_notes.push(msg);
        }
        // SAFETY: called once at Android startup before spawning worker threads.
        unsafe { std::env::set_var("RUSTCAL_DATA_DIR", &data_dir) };
    } else {
        let msg = "Android did not provide an internal data path".to_string();
        log::error!("{msg}");
        startup_notes.push(msg);
    }

    // 2. 初始化 Slint Android 后端，再创建并运行 RustCalController
    if let Err(error) = slint::android::init(app) {
        let reason = format!("Slint Android init failed: {error}");
        log::error!("{reason}");
        keep_alive_after_failure(&reason);
        return;
    }

    match RustCalController::new_with_startup_notes(startup_notes) {
        Ok(mut controller) => {
            if let Err(error) = controller.run() {
                log::error!("RustCal Android runtime error: {error}");
                keep_alive_after_failure(&format!("运行时错误: {error}"));
            }
        }
        Err(error) => {
            log::error!("RustCal Android controller init failed: {error}");
            keep_alive_after_failure(&format!("启动初始化失败: {error}"));
        }
    }
}

#[cfg(target_os = "android")]
fn keep_alive_after_failure(reason: &str) {
    log::error!("Entering diagnostic hold loop because: {reason}");
    if let Ok(win) = crate::app::MainWindow::new() {
        win.set_is_mobile(true);
        win.set_status_message(reason.into());
        let _ = win.run();
        return;
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}