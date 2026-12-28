fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "RTools")
            .set("FileDescription", "RTools")
            .set("OriginalFilename", "rtools.exe")
            .compile()
            .expect("compile the Windows application icon");
    }
}
