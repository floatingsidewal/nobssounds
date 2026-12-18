#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! NoBSSounds (`nbs`): play a sound file, convert it in one click. No dialogs, no nagging.

mod app;
mod appicon;
mod decode;
mod export;
mod formats;
#[cfg(windows)]
mod mf;
mod player;
#[cfg(windows)]
mod preview;
mod register;
mod titlebar;
mod reveal;
mod single;
mod wave;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first() {
        let f = first.to_ascii_lowercase();
        // COM starts us with -Embedding to serve the Explorer / Peek preview.
        if f == "-embedding" || f == "/embedding" {
            #[cfg(windows)]
            preview::serve();
            return;
        }
        if f.starts_with("--") || f == "-h" {
            attach_console();
            std::process::exit(cli(&args));
        }
    }
    let path = args.first().map(PathBuf::from);
    if let Some(p) = &path {
        if single::send(p) {
            return; // an open window took it
        }
    }
    if let Err(e) = app::run(path) {
        eprintln!("{e}");
    }
}

fn cli(args: &[String]) -> i32 {
    match args[0].as_str() {
        "--convert" if args.len() >= 3 => {
            let Some(fmt) = export::Fmt::parse(&args[1]) else {
                eprintln!("unknown format {}", args[1]);
                return 2;
            };
            let mut files = Vec::new();
            for a in &args[2..] {
                formats::collect(&PathBuf::from(a), &mut files);
            }
            let mut failed = 0;
            for f in files {
                if export::same_format(&f, fmt) {
                    continue;
                }
                // The command line never overwrites: it picks a free name instead.
                let dest = formats::free_name(&export::target(&f, fmt));
                match export::export(&f, fmt, &dest, &mut |_| {}) {
                    Ok(()) => println!("{}", dest.display()),
                    Err(e) => {
                        eprintln!("{}: {e}", f.display());
                        failed += 1;
                    }
                }
            }
            if failed > 0 { 1 } else { 0 }
        }
        "--register" => report(register::register()),
        "--unregister" => report(register::unregister()),
        _ => {
            println!(
                "nbs file                          play\n\
                 nbs --convert mp3|m4a|wav|flac|ogg <files or folders>\n\
                 nbs --register | --unregister"
            );
            0
        }
    }
}

fn report(r: anyhow::Result<String>) -> i32 {
    match r {
        Ok(m) => {
            println!("{m}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// The release build has no console window; borrow the parent's for CLI output.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
