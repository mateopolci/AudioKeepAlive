fn main() {
    #[cfg(target_os = "windows")]
    {
        if std::env::var_os("CARGO_CFG_TARGET_OS").as_deref() == Some(std::ffi::OsStr::new("windows")) {
            let mut resource = winres::WindowsResource::new();
            resource.set_icon("app.ico");
            resource.set("ProductName", "AudioKeepAlive");
            resource.set("FileDescription", "AudioKeepAlive");
            resource.set("CompanyName", "Mateo Polci");
            resource.set("LegalCopyright", "Copyright 2026 Mateo Polci");
            resource.set("FileVersion", "2.0.0.0");
            resource.set("ProductVersion", "2.0.0.0");
            if let Err(error) = resource.compile() {
                println!("cargo:warning=Could not compile the Windows icon resource: {error}");
            }
        }
    }
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=assets/app_icon_256.rgba");
    println!("cargo:rerun-if-changed=build.rs");
}
