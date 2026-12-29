//! Status evaluation, backup capture, and safe HKCU apply/revert engine for tweaks.
//! Mutations are planned first (`plan_tweaks`) and HKCU + backup are committed only after
//! UAC elevation succeeds (`commit_hkcu_and_backup`).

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

#[derive(Debug, Clone)]
pub enum HkcuOp {
    Reg {
        path: String,
        name: String,
        kind: String,
        target: Option<serde_json::Value>,
    },
    RegKey {
        path: String,
        create: bool,
    },
}

#[derive(Debug, Clone)]
pub struct TweakPlan {
    pub label: String,
    pub enable: bool,
    pub tweak_ids: Vec<String>,
    pub backup_entries: Vec<BackupEntry>,
    pub hkcu_ops: Vec<HkcuOp>,
    pub admin_actions: Vec<AdminAction>,
}

pub fn tweak_requires_admin(t: &Tweak) -> bool {
    t.ops.iter().any(|op| match op {
        TweakOp::Reg { hive, .. } | TweakOp::RegKey { hive, .. } => {
            hive.eq_ignore_ascii_case("HKLM")
        }
        TweakOp::Service { .. } | TweakOp::Task { .. } => true,
    })
}

/// Evaluates whether a tweak's registry and service operations are currently applied (read-only).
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
            TweakOp::Service { name, start, .. } => {
                if let Some(cur) = read_service_start_mode(name) {
                    checked += 1;
                    let target = normalize_start_mode(start);
                    if cur == target {
                        matched += 1;
                    }
                }
            }
            TweakOp::Task { .. } => {}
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

/// Captures current state into a `TweakPlan` without mutating the system.
pub fn plan_tweaks(tweaks: &[&Tweak], label: &str, enable: bool) -> TweakPlan {
    let mut backup_entries = Vec::new();
    let mut hkcu_ops = Vec::new();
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
                        entry_kind: "reg".into(),
                        hive: hive.clone(),
                        path: path.clone(),
                        name: name.clone(),
                        kind: kind.clone(),
                        previous_value: prev,
                    });
                    let target = if enable {
                        Some(value.clone())
                    } else {
                        default.clone()
                    };
                    if hive.eq_ignore_ascii_case("HKCU") {
                        hkcu_ops.push(HkcuOp::Reg {
                            path: path.clone(),
                            name: name.clone(),
                            kind: kind.clone(),
                            target,
                        });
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
                    let root = RegKey::predef(if hive.eq_ignore_ascii_case("HKLM") {
                        HKEY_LOCAL_MACHINE
                    } else {
                        HKEY_CURRENT_USER
                    });
                    let existed = root.open_subkey_with_flags(path, KEY_READ).is_ok();
                    backup_entries.push(BackupEntry {
                        entry_kind: "reg_key".into(),
                        hive: hive.clone(),
                        path: path.clone(),
                        name: String::new(),
                        kind: "key".into(),
                        previous_value: Some(serde_json::json!(existed)),
                    });
                    if hive.eq_ignore_ascii_case("HKCU") {
                        hkcu_ops.push(HkcuOp::RegKey {
                            path: path.clone(),
                            create: enable,
                        });
                    } else {
                        hklm_ops.push(RegOp {
                            path: path.clone(),
                            name: String::new(),
                            kind: if enable { "create_key" } else { "delete_key" }.into(),
                            value: None,
                        });
                    }
                }
                TweakOp::Service {
                    name,
                    start,
                    default,
                } => {
                    let prev = read_service_start_mode(name).unwrap_or(default.as_str());
                    backup_entries.push(BackupEntry {
                        entry_kind: "service".into(),
                        hive: "HKLM".into(),
                        path: String::new(),
                        name: name.clone(),
                        kind: "service".into(),
                        previous_value: Some(serde_json::json!(prev)),
                    });
                    admin_actions.push(AdminAction::ServiceStart {
                        name: name.clone(),
                        start: if enable { start.clone() } else { default.clone() },
                    });
                }
                TweakOp::Task { path, enabled } => {
                    backup_entries.push(BackupEntry {
                        entry_kind: "task".into(),
                        hive: "TASK".into(),
                        path: path.clone(),
                        name: String::new(),
                        kind: "task".into(),
                        previous_value: Some(serde_json::json!(!*enabled)),
                    });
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
        admin_actions.push(AdminAction::Tasks {
            changes: task_changes,
        });
    }

    TweakPlan {
        label: label.to_string(),
        enable,
        tweak_ids,
        backup_entries,
        hkcu_ops,
        admin_actions,
    }
}

