fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "MegaFile Viewer");
        res.set("FileDescription", "MegaFile Viewer");
        res.set("OriginalFilename", "file-viewer.exe");
        if let Err(e) = res.compile() {
            eprintln!("winresource: {e}");
            std::process::exit(1);
        }
    }
}
