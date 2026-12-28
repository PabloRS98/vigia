//! Win32 installed applications enumerator (HKLM, HKLM WOW6432Node, HKCU Uninstall keys).

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::{HKEY, RegKey};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Win32App {
    pub key_name: String,
    pub display_name: String,
    pub publisher: String,
    pub version: String,
    pub install_date: String,
    pub estimated_size_bytes: u64,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub is_inno: bool,
    pub scope: String, // "Sistema" | "Usuario"
}

pub fn list_win32_apps() -> Vec<Win32App> {
    let mut apps = Vec::new();
    read_uninstall_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "Sistema",
        &mut apps,
    );
    read_uninstall_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "Sistema",
        &mut apps,
    );
    read_uninstall_key(
        HKEY_CURRENT_USER,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "Usuario",
        &mut apps,
    );
    apps.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
    apps
}

fn read_uninstall_key(hive: HKEY, subkey: &str, scope: &str, out: &mut Vec<Win32App>) {
    let root = RegKey::predef(hive);
    let Ok(parent) = root.open_subkey_with_flags(subkey, KEY_READ) else {
        return;
    };
    for name in parent.enum_keys().flatten() {
        let Ok(key) = parent.open_subkey_with_flags(&name, KEY_READ) else {
            continue;
        };
        let sys_comp: u32 = key.get_value("SystemComponent").unwrap_or(0);
        if sys_comp == 1 {
            continue;
        }
        let release_type: String = key.get_value("ReleaseType").unwrap_or_default();
        let parent_key: String = key.get_value("ParentKeyName").unwrap_or_default();
        if !parent_key.is_empty()
            && (release_type.eq_ignore_ascii_case("Update")
                || release_type.eq_ignore_ascii_case("Hotfix"))
        {
            continue;
        }
        let display_name: String = key.get_value("DisplayName").unwrap_or_default();
        if display_name.trim().is_empty() {
            continue;
        }
        let publisher: String = key.get_value("Publisher").unwrap_or_default();
        let version: String = key.get_value("DisplayVersion").unwrap_or_default();
        let install_date: String = key.get_value("InstallDate").unwrap_or_default();
        let size_kb: u32 = key.get_value("EstimatedSize").unwrap_or(0);
        let install_location: String = key.get_value("InstallLocation").unwrap_or_default();
        let uninstall_string: String = key.get_value("UninstallString").unwrap_or_default();
        let quiet_uninstall_string: String =
            key.get_value("QuietUninstallString").unwrap_or_default();
        let is_inno = key
            .get_value::<String, _>("Inno Setup: App Path")
            .is_ok();

        if uninstall_string.trim().is_empty() && quiet_uninstall_string.trim().is_empty() {
            continue;
        }

        out.push(Win32App {
            key_name: name,
            display_name,
            publisher,
            version,
            install_date,
            estimated_size_bytes: size_kb as u64 * 1024,
            install_location,
            uninstall_string,
            quiet_uninstall_string,
            is_inno,
            scope: scope.to_string(),
        });
    }
}
