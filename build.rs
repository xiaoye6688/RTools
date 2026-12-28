fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // cargo run 没有 .app 外壳。内嵌同一份语言配置，避免系统按英语返回应用名称。
        let plist = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/macos/Info.plist");
        println!("cargo:rerun-if-changed={plist}");
        for arg in ["-sectcreate", "__TEXT", "__info_plist", plist] {
            println!("cargo:rustc-link-arg-bin=rtools=-Xlinker");
            println!("cargo:rustc-link-arg-bin=rtools={arg}");
        }
    }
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
