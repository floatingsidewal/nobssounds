//! Which files are sounds, folder listing, and free file names.

use std::path::{Path, PathBuf};

/// Extensions we open and register for. Symphonia reads most of them; Media
/// Foundation covers WMA, AMR, AC-3 and Opus on Windows.
pub const READ_EXTS: &[&str] = &[
    "mp3", "wav", "wave", "flac", "ogg", "oga", "opus", "m4a", "m4b", "aac", "adts", "aif", "aiff", "aifc", "caf",
    "wma", "amr", "3ga", "ac3", "ec3", "mka", "weba", "mp2", "mpa",
];

pub fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| READ_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

/// Sound files in the same folder, sorted the way Explorer sorts them (roughly).
pub fn siblings(p: &Path) -> Vec<PathBuf> {
    let Some(dir) = p.parent() else { return vec![] };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file() && is_audio(p)).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
    v
}

/// Files, or the sound files directly inside a folder.
pub fn collect(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file() && is_audio(p)).collect();
            v.sort();
            out.extend(v);
        }
    } else {
        out.push(p.to_path_buf());
    }
}

/// `song.mp3` if free, else `song (1).mp3`, `song (2).mp3`...
pub fn free_name(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
    (1..)
        .map(|i| p.with_file_name(format!("{stem} ({i}).{ext}")))
        .find(|c| !c.exists())
        .unwrap()
}

/// Compares with runs of digits as numbers, so "track 2" sorts before "track 10".
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                let mut m = String::new();
                while let Some(c) = x.peek().copied().filter(|c| c.is_ascii_digit()) {
                    n.push(c);
                    x.next();
                }
                while let Some(d) = y.peek().copied().filter(|d| d.is_ascii_digit()) {
                    m.push(d);
                    y.next();
                }
                let o = n.trim_start_matches('0').len().cmp(&m.trim_start_matches('0').len()).then(n.cmp(&m));
                if o.is_ne() {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
