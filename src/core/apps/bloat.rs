//! Bloatware and protected-package classification backed by assets/bloatware.json.

use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
struct BloatLists {
    recommended: Vec<String>,
    recommended_prefixes: Vec<String>,
    optional_prefixes: Vec<String>,
    protected: Vec<String>,
    protected_prefixes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BloatKind {
    Protected,
    Recommended,
    Optional,
    Normal,
}

const BLOAT_JSON: &str = include_str!("../../../assets/bloatware.json");

fn lists() -> &'static BloatLists {
    static CACHE: OnceLock<BloatLists> = OnceLock::new();
    CACHE.get_or_init(|| serde_json::from_str(BLOAT_JSON).expect("assets/bloatware.json debe ser válido"))
}

pub fn classify_package(name: &str) -> BloatKind {
    let l = lists();
    if l.protected.iter().any(|p| p.eq_ignore_ascii_case(name))
        || l.protected_prefixes
            .iter()
            .any(|p| name.to_ascii_lowercase().starts_with(&p.to_ascii_lowercase()))
    {
        return BloatKind::Protected;
    }
    if l.recommended.iter().any(|p| p.eq_ignore_ascii_case(name))
        || l.recommended_prefixes
            .iter()
            .any(|p| name.to_ascii_lowercase().starts_with(&p.to_ascii_lowercase()))
    {
        return BloatKind::Recommended;
    }
    if l.optional_prefixes
        .iter()
        .any(|p| name.to_ascii_lowercase().starts_with(&p.to_ascii_lowercase()))
    {
        return BloatKind::Optional;
    }
    BloatKind::Normal
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyLevel {
    Safe,
    Caution,
    Critical,
}

impl SafetyLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Safe => "Segura",
            Self::Caution => "Precaución",
            Self::Critical => "Crítica",
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Caution => "caution",
            Self::Critical => "critical",
        }
    }
}

/// Evaluates whether a Win32 application is safe to uninstall without breaking Windows or other apps.
pub fn classify_win32_safety(
    name: &str,
    publisher: &str,
    install_location: &str,
) -> (SafetyLevel, &'static str) {
    let n = name.to_ascii_lowercase();
    let p = publisher.to_ascii_lowercase();
    let loc = install_location.to_ascii_lowercase();

    const CRITICAL_TOKENS: &[&str] = &[
        "visual c++",
        "vcredist",
        "redistributable",
        "directx",
        ".net framework",
        ".net runtime",
        ".net desktop runtime",
        "windows desktop runtime",
        "webview2",
        "windows driver package",
        "nvidia graphics driver",
        "nvidia display driver",
        "nvidia physx",
        "amd chipset",
        "amd display driver",
        "amd software",
        "intel graphics",
        "intel chipset",
        "realtek high definition audio",
        "realtek audio",
        "vulkan runtime",
        "openal",
        "microsoft update health",
        "windows sdk",
    ];
    if CRITICAL_TOKENS.iter().any(|t| n.contains(t))
        || loc.contains("\\windows\\system32")
    {
        return (
            SafetyLevel::Critical,
            "Runtime, controlador o componente crítico: desinstalarlo puede romper otros programas o Windows.",
        );
    }

    const CAUTION_TOKENS: &[&str] = &[
        "antivirus",
        "defender",
        "adguard",
        "bitdefender",
        "kaspersky",
        "malwarebytes",
        "norton",
        "avast",
        "eset",
        "easy anti-cheat",
        "battleye",
        "vanguard",
        "steamworks",
        "epic online services",
        "cuda",
        "git",
        "python",
        "node.js",
        "rust",
        "java ",
        "jdk",
        "docker",
        "virtualbox",
        "vmware",
        "wsl",
        "windows subsystem",
        "7-zip",
        "openssl",
    ];
    if CAUTION_TOKENS.iter().any(|t| n.contains(t))
        || (p.contains("microsoft") && !n.contains("game") && !n.contains("solitaire"))
    {
        return (
            SafetyLevel::Caution,
            "Herramienta de sistema, seguridad o desarrollo: comprueba que ningún otro programa dependa de ella.",
        );
    }

    (
        SafetyLevel::Safe,
        "Aplicación de usuario estándar: en principio es segura de desinstalar si ya no la usas.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloat_and_protected_classification() {
        assert_eq!(classify_package("Microsoft.WindowsStore"), BloatKind::Protected);
        assert_eq!(classify_package("Microsoft.VCLibs.140.00"), BloatKind::Protected);
        assert_eq!(classify_package("Microsoft.BingNews"), BloatKind::Recommended);
        assert_eq!(classify_package("king.com.CandyCrushSaga"), BloatKind::Recommended);
        assert_eq!(classify_package("Microsoft.XboxApp"), BloatKind::Optional);
        assert_eq!(classify_package("Vendor.MyTool"), BloatKind::Normal);
    }

    #[test]
    fn win32_safety_classification() {
        assert_eq!(
            classify_win32_safety("Microsoft Visual C++ 2015-2022 Redistributable", "Microsoft", "").0,
            SafetyLevel::Critical
        );
        assert_eq!(
            classify_win32_safety("Git", "The Git Development Community", "").0,
            SafetyLevel::Caution
        );
        assert_eq!(
            classify_win32_safety("Spotify", "Spotify AB", "").0,
            SafetyLevel::Safe
        );
    }
}
