//! Protocol for elevated helper tasks (--admin-task <request.json>).
//! HKCU writes are NEVER performed here; they always run in the non-elevated UI process.

use serde::{Deserialize, Serialize};
use std::path::Path;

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

/// Runs an elevated request in the current process. Individual action handlers
/// are wired up as each module (tweaks, services, cleaner, apps) is implemented.
pub fn execute_request(req: &AdminRequest) -> AdminResponse {
    let mut results = Vec::with_capacity(req.actions.len());
    for action in &req.actions {
        results.push(execute_one(action));
    }
    AdminResponse { results }
}

fn execute_one(action: &AdminAction) -> ActionResult {
    match action {
        AdminAction::PowerCfg { args } => {
            let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            match crate::core::winutil::run_hidden("powercfg", &refs) {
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
            match crate::core::winutil::run_hidden("dism.exe", &refs) {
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
        other => ActionResult {
            ok: false,
            message: format!("Acción aún no implementada: {other:?}"),
            details: None,
        },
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
