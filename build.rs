// Embeds the app icon and version info into nbs.exe on Windows.
fn main() {
    println!("cargo:rerun-if-changed=assets/nbs.ico");
    #[cfg(windows)]
    {
        if std::path::Path::new("assets/nbs.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/nbs.ico");
            res.set("ProductName", "NoBSSounds");
            res.set("FileDescription", "NoBSSounds");
            if let Err(e) = res.compile() {
                println!("cargo:warning=icon not embedded: {e}");
            }
        }
    }
}
