// The exe's own icon (Start menu, Explorer, installer), and its name in Windows (Mel & Ada, 03/12/2026).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Pixel Neon Taskbar");
        res.set("FileDescription", "Pixel Neon Taskbar");
        res.set("CompanyName", "Mel & Ada");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icone non posee : {e}");
        }
    }
}
