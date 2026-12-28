//! Static Windows system and hardware info (cached to avoid registry/subprocess overhead).

use crate::core::winutil::run_powershell;
use std::sync::OnceLock;
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

/// Reads Windows edition/version string (cached).
pub fn windows_version() -> &'static str {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE.get_or_init(|| {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let Ok(key) = hklm.open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion") else {
            return "Windows".to_string();
        };

        let product: String = key
            .get_value("ProductName")
            .unwrap_or_else(|_| "Windows".into());
        let display: String = key.get_value("DisplayVersion").unwrap_or_default();
        let build: String = key.get_value("CurrentBuildNumber").unwrap_or_default();

        let product = if build.parse::<u32>().unwrap_or(0) >= 22000 {
            product.replace("Windows 10", "Windows 11")
        } else {
            product
        };

        if display.is_empty() && build.is_empty() {
            product
        } else if display.is_empty() {
            format!("{product} (compilación {build})")
        } else {
            format!("{product} {display} (compilación {build})")
        }
    })
}

/// Best-effort CPU architecture label.
pub fn cpu_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64 (64 bits)",
        "aarch64" => "ARM64 (64 bits)",
        other => other,
    }
}

/// Best-effort CPU thermal zone reading via Windows ACPI WMI (returns None without admin/support).
pub fn try_read_cpu_temp_celsius() -> Option<f32> {
    let out = run_powershell(
        "try { $t = Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction Stop | Select-Object -First 1 -ExpandProperty CurrentTemperature; if ($t) { [math]::Round(($t / 10) - 273.15, 1) } } catch {}",
    )
    .ok()?;
    let val: f32 = out.trim().replace(',', ".").parse().ok()?;
    if (10.0..=125.0).contains(&val) {
        Some(val)
    } else {
        None
    }
}
