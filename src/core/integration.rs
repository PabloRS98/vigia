//! Windows integration helpers: autostart (HKCU Run) and installed-path check for Task Manager replacement.

use anyhow::{Context, Result};
use std::path::PathBuf;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

const RUN_KEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "Vigia";

/// Expected installed executable path under `%LOCALAPPDATA%\Programs\Vigia\vigia.exe`.
pub fn expected_install_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join("Vigia").join("vigia.exe")
}

/// Returns true only when running from the installed location (never from `target\`).
pub fn is_installed_exe() -> bool {
    let Ok(cur) = std::env::current_exe() else {
        return false;
    };
    let s = cur.to_string_lossy().to_ascii_lowercase();
    !s.contains("\\target\\") && cur == expected_install_path()
}

pub fn is_autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_READ) else {
        return false;
    };
    key.get_value::<String, _>(VALUE_NAME).is_ok()
}

pub fn set_autostart(enable: bool) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey_with_flags(RUN_KEY, KEY_WRITE)
        .context("No se pudo abrir la clave de inicio de Windows")?;
    if enable {
        let exe = std::env::current_exe()?;
        key.set_value(VALUE_NAME, &format!("\"{}\"", exe.display()))?;
    } else {
        let _ = key.delete_value(VALUE_NAME);
    }
    Ok(())
}
