//! Win32 installed applications enumerator (HKLM, HKLM WOW6432Node, HKCU Uninstall keys).

use chrono::NaiveDate;
use std::path::Path;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::{HKEY, RegKey};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Win32App {
    /// Composite unique ID (`HKLM64\<key>`, `HKLM32\<key>`, or `HKCU\<key>`).
    pub id: String,
    pub key_name: String,
    pub display_name: String,
    pub publisher: String,
    pub version: String,
    pub install_date: String,
    pub days_since_use: Option<i64>,
    pub last_used_label: String,
    pub estimated_size_bytes: u64,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub is_inno: bool,
    pub installer_type: String, // "MSI" | "Inno" | "NSIS" | "Win32"
    pub is_orphan: bool,
    pub reg_key_path: String,
    pub scope: String, // "Sistema" | "Usuario"
}

pub fn list_win32_apps() -> Vec<Win32App> {
    let mut apps = Vec::new();
    read_uninstall_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKLM64",
        "Sistema",
        &mut apps,
    );
    read_uninstall_key(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKLM32",
        "Sistema",
        &mut apps,
    );
    read_uninstall_key(
        HKEY_CURRENT_USER,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKCU",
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

fn read_uninstall_key(
    hive: HKEY,
    subkey: &str,
    hive_tag: &str,
    scope: &str,
    out: &mut Vec<Win32App>,
) {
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

        let days_since_use = estimate_days_since_use(&install_location, &install_date);
        let last_used_label = format_age(days_since_use);
        let uninst_low = uninstall_string.to_ascii_lowercase();
        let installer_type = if uninst_low.contains("msiexec") {
            "MSI"
        } else if is_inno || uninst_low.contains("unins000.exe") || uninst_low.contains("unins001.exe") {
            "Inno"
        } else if uninst_low.contains("uninst.exe") || uninst_low.contains("uninstall.exe") {
            "NSIS"
        } else {
            "Win32"
        }
        .to_string();
        let trimmed_loc = install_location.trim().trim_matches('"');
        let uninst_exe_opt = extract_uninstall_exe(&uninstall_string);
        let uninst_exe_exists = uninst_exe_opt
            .as_deref()
            .map(|p| Path::new(p).exists())
            .unwrap_or(false);
        let is_orphan = (!trimmed_loc.is_empty() && !Path::new(trimmed_loc).exists() && !uninst_exe_exists)
            || (uninst_exe_opt.is_some() && !uninst_exe_exists);
        let hive_name = match hive_tag {
            "HKCU" => "HKEY_CURRENT_USER",
            _ => "HKEY_LOCAL_MACHINE",
        };
        let reg_key_path = format!("{hive_name}\\{subkey}\\{name}");

        out.push(Win32App {
            id: format!("{hive_tag}\\{name}"),
            key_name: name,
            display_name,
            publisher,
            version,
            install_date,
            days_since_use,
            last_used_label,
            estimated_size_bytes: size_kb as u64 * 1024,
            install_location,
            uninstall_string,
            quiet_uninstall_string,
            is_inno,
            installer_type,
            is_orphan,
            reg_key_path,
            scope: scope.to_string(),
        });
    }
}

/// Extracts the executable path from a Windows UninstallString (handles quoted and unquoted paths).
fn extract_uninstall_exe(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(rest[..end].to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(pos) = lower.find(".exe") {
        return Some(trimmed[..pos + 4].to_string());
    }
    None
}

fn estimate_days_since_use(install_location: &str, install_date: &str) -> Option<i64> {
    // 1) Try most recent executable/file access or modification time in InstallLocation (shallow).
    if !install_location.trim().is_empty() {
        let dir = Path::new(install_location.trim().trim_matches('"'));
        if dir.is_dir()
            && let Ok(rd) = std::fs::read_dir(dir)
        {
            let mut newest_secs: Option<u64> = None;
            for entry in rd.flatten().take(40) {
                if let Ok(meta) = entry.metadata()
                    && let Ok(t) = meta.accessed().or_else(|_| meta.modified())
                    && let Ok(elapsed) = t.elapsed()
                {
                    let secs = elapsed.as_secs();
                    newest_secs = Some(newest_secs.map_or(secs, |cur| cur.min(secs)));
                }
            }
            if let Some(secs) = newest_secs {
                return Some((secs / 86_400) as i64);
            }
        }
    }

    // 2) Fallback to InstallDate (YYYYMMDD).
    if install_date.len() == 8
        && let Ok(d) = NaiveDate::parse_from_str(install_date, "%Y%m%d")
    {
        let today = chrono::Local::now().date_naive();
        return Some((today - d).num_days().max(0));
    }
    None
}

pub fn format_age(days: Option<i64>) -> String {
    let Some(d) = days else {
        return "—".into();
    };
    if d <= 1 {
        "Reciente".into()
    } else if d < 30 {
        format!("Hace {d} días")
    } else if d < 365 {
        let m = d / 30;
        if m == 1 {
            "Hace 1 mes".into()
        } else {
            format!("Hace {m} meses")
        }
    } else {
        let y = d / 365;
        if y == 1 {
            "Hace 1 año".into()
        } else {
            format!("Hace {y} años")
        }
    }
}
