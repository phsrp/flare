// Gives flare.exe its icon and version info in Explorer and the taskbar.
fn main() {
    println!("cargo:rerun-if-changed=assets/flare.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/flare.ico");
        res.set("FileDescription", "Flare");
        res.set("ProductName", "Flare");
        res.set("LegalCopyright", "Copyright (c) 2026 phsrp. MIT License.");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the exe icon: {e}");
        }
    }
}
