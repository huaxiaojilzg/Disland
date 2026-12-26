fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=ui/disland.ico");
        println!("cargo:rerun-if-changed=Cargo.toml");
        winresource::WindowsResource::new()
            .set_icon("ui/disland.ico")
            .set("FileDescription", "Disland · Codex 任务")
            .set("ProductName", "Disland")
            .set("OriginalFilename", "disland.exe")
            .compile()
            .expect("Windows resources require the Windows SDK");
    }
}
