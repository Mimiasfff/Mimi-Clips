fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=packaging/mimiclip.ico");
        winresource::WindowsResource::new()
            .set_icon("packaging/mimiclip.ico")
            .set("ProductName", "MimiClip")
            .set("FileDescription", "MimiClip game recorder and editor")
            .set("OriginalFilename", "MimiClip.exe")
            .compile()
            .expect("embed Windows resources");
    }
}
