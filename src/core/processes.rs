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
    let mut root_res = Ok(());
    for pid in to_kill.into_iter().rev() {
        let r = kill_process(pid);
        if pid == root_pid {
            root_res = r;
        }
    }
    root_res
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

// --- Advanced Ring-3 process controls (suspend/resume, priority, file locks) ---

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process_handle: *mut std::ffi::c_void) -> i32;
    fn NtResumeProcess(process_handle: *mut std::ffi::c_void) -> i32;
}

const PROCESS_SUSPEND_RESUME: u32 = 0x0800;

/// Suspends all threads in the target process using `NtSuspendProcess`.
pub fn suspend_process(pid: u32) -> Result<()> {
    use windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS;
    if pid == std::process::id() {
        anyhow::bail!("No puedes suspender el propio proceso de Vigía");
    }
    unsafe {
        let handle = OpenProcess(PROCESS_ACCESS_RIGHTS(PROCESS_SUSPEND_RESUME), false, pid)
            .context("Acceso denegado o proceso inexistente")?;
        let status = NtSuspendProcess(handle.0);
        let _ = CloseHandle(handle);
        if status != 0 {
            anyhow::bail!("No se pudo suspender el proceso (NTSTATUS {status:#x})");
        }
    }
    Ok(())
}

/// Resumes a suspended process using `NtResumeProcess`.
pub fn resume_process(pid: u32) -> Result<()> {
    use windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS;
    unsafe {
        let handle = OpenProcess(PROCESS_ACCESS_RIGHTS(PROCESS_SUSPEND_RESUME), false, pid)
            .context("Acceso denegado o proceso inexistente")?;
        let status = NtResumeProcess(handle.0);
        let _ = CloseHandle(handle);
        if status != 0 {
            anyhow::bail!("No se pudo reanudar el proceso (NTSTATUS {status:#x})");
        }
    }
    Ok(())
}

/// Sets the priority class of a process (`"low"`, `"below_normal"`, `"normal"`, `"above_normal"`, `"high"`).
pub fn set_process_priority(pid: u32, level: &str) -> Result<()> {
    use windows::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS,
        IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_SET_INFORMATION, SetPriorityClass,
    };
    let class = match level {
        "low" => IDLE_PRIORITY_CLASS,
        "below_normal" => BELOW_NORMAL_PRIORITY_CLASS,
        "above_normal" => ABOVE_NORMAL_PRIORITY_CLASS,
        "high" => HIGH_PRIORITY_CLASS,
        _ => NORMAL_PRIORITY_CLASS,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SET_INFORMATION, false, pid)
            .context("Acceso denegado o proceso inexistente")?;
        let res = SetPriorityClass(handle, class);
        let _ = CloseHandle(handle);
        res.context("No se pudo cambiar la prioridad del proceso")?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct FileLockInfo {
    pub pid: u32,
    pub app_name: String,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmUniqueProcess {
    dw_process_id: u32,
    /// Matches Win32 FILETIME (two u32s, 4-byte aligned — total struct size 12 bytes).
    process_start_time: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    process: RmUniqueProcess,
    str_app_name: [u16; 256],
    str_service_short_name: [u16; 64],
    application_type: u32,
    app_status: u32,
    ts_session_id: u32,
    b_restartable: i32,
}

#[link(name = "rstrtmgr")]
unsafe extern "system" {
    fn RmStartSession(
        p_session_handle: *mut u32,
        dw_session_flags: u32,
        str_session_key: *mut u16,
    ) -> u32;
    fn RmEndSession(dw_session_handle: u32) -> u32;
    fn RmRegisterResources(
        dw_session_handle: u32,
        n_files: u32,
        rgs_file_names: *const *const u16,
        n_applications: u32,
        rg_applications: *const RmUniqueProcess,
        n_services: u32,
        rgs_service_names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        dw_session_handle: u32,
        pn_proc_info_needed: *mut u32,
        pn_proc_info: *mut u32,
        rg_affected_apps: *mut RmProcessInfo,
        lpdw_reboot_reasons: *mut u32,
    ) -> u32;
}

/// Finds which processes currently hold a lock on `path` using the Windows Restart Manager API.
pub fn find_file_locks(path: &std::path::Path) -> Result<Vec<FileLockInfo>> {
    use crate::core::winutil::to_wide;
    const ERROR_MORE_DATA: u32 = 234;
    let wide_path = to_wide(&path.to_string_lossy());
    let mut session_handle = 0u32;
    let mut session_key = [0u16; 64];

    unsafe {
        let rc = RmStartSession(&mut session_handle, 0, session_key.as_mut_ptr());
        if rc != 0 {
            anyhow::bail!("No se pudo iniciar la sesión de Restart Manager (error {rc})");
        }
        let result = (|| -> Result<Vec<FileLockInfo>> {
            let file_ptrs = [wide_path.as_ptr()];
            let rc = RmRegisterResources(
                session_handle,
                1,
                file_ptrs.as_ptr(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            );
            if rc != 0 {
                anyhow::bail!("No se pudo registrar el archivo (error {rc})");
            }
            let mut needed = 0u32;
            let mut count = 0u32;
            let mut reasons = 0u32;
            let rc = RmGetList(
                session_handle,
                &mut needed,
                &mut count,
                std::ptr::null_mut(),
                &mut reasons,
            );
            if rc == 0 || needed == 0 {
                return Ok(Vec::new());
            }
            if rc != ERROR_MORE_DATA {
                anyhow::bail!("Error consultando bloqueos de archivo (error {rc})");
            }
            let mut infos: Vec<RmProcessInfo>;
            let mut count: u32;
            loop {
                infos = vec![std::mem::zeroed(); needed as usize];
                count = needed;
                let rc = RmGetList(
                    session_handle,
                    &mut needed,
                    &mut count,
                    infos.as_mut_ptr(),
                    &mut reasons,
                );
                if rc == 0 {
                    break;
                }
                if rc != ERROR_MORE_DATA {
                    anyhow::bail!("Error leyendo la lista de bloqueos (error {rc})");
                }
            }
            let mut out = Vec::with_capacity(count as usize);
            for info in infos.into_iter().take(count as usize) {
                let end = info
                    .str_app_name
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.str_app_name.len());
                let app_name = String::from_utf16_lossy(&info.str_app_name[..end]);
                out.push(FileLockInfo {
                    pid: info.process.dw_process_id,
                    app_name,
                });
            }
            Ok(out)
        })();
        let _ = RmEndSession(session_handle);
        result
    }
}
