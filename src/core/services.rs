//! Windows services enumeration via SCM APIs.

use crate::core::winutil::to_wide;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatus,
    SC_ENUM_PROCESS_INFO, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_STATE_ALL, SERVICE_STATUS, SERVICE_STOPPED, SERVICE_WIN32,
};

/// Queries whether a Windows service is currently running (`Some(true)`), stopped (`Some(false)`),
/// or in transition / inaccessible (`None`).
pub fn query_service_running(name: &str) -> Option<bool> {
    let name_w = to_wide(name);
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
        let svc = OpenServiceW(scm, PCWSTR(name_w.as_ptr()), SERVICE_QUERY_STATUS).ok();
        let res = svc.and_then(|h| {
            let mut status = SERVICE_STATUS::default();
            let ok = QueryServiceStatus(h, &mut status).is_ok();
            let _ = CloseServiceHandle(h);
            if !ok {
                return None;
            }
            match status.dwCurrentState {
                SERVICE_RUNNING => Some(true),
                SERVICE_STOPPED => Some(false),
                _ => None,
            }
        });
        let _ = CloseServiceHandle(scm);
        res
    }
}

/// Polls a service until it reaches `SERVICE_STOPPED` or `timeout_ms` elapses.
pub fn wait_for_service_stopped(name: &str, timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        if query_service_running(name) == Some(false) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ServiceInfo {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub start_type: String,
    pub binary_path: String,
    pub is_windows: bool,
    pub is_running: bool,
}

/// Lists all Win32 services with their running state, start type and binary path.
pub fn list_services() -> Vec<ServiceInfo> {
    let mut out = Vec::new();
    let sys_root = std::env::var("SystemRoot")
        .unwrap_or_else(|_| "C:\\Windows".into())
        .to_ascii_lowercase();

    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else {
            return out;
        };

        let mut bytes_needed = 0u32;
        let mut services_returned = 0u32;
        let mut resume_handle = 0u32;

        let _ = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            None,
        );

        if bytes_needed == 0 {
            let _ = CloseServiceHandle(scm);
            return out;
        }

        let mut buffer = vec![0u8; bytes_needed as usize];
        let ok = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            Some(&mut buffer),
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            None,
        )
        .is_ok();

        if ok {
            let slice = std::slice::from_raw_parts(
                buffer.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                services_returned as usize,
            );
            for svc in slice {
                let name = pwstr_to_string(svc.lpServiceName);
                let display_name = pwstr_to_string(svc.lpDisplayName);
                let raw_state = svc.ServiceStatusProcess.dwCurrentState;
                let is_running = raw_state == SERVICE_RUNNING;
                let state = match raw_state {
                    SERVICE_RUNNING => "En ejecución",
                    SERVICE_STOPPED => "Detenido",
                    _ => "En transición",
                }
                .to_string();

                let (start_type, binary_path) = query_config(scm, svc.lpServiceName);
                let lower = binary_path.to_ascii_lowercase();
                let is_windows = lower.contains(&sys_root)
                    || lower.contains("%systemroot%")
                    || lower.contains("\\system32\\");

                out.push(ServiceInfo {
                    name,
                    display_name,
                    state,
                    start_type,
                    binary_path,
                    is_windows,
                    is_running,
                });
            }
        }

        let _ = CloseServiceHandle(scm);
    }

    out.sort_by_key(|a| a.display_name.to_lowercase());
    out
}

unsafe fn query_config(
    scm: windows::Win32::System::Services::SC_HANDLE,
    name: PWSTR,
) -> (String, String) {
    unsafe {
        let Ok(handle) = OpenServiceW(scm, name, SERVICE_QUERY_CONFIG) else {
            return ("Desconocido".into(), String::new());
        };
        let mut needed = 0u32;
        let _ = QueryServiceConfigW(handle, None, 0, &mut needed);
        if needed == 0 {
            let _ = CloseServiceHandle(handle);
            return ("Desconocido".into(), String::new());
        }
        let mut buf = vec![0u8; needed as usize];
        let res = QueryServiceConfigW(
            handle,
            Some(buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW),
            needed,
            &mut needed,
        );
        let _ = CloseServiceHandle(handle);
        if res.is_err() {
            return ("Desconocido".into(), String::new());
        }
        let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
        let start = match cfg.dwStartType {
            SERVICE_AUTO_START => "Automático",
            SERVICE_DEMAND_START => "Manual",
            SERVICE_DISABLED => "Deshabilitado",
            _ => "Otro",
        }
        .to_string();
        let path = pwstr_to_string(cfg.lpBinaryPathName);
        (start, path)
    }
}

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.0.is_null() {
        return String::new();
    }
    unsafe { p.to_string().unwrap_or_default() }
}
