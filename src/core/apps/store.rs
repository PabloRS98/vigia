//! Microsoft Store / UWP package listing via WinRT PackageManager and removal via PowerShell.

use crate::core::apps::bloat::{BloatKind, classify_package};
use crate::core::winutil::{ps_quote, run_powershell};
use windows::ApplicationModel::PackageSignatureKind;
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::HSTRING;

struct ComGuard(bool);
impl ComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Debug, Clone)]
pub struct StoreApp {
    pub name: String,
    pub display_name: String,
    pub full_name: String,
    pub publisher: String,
    pub version: String,
    pub bloat: BloatKind,
}

/// Lists non-framework, non-system Microsoft Store apps for the current user.
pub fn list_store_apps() -> Vec<StoreApp> {
    let _com = ComGuard::init();
    let mut out = Vec::new();
    let Ok(pm) = PackageManager::new() else {
        return out;
    };
    let Ok(packages) = pm.FindPackagesByUserSecurityId(&HSTRING::new()) else {
        return out;
    };
    for pkg in packages {
        if pkg.IsFramework().unwrap_or(false)
            || pkg.IsResourcePackage().unwrap_or(false)
            || pkg.SignatureKind().ok() == Some(PackageSignatureKind::System)
        {
            continue;
        }
        let Ok(id) = pkg.Id() else { continue };
        let name = id.Name().map(|s| s.to_string_lossy()).unwrap_or_default();
        let full_name = id.FullName().map(|s| s.to_string_lossy()).unwrap_or_default();
        let publisher = id
            .Publisher()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let version = id
            .Version()
            .map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision))
            .unwrap_or_default();
        let display_name = pkg
            .DisplayName()
            .map(|s| s.to_string_lossy())
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| name.clone());

        let bloat = classify_package(&name);
        if bloat == BloatKind::Protected {
            continue;
        }

        out.push(StoreApp {
            name,
            display_name,
            full_name,
            publisher,
            version,
            bloat,
        });
    }
    out.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
    out
}

/// Removes Store packages for the current user (no admin required).
pub fn remove_appx_current_user(full_names: &[String]) -> anyhow::Result<()> {
    if full_names.is_empty() {
        return Ok(());
    }
    let mut script = String::new();
    for fn_name in full_names {
        script.push_str(&format!(
            "Remove-AppxPackage -Package {} -ErrorAction SilentlyContinue;\n",
            ps_quote(fn_name)
        ));
    }
    let _ = run_powershell(&script)?;
    Ok(())
}
