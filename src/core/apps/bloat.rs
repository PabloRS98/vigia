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
}
