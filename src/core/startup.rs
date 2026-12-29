//! Windows startup items enumerator (Run keys + Startup folders) with StartupApproved status.

use anyhow::{Context, Result};
use std::path::PathBuf;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, RegType};
use winreg::{HKEY, RegKey, RegValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupSource {
    HkcuRun,
    HklmRun,
    HklmRun32,
    HkcuRunOnce,
    HklmRunOnce,
    UserFolder,
    CommonFolder,
}

impl StartupSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::HkcuRun => "Registro (Usuario)",
            Self::HklmRun => "Registro (Sistema)",
            Self::HklmRun32 => "Registro (Sistema 32-bit)",
            Self::HkcuRunOnce => "RunOnce (Usuario)",
            Self::HklmRunOnce => "RunOnce (Sistema)",
            Self::UserFolder => "Carpeta Inicio (Usuario)",
            Self::CommonFolder => "Carpeta Inicio (Todos)",
        }
    }

    pub fn requires_admin(self) -> bool {
        matches!(
            self,
            Self::HklmRun | Self::HklmRun32 | Self::HklmRunOnce | Self::CommonFolder
        )
    }

    fn approved_subkey(self) -> (HKEY, &'static str) {
        match self {
            Self::HkcuRun | Self::HkcuRunOnce => (
                HKEY_CURRENT_USER,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            ),
            Self::HklmRun | Self::HklmRunOnce => (
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            ),
            Self::HklmRun32 => (
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32",
            ),
            Self::UserFolder => (
                HKEY_CURRENT_USER,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
            ),
            Self::CommonFolder => (
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub source: StartupSource,
    pub enabled: bool,
}

/// Parses a `StartupApproved` REG_BINARY value: even first byte = enabled, odd = disabled.
pub fn is_approved_enabled(bytes: &[u8]) -> bool {
    match bytes.first() {
        Some(&b) => b % 2 == 0,
        None => true,
    }
}

/// Builds the 12-byte `StartupApproved` payload for enabling or disabling an entry.
pub fn approved_payload(enabled: bool) -> Vec<u8> {
    if enabled {
        vec![0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    } else {
        vec![0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    }
}

/// Lists all startup items from Run keys and Startup folders.
pub fn list_startup_items() -> Vec<StartupItem> {
    let mut items = Vec::new();

    read_run_key(
        HKEY_CURRENT_USER,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        StartupSource::HkcuRun,
        &mut items,
    );
    read_run_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        StartupSource::HklmRun,
        &mut items,
    );
    read_run_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run",
        StartupSource::HklmRun32,
        &mut items,
    );
    read_run_key(
        HKEY_CURRENT_USER,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        StartupSource::HkcuRunOnce,
        &mut items,
    );
    read_run_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        StartupSource::HklmRunOnce,
        &mut items,
    );

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata)
            .join("Microsoft\\Windows\\Start Menu\\Programs\\Startup");
        read_startup_folder(&dir, StartupSource::UserFolder, &mut items);
    }
    if let Some(progdata) = std::env::var_os("ProgramData") {
        let dir = PathBuf::from(progdata)
            .join("Microsoft\\Windows\\Start Menu\\Programs\\StartUp");
        read_startup_folder(&dir, StartupSource::CommonFolder, &mut items);
    }

    items.sort_by_key(|a| a.name.to_lowercase());
    items
}

fn read_approved(source: StartupSource, name: &str) -> bool {
    let (hive, subkey) = source.approved_subkey();
    let root = RegKey::predef(hive);
    let Ok(key) = root.open_subkey_with_flags(subkey, KEY_READ) else {
        return true;
    };
    let Ok(val) = key.get_raw_value(name) else {
        return true;
    };
    is_approved_enabled(&val.bytes)
}

fn read_run_key(hive: HKEY, subkey: &str, source: StartupSource, out: &mut Vec<StartupItem>) {
    let root = RegKey::predef(hive);
    let Ok(key) = root.open_subkey_with_flags(subkey, KEY_READ) else {
        return;
    };
    for (name, val) in key.enum_values().flatten() {
        let command = String::from_utf16_lossy(
            &val.bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<u16>>(),
        )
        .trim_end_matches('\0')
        .to_string();
        let enabled = read_approved(source, &name);
        out.push(StartupItem {
            name,
            command,
            source,
            enabled,
        });
    }
}

fn read_startup_folder(dir: &PathBuf, source: StartupSource, out: &mut Vec<StartupItem>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if fname.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let enabled = read_approved(source, fname);
        out.push(StartupItem {
            name: fname.to_string(),
            command: path.to_string_lossy().to_string(),
            source,
            enabled,
        });
    }
}

/// Toggles an HKCU startup item directly in the current (non-elevated) process.
pub fn toggle_hkcu(source: StartupSource, name: &str, enabled: bool) -> Result<()> {
    let (hive, subkey) = source.approved_subkey();
    let root = RegKey::predef(hive);
    let (key, _) = root
        .create_subkey_with_flags(subkey, KEY_WRITE)
        .context("No se pudo abrir StartupApproved")?;
    let val = RegValue {
        vtype: RegType::REG_BINARY,
        bytes: approved_payload(enabled).into(),
    };
    key.set_raw_value(name, &val)
        .context("No se pudo actualizar el estado de arranque")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_byte_parsing() {
        assert!(is_approved_enabled(&[]));
        assert!(is_approved_enabled(&[0x02, 0, 0, 0]));
        assert!(is_approved_enabled(&[0x00, 0, 0, 0]));
        assert!(is_approved_enabled(&[0x06, 0, 0, 0]));
        assert!(!is_approved_enabled(&[0x03, 0, 0, 0]));
        assert!(!is_approved_enabled(&[0x01, 0, 0, 0]));
        assert!(!is_approved_enabled(&[0x07, 0, 0, 0]));
    }
}
