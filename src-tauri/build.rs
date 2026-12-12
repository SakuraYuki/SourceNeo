fn main() {
    #[cfg(all(windows, feature = "native"))]
    {
        println!("cargo:rerun-if-changed=icons/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("icons/icon.ico")
            .set("ProductName", "SourceNeo")
            .set("FileDescription", "SourceNeo")
            .set("OriginalFilename", "sourceneo.exe")
            .compile()
            .expect("无法生成 Windows 应用图标和版本信息");
    }
}
