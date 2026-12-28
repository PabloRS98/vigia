//! Read-only status evaluation for tweaks and safe registry helpers.

use crate::core::tweaks::{Tweak, TweakOp};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweakStatus {
    Applied,
    Partial,
    NotApplied,
}

impl TweakStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Applied => "Aplicado",
            Self::Partial => "Parcial",
            Self::NotApplied => "No aplicado",
        }
    }
}

pub fn tweak_requires_admin(t: &Tweak) -> bool {
    t.ops.iter().any(|op| match op {
        TweakOp::Reg { hive, .. } | TweakOp::RegKey { hive, .. } => hive.eq_ignore_ascii_case("HKLM"),
        TweakOp::Service { .. } | TweakOp::Task { .. } => true,
    })
}

/// Evaluates whether a tweak's registry operations are currently applied (read-only).
pub fn evaluate_status(t: &Tweak) -> TweakStatus {
    let mut checked = 0usize;
    let mut matched = 0usize;

    for op in &t.ops {
        match op {
            TweakOp::Reg {
                hive,
                path,
                name,
                kind,
                value,
                ..
            } => {
                checked += 1;
                if reg_matches(hive, path, name, kind, value) {
                    matched += 1;
                }
            }
            TweakOp::RegKey { hive, path, .. } => {
                checked += 1;
                let root = RegKey::predef(if hive.eq_ignore_ascii_case("HKLM") {
                    HKEY_LOCAL_MACHINE
                } else {
                    HKEY_CURRENT_USER
                });
                if root.open_subkey_with_flags(path, KEY_READ).is_ok() {
                    matched += 1;
                }
            }
            // Service and scheduled task checks are deferred to keep UI refresh fast.
            TweakOp::Service { .. } | TweakOp::Task { .. } => {}
        }
    }

    if checked == 0 || matched == 0 {
        TweakStatus::NotApplied
    } else if matched == checked {
        TweakStatus::Applied
    } else {
        TweakStatus::Partial
    }
}

fn reg_matches(hive: &str, path: &str, name: &str, kind: &str, expected: &serde_json::Value) -> bool {
    let root = RegKey::predef(if hive.eq_ignore_ascii_case("HKLM") {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    });
    let Ok(key) = root.open_subkey_with_flags(path, KEY_READ) else {
        return false;
    };
    if kind == "dword" {
        let Ok(v) = key.get_value::<u32, _>(name) else {
            return false;
        };
        expected.as_u64() == Some(v as u64)
    } else {
        let Ok(v) = key.get_value::<String, _>(name) else {
            return false;
        };
        expected.as_str() == Some(v.as_str())
    }
}
