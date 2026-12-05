//! One window: opening a second file hands it to the window that is already
//! open (through a named pipe) instead of starting a second player.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[cfg(windows)]
fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\NoBSSounds-{user}")
}

/// Sends `path` to a running window. True if one took it.
#[cfg(windows)]
pub fn send(path: &Path) -> bool {
    use std::io::Write;
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(pipe_name()) else { return false };
    unsafe {
        // Let the running window come to the front.
        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
    let s = full.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    f.write_all(s.as_bytes()).is_ok()
}

#[cfg(not(windows))]
pub fn send(_: &Path) -> bool {
    false
}

/// Serves the pipe; each path received goes to `tx`, then `wake` runs.
#[cfg(windows)]
pub fn listen(tx: Sender<PathBuf>, wake: impl Fn() + Send + 'static) {
    use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
    use windows::Win32::System::Pipes::*;
    use windows::core::HSTRING;
    let name = HSTRING::from(pipe_name());
    let _ = std::thread::Builder::new().name("pipe".into()).spawn(move || {
        loop {
            unsafe {
                let h = CreateNamedPipeW(
                    &name,
                    PIPE_ACCESS_INBOUND,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    PIPE_UNLIMITED_INSTANCES,
                    0,
                    4096,
                    0,
                    None,
                );
                if h == INVALID_HANDLE_VALUE {
                    return;
                }
                let _ = ConnectNamedPipe(h, None);
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let mut n = 0u32;
                    if ReadFile(h, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 {
                        break;
                    }
                    data.extend_from_slice(&buf[..n as usize]);
                }
                let _ = DisconnectNamedPipe(h);
                let _ = CloseHandle(h);
                if let Ok(s) = String::from_utf8(data) {
                    if !s.is_empty() && tx.send(PathBuf::from(s)).is_ok() {
                        wake();
                    }
                }
            }
        }
    });
}

#[cfg(not(windows))]
pub fn listen(_: Sender<PathBuf>, _: impl Fn() + Send + 'static) {}