/// Applies the HKCU operations of a `TweakPlan` and persists the backup file.
pub fn commit_hkcu_and_backup(plan: &TweakPlan) -> (Option<BackupFile>, usize, usize) {
    let mut hkcu_ok = 0usize;
    let mut hkcu_err = 0usize;
    for op in &plan.hkcu_ops {
        let res = match op {
            HkcuOp::Reg {
                path,
                name,
                kind,
                target,
            } => write_hkcu_reg(path, name, kind, target.as_ref()),
            HkcuOp::RegKey { path, create } => {
                let hkcu = RegKey::predef(HKEY_CURRENT_USER);
                if *create {
                    hkcu.create_subkey(path).map(|_| ())
                } else {
                    hkcu.delete_subkey_all(path)
                }
            }
        };
        match res {
            Ok(()) => hkcu_ok += 1,
            Err(_) => hkcu_err += 1,
        }
    }
    let backup = if plan.enable && !plan.backup_entries.is_empty() {
        save_backup(
            &plan.label,
            plan.tweak_ids.clone(),
            plan.backup_entries.clone(),
        )
        .ok()
    } else {
        None
    };
    (backup, hkcu_ok, hkcu_err)
}

/// Builds a revert plan for a saved backup: HKCU ops + HKLM/service/task AdminActions.
pub fn revert_backup(backup: &BackupFile) -> (Vec<HkcuOp>, Vec<AdminAction>) {
    let mut hkcu_ops = Vec::new();
    let mut hklm_ops = Vec::new();
    let mut admin = Vec::new();
    let mut task_changes = Vec::new();

    for e in &backup.entries {
        match e.entry_kind.as_str() {
            "reg_key" => {
                let existed = e
                    .previous_value
                    .as_ref()
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if e.hive.eq_ignore_ascii_case("HKCU") {
                    hkcu_ops.push(HkcuOp::RegKey {
                        path: e.path.clone(),
                        create: existed,
                    });
                } else {
                    hklm_ops.push(RegOp {
                        path: e.path.clone(),
                        name: String::new(),
                        kind: if existed { "create_key" } else { "delete_key" }.into(),
                        value: None,
                    });
                }
            }
            "service" => {
                if let Some(prev) = e.previous_value.as_ref().and_then(|v| v.as_str()) {
                    admin.push(AdminAction::ServiceStart {
                        name: e.name.clone(),
                        start: prev.to_string(),
                    });
                }
            }
            "task" => {
                if let Some(prev) = e.previous_value.as_ref().and_then(|v| v.as_bool()) {
                    task_changes.push(TaskChange {
                        path: e.path.clone(),
                        enabled: prev,
                    });
                }
            }
            _ => {
                if e.hive.eq_ignore_ascii_case("HKCU") {
                    hkcu_ops.push(HkcuOp::Reg {
                        path: e.path.clone(),
                        name: e.name.clone(),
                        kind: e.kind.clone(),
                        target: e.previous_value.clone(),
                    });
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
        }
    }

    if !hklm_ops.is_empty() {
        admin.push(AdminAction::RegOps { ops: hklm_ops });
    }
    if !task_changes.is_empty() {
        admin.push(AdminAction::Tasks {
            changes: task_changes,
        });
    }
    (hkcu_ops, admin)
}

/// Applies a slice of `HkcuOp` directly in the current non-elevated process.
pub fn apply_hkcu_ops(ops: &[HkcuOp]) -> (usize, usize) {
    let mut ok = 0usize;
    let mut err = 0usize;
    for op in ops {
        let res = match op {
            HkcuOp::Reg {
                path,
                name,
                kind,
                target,
            } => write_hkcu_reg(path, name, kind, target.as_ref()),
            HkcuOp::RegKey { path, create } => {
                let hkcu = RegKey::predef(HKEY_CURRENT_USER);
                if *create {
                    hkcu.create_subkey(path).map(|_| ())
                } else {
                    hkcu.delete_subkey_all(path)
                }
            }
        };
        match res {
            Ok(()) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}

fn normalize_start_mode(mode: &str) -> &'static str {
    match mode.to_ascii_lowercase().as_str() {
        "auto" => "auto",
        "manual" | "demand" => "demand",
        "disabled" => "disabled",
        _ => "demand",
    }
}

fn read_service_start_mode(name: &str) -> Option<&'static str> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let path = format!("SYSTEM\\CurrentControlSet\\Services\\{name}");
    let key = hklm.open_subkey_with_flags(path, KEY_READ).ok()?;
    let val: u32 = key.get_value("Start").ok()?;
    match val {
        2 => Some("auto"),
        3 => Some("demand"),
        4 => Some("disabled"),
        _ => None,
    }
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

fn write_hkcu_reg(
    path: &str,
    name: &str,
    kind: &str,
    value: Option<&serde_json::Value>,
) -> std::io::Result<()> {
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

fn reg_matches(
    hive: &str,
    path: &str,
    name: &str,
    kind: &str,
    expected: &serde_json::Value,
) -> bool {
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
