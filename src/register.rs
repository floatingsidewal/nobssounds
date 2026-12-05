//! "Register locally": install a copy of nbs, offer it as the default sound
//! player, add "Convert with NoBSSounds" to Explorer, and register the preview
//! handler that PowerToys Peek (spacebar) and the Explorer preview pane use.
//! Everything is per-user (HKCU); Unregister removes all of it.

use anyhow::Result;

#[cfg(windows)]
pub use win::{register, unregister};

#[cfg(not(windows))]
pub fn register() -> Result<String> {
    anyhow::bail!("Registering is supported on Windows")
}
#[cfg(not(windows))]
pub fn unregister() -> Result<String> {
    anyhow::bail!("Registering is supported on Windows")
}

/// The preview handler's COM class.
pub const PREVIEW_CLSID: &str = "{6E0B5A1C-4F2D-4B8E-9C3A-2D7F1B5E8A41}";

#[cfg(windows)]
mod win {
    use super::*;
    use crate::export::Fmt;
    use crate::formats::READ_EXTS;
    use std::path::PathBuf;
    use winreg::RegKey;
    use winreg::enums::*;

    const PROGID: &str = "NoBSSounds.Audio";
    const APP: &str = "NoBSSounds";
    const MENU: &str = "NoBSSounds.Menu";
    const MENU_BG: &str = "NoBSSounds.MenuBg";
    /// The shell's key for preview handlers.
    const PREVIEW_KEY: &str = "shellex\\{8895b1c6-b41f-4c1c-a562-0d564250836f}";

    fn install_dir() -> Result<PathBuf> {
        Ok(PathBuf::from(std::env::var("LOCALAPPDATA")?).join("Programs").join("NoBSSounds"))
    }

    pub fn register() -> Result<String> {
        let src = std::env::current_exe()?;
        let dir = install_dir()?;
        std::fs::create_dir_all(&dir)?;
        // A copy installed by winget is registered where it is, so `winget upgrade`
        // updates the registered app. Anything else (a download) is copied in.
        let managed = src.to_string_lossy().to_lowercase().contains("\\winget\\");
        let exe = if managed { src.clone() } else { dir.join("nbs.exe") };
        let same = std::fs::canonicalize(&src).ok() == std::fs::canonicalize(&exe).ok();
        if !same {
            if exe.exists() {
                // A running exe can be renamed but not overwritten.
                let old = dir.join("nbs.old.exe");
                let _ = std::fs::remove_file(&old);
                let _ = std::fs::rename(&exe, &old);
            }
            std::fs::copy(&src, &exe)?;
        }
        let ico = dir.join("nbs.ico");
        std::fs::write(&ico, crate::appicon::ICO)?;
        let exe_s = exe.display().to_string();
        let ico_s = ico.display().to_string();
        let open_cmd = format!("\"{exe_s}\" \"%1\"");

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (classes, _) = hkcu.create_subkey("Software\\Classes")?;

        // The preview handler: a COM class served by nbs.exe itself (COM starts
        // it with -Embedding, out of process, which is what Peek asks for).
        let (clsid, _) = classes.create_subkey(format!("CLSID\\{PREVIEW_CLSID}"))?;
        clsid.set_value("", &"NoBSSounds preview")?;
        clsid.set_value("DisplayName", &"NoBSSounds preview")?;
        clsid.create_subkey("LocalServer32")?.0.set_value("", &format!("\"{exe_s}\""))?;
        hkcu.create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\PreviewHandlers")?
            .0
            .set_value(PREVIEW_CLSID, &"NoBSSounds preview")?;

        let (pk, _) = classes.create_subkey(PROGID)?;
        pk.set_value("", &"Sound (NoBSSounds)")?;
        pk.set_value("FriendlyTypeName", &"Sound")?;
        pk.create_subkey("DefaultIcon")?.0.set_value("", &ico_s)?;
        pk.create_subkey("shell\\open\\command")?.0.set_value("", &open_cmd)?;
        pk.create_subkey("shell\\play\\command")?.0.set_value("", &open_cmd)?;
        pk.create_subkey(PREVIEW_KEY)?.0.set_value("", &PREVIEW_CLSID)?;

        let (app, _) = classes.create_subkey("Applications\\nbs.exe")?;
        app.set_value("FriendlyAppName", &APP)?;
        app.create_subkey("DefaultIcon")?.0.set_value("", &ico_s)?;
        app.create_subkey("shell\\open\\command")?.0.set_value("", &open_cmd)?;
        let (types, _) = app.create_subkey("SupportedTypes")?;

        let (cap, _) = hkcu.create_subkey("Software\\NoBSSounds\\Capabilities")?;
        cap.set_value("ApplicationName", &APP)?;
        cap.set_value("ApplicationDescription", &"A simple sound player and one-click converter.")?;
        cap.set_value("ApplicationIcon", &ico_s)?;
        let (fa, _) = cap.create_subkey("FileAssociations")?;

        for ext in READ_EXTS {
            let e = format!(".{ext}");
            classes.create_subkey(format!("{e}\\OpenWithProgids"))?.0.set_value(PROGID, &"")?;
            types.set_value(&e, &"")?;
            fa.set_value(&e, &PROGID)?;
            // Preview: both where Peek and Explorer look it up.
            classes.create_subkey(format!("{e}\\{PREVIEW_KEY}"))?.0.set_value("", &PREVIEW_CLSID)?;
            classes
                .create_subkey(format!("SystemFileAssociations\\{e}\\{PREVIEW_KEY}"))?
                .0
                .set_value("", &PREVIEW_CLSID)?;
            let (v, _) = classes.create_subkey(format!("SystemFileAssociations\\{e}\\shell\\NoBSSounds"))?;
            v.set_value("MUIVerb", &"Convert with NoBSSounds")?;
            v.set_value("Icon", &ico_s)?;
            v.set_value("MultiSelectModel", &"Player")?;
            v.set_value("ExtendedSubCommandsKey", &MENU)?;
        }
        hkcu.create_subkey("Software\\RegisteredApplications")?
            .0
            .set_value(APP, &"Software\\NoBSSounds\\Capabilities")?;

        for (key, arg) in [(MENU, "%1"), (MENU_BG, "%V")] {
            let _ = classes.delete_subkey_all(key);
            for (i, f) in Fmt::ALL.iter().enumerate() {
                let (k, _) = classes.create_subkey(format!("{key}\\shell\\{i:02}{}", f.ext()))?;
                k.set_value("MUIVerb", &format!("To {}", f.label()))?;
                k.create_subkey("command")?
                    .0
                    .set_value("", &format!("\"{exe_s}\" --convert {} \"{arg}\"", f.ext()))?;
            }
        }
        for (path, menu, label) in [
            ("Directory\\shell\\NoBSSounds", MENU, "Convert sounds with NoBSSounds"),
            ("Directory\\Background\\shell\\NoBSSounds", MENU_BG, "Convert sounds here with NoBSSounds"),
        ] {
            let (k, _) = classes.create_subkey(path)?;
            k.set_value("MUIVerb", &label)?;
            k.set_value("Icon", &ico_s)?;
            k.set_value("ExtendedSubCommandsKey", &menu)?;
        }

        notify();
        let _ = std::process::Command::new("explorer.exe")
            .arg("ms-settings:defaultapps?registeredAppUser=NoBSSounds")
            .spawn();
        Ok(format!(
            "Installed to {exe_s}. Settings is open: click \"Set default\" there to make NoBSSounds your player."
        ))
    }

