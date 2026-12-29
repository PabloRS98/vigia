//! UAC elevation helpers: token check, relaunch as admin, and running batched AdminRequests.

use crate::core::admin_task::{AdminRequest, AdminResponse, execute_request};
use crate::core::settings::Settings;
use crate::core::winutil::to_wide;
use anyhow::{Context, Result};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    GetCurrentProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
static IPC_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, thiserror::Error)]
#[error("Operación cancelada")]
pub struct Cancelled;

/// Returns true if the current process has an elevated (admin) token.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Relaunches the current executable with UAC elevation.
/// Passes `--wait-pid` so the new elevated instance waits until this process exits before claiming the mutex.
pub fn relaunch_as_admin() -> Result<()> {
    let exe = std::env::current_exe().context("No se pudo obtener la ruta del ejecutable")?;
    let exe_w = to_wide(&exe.to_string_lossy());
    let params = format!("--wait-pid {}", std::process::id());
    let params_w = to_wide(&params);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut sei).map_err(|e| {
            if e.code().0 as u32 == ERROR_CANCELLED.0 {
                anyhow::Error::new(Cancelled)
            } else {
                anyhow::anyhow!("No se pudo reiniciar como administrador: {e}")
            }
        })?;
    }
    Ok(())
}

/// Executes an AdminRequest on a background thread so the UI thread is never blocked.
pub fn run_elevated_async<F>(req: AdminRequest, on_done: F)
where
    F: FnOnce(Result<AdminResponse>) + Send + 'static,
{
    std::thread::spawn(move || {
        let res = run_elevated(&req);
        on_done(res);
    });
}

fn ensure_safe_ipc_dir() -> Result<PathBuf> {
    let ipc_dir = Settings::data_dir().join("ipc");
    std::fs::create_dir_all(&ipc_dir)?;
    let meta = std::fs::symlink_metadata(&ipc_dir)
        .context("No se pudo verificar el directorio IPC")?;
    if meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        anyhow::bail!("El directorio IPC no es seguro (enlace simbólico o punto de unión detectado)");
    }
    Ok(ipc_dir)
}

/// Executes an AdminRequest in-process if already elevated, or via a single UAC prompt.
pub fn run_elevated(req: &AdminRequest) -> Result<AdminResponse> {
    if is_elevated() {
        return Ok(execute_request(req));
    }

    let ipc_dir = ensure_safe_ipc_dir()?;
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = IPC_SEQ.fetch_add(1, Ordering::Relaxed);
    let rand = RandomState::new().hash_one((pid, nanos, seq));
    let req_path: PathBuf = ipc_dir.join(format!("task-{pid}-{nanos}-{rand:016x}.json"));
    let res_path: PathBuf = req_path.with_extension("result.json");

    std::fs::write(&req_path, serde_json::to_string_pretty(req)?)?;

    let exe = std::env::current_exe()?;
    let exe_w = to_wide(&exe.to_string_lossy());
    let params = format!("--admin-task \"{}\"", req_path.display());
    let params_w = to_wide(&params);

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };

    unsafe {
        if let Err(e) = ShellExecuteExW(&mut sei) {
            let _ = std::fs::remove_file(&req_path);
            if e.code().0 as u32 == ERROR_CANCELLED.0 {
                return Err(anyhow::Error::new(Cancelled));
            }
            return Err(anyhow::anyhow!("Error lanzando ayudante elevado: {e}"));
        }
        if !sei.hProcess.is_invalid() {
            WaitForSingleObject(sei.hProcess, INFINITE);
            let _ = CloseHandle(sei.hProcess);
        }
    }

    let resp = if res_path.exists() {
        let raw = std::fs::read_to_string(&res_path)?;
        serde_json::from_str(&raw)?
    } else {
        anyhow::bail!("El ayudante elevado no devolvió resultados");
    };

    let _ = std::fs::remove_file(&req_path);
    let _ = std::fs::remove_file(&res_path);
    Ok(resp)
}
