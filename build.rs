fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_donate_qr)");
    let has_qr = std::path::Path::new("assets/donate_qr.png").exists();
    if has_qr {
        println!("cargo::rustc-cfg=has_donate_qr");
    }
    slint_build::compile("ui/main.slint").unwrap();
}