//! Static Windows system information read from the registry.

use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

/// Reads Windows edition/version string (e.g. "Windows 11 Pro 24H2 (compilación 26340)").
pub fn windows_version() -> String {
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
}
