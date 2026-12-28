//! Protocol for elevated helper tasks (--admin-task <request.json>).
//! HKCU writes are NEVER performed here; they always run in the non-elevated UI process.

use crate::core::cleaner::clean::clean_categories;
use crate::core::processes::kill_process;
use crate::core::startup::approved_payload;
use crate::core::winutil::{ps_quote, run_hidden, run_powershell};
use serde::{Deserialize, Serialize};
use std::path::Path;
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_WRITE, RegType};
use winreg::RegValue;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegOp {
    pub path: String,
    pub name: String,
    /// "dword" | "string" | "delete" | "create_key" | "delete_key"
    pub kind: String,
    #[serde(default)]
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskChange {
    pub path: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupToggleTarget {
    /// "hklm_run" | "hklm_run32" | "common_folder"
    pub source: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AdminAction {
    RegOps { ops: Vec<RegOp> },
    ServiceStart { name: String, start: String },
    ServiceControl { name: String, op: String },
    Tasks { changes: Vec<TaskChange> },
    Clean { category_ids: Vec<String> },
    KillProcess { pid: u32, tree: bool },
    StartupToggle { item: StartupToggleTarget, enabled: bool },
    UninstallWin32 { cmds: Vec<String> },
    RemoveAppx { full_names: Vec<String>, all_users: bool, deprovision: bool },
    CreateRestorePoint { description: String },
    TaskMgrReplace { enable: bool, exe: String },
    PowerCfg { args: Vec<String> },
    DeletePaths { paths: Vec<String> },
    Dism { args: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminRequest {
    pub actions: Vec<AdminAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResult {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub details: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminResponse {
    pub results: Vec<ActionResult>,
}

/// Runs an elevated request in the current process. Individual errors never abort remaining actions.
pub fn execute_request(req: &AdminRequest) -> AdminResponse {
    let mut results = Vec::with_capacity(req.actions.len());
    for action in &req.actions {
        results.push(execute_one(action));
    }
    AdminResponse { results }
}

fn execute_one(action: &AdminAction) -> ActionResult {
    match action {
        AdminAction::RegOps { ops } => {
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            let mut ok_count = 0usize;
            let mut err_count = 0usize;
            let mut last_err = None;
            for op in ops {
                let res = match op.kind.as_str() {
                    "dword" => hklm.create_subkey_with_flags(&op.path, KEY_WRITE).and_then(|(k, _)| {
                        let v = op.value.as_ref().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        k.set_value(&op.name, &v)
                    }),
                    "string" => hklm.create_subkey_with_flags(&op.path, KEY_WRITE).and_then(|(k, _)| {
                        let v = op.value.as_ref().and_then(|x| x.as_str()).unwrap_or("");
                        k.set_value(&op.name, &v)
                    }),
                    "delete" => hklm
                        .open_subkey_with_flags(&op.path, KEY_WRITE)
                        .and_then(|k| k.delete_value(&op.name)),
                    "create_key" => hklm.create_subkey(&op.path).map(|_| ()),
                    "delete_key" => hklm.delete_subkey_all(&op.path),
                    _ => Ok(()),
                };
                match res {
                    Ok(()) => ok_count += 1,
                    Err(e) => {
                        err_count += 1;
                        last_err = Some(e.to_string());
                    }
                }
            }
            ActionResult {
                ok: err_count == 0,
                message: format!("Registro HKLM: {ok_count} aplicados, {err_count} errores"),
                details: last_err,
            }
        }
        AdminAction::ServiceStart { name, start } => {
            let mode = match start.as_str() {
                "auto" => "auto",
                "manual" | "demand" => "demand",
                "disabled" => "disabled",
                other => other,
            };
            let arg = format!("start={mode}");
            match run_hidden("sc.exe", &["config", name, &arg]) {
                Ok(out) if out.status.success() => ActionResult {
                    ok: true,
                    message: format!("Servicio {name} configurado a {mode}"),
                    details: None,
                },
                Ok(out) => ActionResult {
                    ok: false,
                    message: format!("No se pudo configurar {name}"),
                    details: Some(String::from_utf8_lossy(&out.stdout).trim().to_string()),
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::ServiceControl { name, op } => {
            let res = match op.as_str() {
                "restart" => {
                    let _ = run_hidden("sc.exe", &["stop", name]);
                    std::thread::sleep(std::time::Duration::from_millis(800));
                    run_hidden("sc.exe", &["start", name])
                }
                other => run_hidden("sc.exe", &[other, name]),
            };
            match res {
                Ok(out) if out.status.success() => ActionResult {
                    ok: true,
                    message: format!("Servicio {name}: {op}"),
                    details: None,
                },
                Ok(out) => ActionResult {
                    ok: false,
                    message: format!("Error ejecutando {op} en {name}"),
                    details: Some(String::from_utf8_lossy(&out.stdout).trim().to_string()),
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::Tasks { changes } => {
            let mut script = String::new();
            for ch in changes {
                if let Some(pos) = ch.path.rfind('\\') {
                    let tpath = &ch.path[..=pos];
                    let tname = &ch.path[pos + 1..];
                    let cmdlet = if ch.enabled {
                        "Enable-ScheduledTask"
                    } else {
                        "Disable-ScheduledTask"
                    };
                    script.push_str(&format!(
                        "{cmdlet} -TaskPath {} -TaskName {} -ErrorAction SilentlyContinue | Out-Null;\n",
                        ps_quote(tpath),
                        ps_quote(tname)
                    ));
                }
            }
            match run_powershell(&script) {
                Ok(_) => ActionResult {
                    ok: true,
                    message: format!("{} tareas actualizadas", changes.len()),
                    details: None,
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::Clean { category_ids } => {
            let s = clean_categories(category_ids);
            ActionResult {
                ok: true,
                message: format!(
                    "Admin: {} liberados ({} omitidos)",
                    crate::core::format::format_bytes(s.bytes_freed),
                    s.skipped
                ),
                details: if s.notes.is_empty() {
                    None
                } else {
                    Some(s.notes.join("; "))
                },
            }
        }
        AdminAction::KillProcess { pid, .. } => match kill_process(*pid) {
            Ok(()) => ActionResult {
                ok: true,
                message: format!("Proceso {pid} finalizado"),
                details: None,
            },
            Err(e) => ActionResult {
                ok: false,
                message: e.to_string(),
                details: None,
            },
        },
        AdminAction::StartupToggle { item, enabled } => {
            let subkey = match item.source.as_str() {
                "hklm_run32" => "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32",
                "common_folder" => "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
                _ => "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            };
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            match hklm.create_subkey_with_flags(subkey, KEY_WRITE).and_then(|(k, _)| {
                let val = RegValue {
                    vtype: RegType::REG_BINARY,
                    bytes: approved_payload(*enabled).into(),
                };
                k.set_raw_value(&item.name, &val)
            }) {
                Ok(()) => ActionResult {
                    ok: true,
                    message: format!("Arranque actualizado: {}", item.name),
                    details: None,
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::UninstallWin32 { cmds } => {
            let mut ok_count = 0usize;
            for cmd in cmds {
                let res = run_hidden("cmd.exe", &["/C", cmd]);
                if matches!(res, Ok(out) if out.status.success()) {
                    ok_count += 1;
                }
            }
            ActionResult {
                ok: ok_count == cmds.len(),
                message: format!("Desinstalados {ok_count} de {} programas", cmds.len()),
                details: None,
            }
        }
        AdminAction::RemoveAppx {
            full_names,
            all_users,
            deprovision,
        } => {
            let mut script = String::new();
            for name in full_names {
                if *all_users {
                    script.push_str(&format!(
                        "Remove-AppxPackage -Package {} -AllUsers -ErrorAction SilentlyContinue;\n",
                        ps_quote(name)
                    ));
                } else {
                    script.push_str(&format!(
                        "Remove-AppxPackage -Package {} -ErrorAction SilentlyContinue;\n",
                        ps_quote(name)
                    ));
                }
                if *deprovision {
                    let pkg_name = name.split('_').next().unwrap_or(name);
                    script.push_str(&format!(
                        "Get-AppxProvisionedPackage -Online | Where-Object DisplayName -eq {} | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null;\n",
                        ps_quote(pkg_name)
                    ));
                }
            }
            match run_powershell(&script) {
                Ok(_) => ActionResult {
                    ok: true,
                    message: format!("Eliminadas {} apps de Store", full_names.len()),
                    details: None,
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::CreateRestorePoint { description } => {
            let script = format!(
                "Enable-ComputerRestore -Drive \"$env:SystemDrive\\\" -ErrorAction SilentlyContinue;\n\
                 $k='HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\SystemRestore';\n\
                 $prev=(Get-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -ErrorAction SilentlyContinue).SystemRestorePointCreationFrequency;\n\
                 Set-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -Value 0 -Type DWord -ErrorAction SilentlyContinue;\n\
                 Checkpoint-Computer -Description {} -RestorePointType MODIFY_SETTINGS -ErrorAction SilentlyContinue;\n\
                 if ($null -ne $prev) {{ Set-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -Value $prev -Type DWord }} else {{ Remove-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -ErrorAction SilentlyContinue }}",
                ps_quote(description)
            );
            match run_powershell(&script) {
                Ok(_) => ActionResult {
                    ok: true,
                    message: "Punto de restauración creado".into(),
                    details: None,
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: format!("Punto de restauración omitido: {e}"),
                    details: None,
                },
            }
        }
        AdminAction::TaskMgrReplace { enable, exe } => {
            let path = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\taskmgr.exe";
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            let res = if *enable {
                hklm.create_subkey_with_flags(path, KEY_WRITE)
                    .and_then(|(k, _)| k.set_value("Debugger", &format!("\"{exe}\"")))
            } else {
                hklm.open_subkey_with_flags(path, KEY_WRITE)
                    .and_then(|k| k.delete_value("Debugger"))
            };
            match res {
                Ok(()) => ActionResult {
                    ok: true,
                    message: if *enable {
                        "Reemplazo de Administrador de tareas activado".into()
                    } else {
                        "Reemplazo de Administrador de tareas desactivado".into()
                    },
                    details: None,
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::PowerCfg { args } => {
            let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            match run_hidden("powercfg", &refs) {
                Ok(out) if out.status.success() => ActionResult {
                    ok: true,
                    message: "Plan de energía actualizado".into(),
                    details: None,
                },
                Ok(out) => ActionResult {
                    ok: false,
                    message: "powercfg devolvió un error".into(),
                    details: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::Dism { args } => {
            let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            match run_hidden("dism.exe", &refs) {
                Ok(out) if out.status.success() => ActionResult {
                    ok: true,
                    message: "DISM completado".into(),
                    details: None,
                },
                Ok(out) => ActionResult {
                    ok: false,
                    message: "DISM devolvió un error".into(),
                    details: Some(String::from_utf8_lossy(&out.stdout).trim().to_string()),
                },
                Err(e) => ActionResult {
                    ok: false,
                    message: e.to_string(),
                    details: None,
                },
            }
        }
        AdminAction::DeletePaths { paths } => {
            let mut removed = 0usize;
            let mut failed = 0usize;
            for p in paths {
                let path = Path::new(p);
                let res = if path.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
                match res {
                    Ok(()) => removed += 1,
                    Err(_) => failed += 1,
                }
            }
            ActionResult {
                ok: failed == 0,
                message: format!("Eliminadas {removed} rutas ({failed} omitidas)"),
                details: None,
            }
        }
    }
}

/// Entry point when invoked with `--admin-task <request.json>`.
pub fn run_from_file(path: &Path) -> anyhow::Result<()> {
    let raw = std::fs::read_to_string(path)?;
    let req: AdminRequest = serde_json::from_str(&raw)?;
    let resp = execute_request(&req);
    let result_path = path.with_extension("result.json");
    std::fs::write(result_path, serde_json::to_string_pretty(&resp)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_round_trip() {
        let req = AdminRequest {
            actions: vec![
                AdminAction::KillProcess { pid: 1234, tree: true },
                AdminAction::CreateRestorePoint {
                    description: "Vigía test".into(),
                },
                AdminAction::Tasks {
                    changes: vec![TaskChange {
                        path: "\\Microsoft\\Windows\\Autochk\\Proxy".into(),
                        enabled: false,
                    }],
                },
            ],
        };
        let json = serde_json::to_string(&req).unwrap();
        let parsed: AdminRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.actions.len(), 3);
    }
}
