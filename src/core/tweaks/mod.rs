//! Tweaks catalog model and JSON loader.

pub mod engine;

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Tweak {
    pub id: String,
    pub category: String, // privacy | performance | interface | customize
    pub group: String,
    pub title: String,
    pub description: String,
    pub risk: String, // safe | moderate | advanced
    pub recommended: bool,
    pub requires: String, // none | restart_explorer | logoff | reboot
    pub ops: Vec<TweakOp>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TweakOp {
    Reg {
        hive: String,
        path: String,
        name: String,
        kind: String, // dword | string
        value: serde_json::Value,
        default: Option<serde_json::Value>,
    },
    RegKey {
        hive: String,
        path: String,
        #[serde(default)]
        default_value: String,
    },
    Service {
        name: String,
        start: String,
        default: String,
    },
    Task {
        path: String,
        enabled: bool,
    },
}

const TWEAKS_JSON: &str = include_str!("../../../assets/tweaks.json");

pub fn load_catalog() -> &'static [Tweak] {
    static CACHE: OnceLock<Vec<Tweak>> = OnceLock::new();
    CACHE.get_or_init(|| {
        serde_json::from_str(TWEAKS_JSON).expect("assets/tweaks.json debe ser válido")
    })
}

#[allow(dead_code)]
pub fn validate_catalog(tweaks: &[Tweak]) -> Result<(), String> {
    let mut ids = HashSet::new();
    for t in tweaks {
        if !ids.insert(&t.id) {
            return Err(format!("ID duplicado: {}", t.id));
        }
        for op in &t.ops {
            if let TweakOp::Reg { path, .. } | TweakOp::RegKey { path, .. } = op {
                let up = path.to_uppercase();
                if up.starts_with("HKCU\\") || up.starts_with("HKLM\\") {
                    return Err(format!("Ruta con hive en {}: {path}", t.id));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_parses_and_is_valid() {
        let tweaks = load_catalog();
        assert!(tweaks.len() >= 20);
        assert!(validate_catalog(tweaks).is_ok());
    }
}
