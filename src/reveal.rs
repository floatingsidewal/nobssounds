//! "Show in folder": open the folder holding a file with that file selected.

use std::path::Path;

pub fn reveal(path: &Path) {
    #[cfg(windows)]
    {
        // The shell API opens the folder with the file selected; `explorer /select`
        // on recent Windows 11 only focuses it, so it is the fallback.
        let p = explorer_path(path);
        std::thread::spawn(move || {
            if !shell_select(&p) {
                // Explorer parses its own command line: `/select,"C:\a b\x.wav"` works, but the
                // `"/select,C:\a b\x.wav"` that Command::arg makes of a path with spaces does
                // not, and Explorer then opens its default folder. So pass the argument raw.
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{p}\"")).spawn();
            }
        });
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Some(d) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(d).spawn();
        }
    }
}

/// The form of `path` that Explorer understands: absolute, backslashed,
/// and without the `\\?\` verbatim prefix that `canonicalize` adds.
#[cfg(windows)]
fn explorer_path(path: &Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

/// Open the folder holding `path` in Explorer with that file selected.
#[cfg(windows)]
fn shell_select(path: &str) -> bool {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    use windows::core::HSTRING;
    unsafe {
        let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let pidl = ILCreateFromPathW(&HSTRING::from(path));
        let ok = !pidl.is_null() && SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        if !pidl.is_null() {
            ILFree(Some(pidl));
        }
        if inited {
            CoUninitialize();
        }
        ok
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::explorer_path;
    use std::path::Path;

    #[test]
    fn explorer_path_forms() {
        assert_eq!(explorer_path(Path::new(r"C:\a b\x.wav")), r"C:\a b\x.wav");
        assert_eq!(explorer_path(Path::new("C:/a b/x.wav")), r"C:\a b\x.wav");
        assert_eq!(explorer_path(Path::new(r"\\?\C:\a b\x.wav")), r"C:\a b\x.wav");
        assert_eq!(explorer_path(Path::new(r"\\?\UNC\srv\share\x.wav")), r"\\srv\share\x.wav");
        let rel = explorer_path(Path::new("x y.wav"));
        assert_eq!(rel, std::env::current_dir().unwrap().join("x y.wav").to_string_lossy());
    }
}
