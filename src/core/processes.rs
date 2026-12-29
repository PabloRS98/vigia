//! Process grouping (Apps / Background / Windows) via EnumWindows and process actions.

use crate::core::sampler::ProcessSample;
use anyhow::{Context, Result};
use std::collections::HashSet;
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_TERMINATE, TerminateProcess,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId,
    IsWindowVisible,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessGroup {
    Apps,
    Background,
    Windows,
}

impl ProcessGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Apps => "Aplicaciones",
            Self::Background => "Procesos en segundo plano",
            Self::Windows => "Procesos de Windows",
        }
    }
}

/// Returns the set of PIDs that own at least one visible, titled, unowned top-level window.
pub fn visible_app_pids() -> HashSet<u32> {
    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            if let Ok(owner) = GetWindow(hwnd, GW_OWNER)
                && !owner.0.is_null() {
                    return BOOL(1);
                }
            if GetWindowTextLengthW(hwnd) == 0 {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let set = &mut *(lparam.0 as *mut HashSet<u32>);
                set.insert(pid);
            }
            BOOL(1)
        }
    }

    let mut set = HashSet::new();
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut set as *mut _ as isize));
    }
    set
}

/// Classifies a process into Aplicaciones, Procesos de Windows or Segundo plano.
pub fn classify(p: &ProcessSample, app_pids: &HashSet<u32>, system_root: &str) -> ProcessGroup {
    if app_pids.contains(&p.pid) {
        ProcessGroup::Apps
    } else if !system_root.is_empty() && p.exe_lower.starts_with(system_root) {
        ProcessGroup::Windows
    } else {
        ProcessGroup::Background
    }
}

/// Attempts to terminate a single process by PID in the current privilege context.
pub fn kill_process(pid: u32) -> Result<()> {
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid)
            .context("Acceso denegado o proceso inexistente")?;
        let res = TerminateProcess(handle, 1);
        let _ = CloseHandle(handle);
        res.context("No se pudo finalizar el proceso")?;
    }
    Ok(())
}

/// Terminates a process and all its descendants found in `all`.
pub fn kill_process_tree(root_pid: u32, all: &[ProcessSample]) -> Result<()> {
    let mut to_kill = vec![root_pid];
    let mut idx = 0;
    while idx < to_kill.len() {
        let current = to_kill[idx];
        for p in all {
            if p.parent_pid == Some(current) && !to_kill.contains(&p.pid) {
                to_kill.push(p.pid);
            }
        }
        idx += 1;
    }
    for pid in to_kill.into_iter().rev() {
        let _ = kill_process(pid);
    }
    Ok(())
}

/// Snapshots PID/parent relationships and terminates `root_pid` and all its descendants.
pub fn kill_process_tree_by_pid(root_pid: u32) -> Result<()> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};
    let mut sys = System::new_with_specifics(RefreshKind::nothing())
        .context("No se pudo inicializar sysinfo")?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    );
    let pairs: Vec<(u32, Option<u32>)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| (pid.as_u32(), p.parent().map(|pp| pp.as_u32())))
        .collect();
    let mut to_kill = vec![root_pid];
    let mut idx = 0;
    while idx < to_kill.len() {
        let current = to_kill[idx];
        for &(pid, parent) in &pairs {
            if parent == Some(current) && !to_kill.contains(&pid) {
                to_kill.push(pid);
            }
        }
        idx += 1;
    }
    let mut root_res = Ok(());
    for pid in to_kill.into_iter().rev() {
        let r = kill_process(pid);
        if pid == root_pid {
            root_res = r;
        }
    }
    root_res
}