    pub fn unregister() -> Result<String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let classes = hkcu.open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS)?;
        for k in [
            PROGID.to_string(),
            "Applications\\nbs.exe".into(),
            MENU.into(),
            MENU_BG.into(),
            "Directory\\shell\\NoBSSounds".into(),
            "Directory\\Background\\shell\\NoBSSounds".into(),
            format!("CLSID\\{PREVIEW_CLSID}"),
        ] {
            let _ = classes.delete_subkey_all(k);
        }
        for ext in READ_EXTS {
            let e = format!(".{ext}");
            if let Ok(k) = classes.open_subkey_with_flags(format!("{e}\\OpenWithProgids"), KEY_ALL_ACCESS) {
                let _ = k.delete_value(PROGID);
            }
            for p in [format!("{e}\\{PREVIEW_KEY}"), format!("SystemFileAssociations\\{e}\\{PREVIEW_KEY}")] {
                // Only remove the preview registration if it is still ours.
                let ours = classes
                    .open_subkey(&p)
                    .and_then(|k| k.get_value::<String, _>(""))
                    .map(|v| v.eq_ignore_ascii_case(PREVIEW_CLSID))
                    .unwrap_or(false);
                if ours {
                    let _ = classes.delete_subkey_all(&p);
                }
            }
            let _ = classes.delete_subkey_all(format!("SystemFileAssociations\\{e}\\shell\\NoBSSounds"));
        }
        if let Ok(k) = hkcu.open_subkey_with_flags(
            "Software\\Microsoft\\Windows\\CurrentVersion\\PreviewHandlers",
            KEY_ALL_ACCESS,
        ) {
            let _ = k.delete_value(PREVIEW_CLSID);
        }
        let _ = hkcu.delete_subkey_all("Software\\NoBSSounds");
        if let Ok(k) = hkcu.open_subkey_with_flags("Software\\RegisteredApplications", KEY_ALL_ACCESS) {
            let _ = k.delete_value(APP);
        }
        notify();
        Ok("NoBSSounds is no longer registered. The installed copy stays in your local Programs folder.".into())
    }

    fn notify() {
        use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
}
