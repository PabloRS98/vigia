//! Status evaluation, backup capture, and HKCU apply/revert engine for tweaks.

use crate::core::admin_task::{AdminAction, RegOp, TaskChange};
use crate::core::backup::{BackupEntry, BackupFile, save_backup};
use crate::core::tweaks::{Tweak, TweakOp};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};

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

/// Captures current registry values for the given tweaks into a backup file,
/// applies all HKCU ops directly in-process, and returns the batched HKLM/service/task AdminActions.
pub fn apply_tweaks(tweaks: &[&Tweak], label: &str, enable: bool) -> (Option<BackupFile>, Vec<AdminAction>, usize, usize) {
    let mut backup_entries = Vec::new();
    let mut hkcu_ok = 0usize;
    let mut hkcu_err = 0usize;
    let mut hklm_ops = Vec::new();
    let mut admin_actions = Vec::new();
    let mut task_changes = Vec::new();
    let mut tweak_ids = Vec::new();

    for t in tweaks {
        tweak_ids.push(t.id.clone());
        for op in &t.ops {
            match op {
                TweakOp::Reg {
                    hive,
                    path,
                    name,
                    kind,
                    value,
                    default,
                } => {
                    let prev = read_reg_value(hive, path, name, kind);
                    backup_entries.push(BackupEntry {
                        hive: hive.clone(),
                        path: path.clone(),
                        name: name.clone(),
                        kind: kind.clone(),
                        previous_value: prev,
                    });
                    let target = if enable { Some(value.clone()) } else { default.clone() };
                    if hive.eq_ignore_ascii_case("HKCU") {
                        match write_hkcu_reg(path, name, kind, target.as_ref()) {
                            Ok(()) => hkcu_ok += 1,
                            Err(_) => hkcu_err += 1,
                        }
                    } else {
                        hklm_ops.push(RegOp {
                            path: path.clone(),
                            name: name.clone(),
                            kind: if target.is_some() {
                                kind.clone()
                            } else {
                                "delete".into()
                            },
                            value: target,
                        });
                    }
                }
                TweakOp::RegKey { hive, path, .. } => {
                    if hive.eq_ignore_ascii_case("HKCU") {
                        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
                        let res = if enable {
                            hkcu.create_subkey(path).map(|_| ())
                        } else {
                            hkcu.delete_subkey_all(path)
                        };
                        match res {
                            Ok(()) => hkcu_ok += 1,
                            Err(_) => hkcu_err += 1,
                        }
                    } else {
                        hklm_ops.push(RegOp {
                            path: path.clone(),
                            name: String::new(),
                            kind: if enable { "create_key" } else { "delete_key" }.into(),
                            value: None,
                        });
                    }
                }
                TweakOp::Service { name, start, default } => {
                    admin_actions.push(AdminAction::ServiceStart {
                        name: name.clone(),
                        start: if enable { start.clone() } else { default.clone() },
                    });
                }
                TweakOp::Task { path, enabled } => {
                    task_changes.push(TaskChange {
                        path: path.clone(),
                        enabled: if enable { *enabled } else { !*enabled },
                    });
                }
            }
        }
    }

    if !hklm_ops.is_empty() {
        admin_actions.push(AdminAction::RegOps { ops: hklm_ops });
    }
    if !task_changes.is_empty() {
        admin_actions.push(AdminAction::Tasks { changes: task_changes });
    }

    let backup = if enable && !backup_entries.is_empty() {
        save_backup(label, tweak_ids, backup_entries).ok()
    } else {
        None
    };

    (backup, admin_actions, hkcu_ok, hkcu_err)
}

/// Reverts a saved backup: HKCU directly in-process, HKLM returned as AdminActions.
pub fn revert_backup(backup: &BackupFile) -> (Vec<AdminAction>, usize, usize) {
    let mut hkcu_ok = 0usize;
    let mut hkcu_err = 0usize;
    let mut hklm_ops = Vec::new();

    for e in &backup.entries {
        if e.hive.eq_ignore_ascii_case("HKCU") {
            match write_hkcu_reg(&e.path, &e.name, &e.kind, e.previous_value.as_ref()) {
                Ok(()) => hkcu_ok += 1,
                Err(_) => hkcu_err += 1,
            }
        } else {
            hklm_ops.push(RegOp {
                path: e.path.clone(),
                name: e.name.clone(),
                kind: if e.previous_value.is_some() {
                    e.kind.clone()
                } else {
                    "delete".into()
                },
                value: e.previous_value.clone(),
            });
        }
    }

    let mut admin = Vec::new();
    if !hklm_ops.is_empty() {
        admin.push(AdminAction::RegOps { ops: hklm_ops });
    }
    (admin, hkcu_ok, hkcu_err)
}

fn read_reg_value(hive: &str, path: &str, name: &str, kind: &str) -> Option<serde_json::Value> {
    let root = RegKey::predef(if hive.eq_ignore_ascii_case("HKLM") {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    });
    let key = root.open_subkey_with_flags(path, KEY_READ).ok()?;
    if kind == "dword" {
        let v: u32 = key.get_value(name).ok()?;
        Some(serde_json::json!(v))
    } else {
        let v: String = key.get_value(name).ok()?;
        Some(serde_json::json!(v))
    }
}

fn write_hkcu_reg(path: &str, name: &str, kind: &str, value: Option<&serde_json::Value>) -> std::io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match value {
        Some(val) => {
            let (key, _) = hkcu.create_subkey_with_flags(path, KEY_WRITE)?;
            if kind == "dword" {
                let v = val.as_u64().unwrap_or(0) as u32;
                key.set_value(name, &v)
            } else {
                let v = val.as_str().unwrap_or("");
                key.set_value(name, &v)
            }
        }
        None => {
            if let Ok(key) = hkcu.open_subkey_with_flags(path, KEY_WRITE) {
                let _ = key.delete_value(name);
            }
            Ok(())
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkcu_apply_read_and_delete_on_test_key() {
        let test_path = "SOFTWARE\\Vigia\\Test";
        let val = serde_json::json!(42);
        write_hkcu_reg(test_path, "Answer", "dword", Some(&val)).unwrap();
        assert!(reg_matches("HKCU", test_path, "Answer", "dword", &val));
        let prev = read_reg_value("HKCU", test_path, "Answer", "dword");
        assert_eq!(prev, Some(val));
        write_hkcu_reg(test_path, "Answer", "dword", None).unwrap();
        assert!(read_reg_value("HKCU", test_path, "Answer", "dword").is_none());
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all("SOFTWARE\\Vigia");
    }
}
