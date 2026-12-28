//! Windows utility helpers: UTF-16 conversion, hidden subprocesses, PowerShell,
//! Explorer selection, file properties and recycle bin deletion.

use anyhow::{Context, Result};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use windows::core::{PCWSTR, w};
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
    SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

/// Prevents child console processes from flashing a visible terminal window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Encodes a Rust string as a null-terminated UTF-16 buffer.
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Escapes a string for use inside a single-quoted PowerShell literal.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Runs a command with CREATE_NO_WINDOW and captures stdout/stderr.
pub fn run_hidden(cmd: &str, args: &[&str]) -> Result<Output> {
    Command::new(cmd)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("No se pudo ejecutar {cmd}"))
}

/// Runs a PowerShell script passed via stdin with UTF-8 output encoding.
pub fn run_powershell(script: &str) -> Result<String> {
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "-",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("No se pudo iniciar PowerShell")?;

    if let Some(mut stdin) = child.stdin.take() {
        let full = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8;\n{script}\n");
        stdin
            .write_all(full.as_bytes())
            .context("Error escribiendo script en PowerShell")?;
    }

    let output = child
        .wait_with_output()
        .context("Error esperando a PowerShell")?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !err.is_empty() {
            anyhow::bail!("PowerShell devolvió un error: {err}");
        }
        anyhow::bail!("PowerShell terminó con código {}", output.status);
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Opens Windows Explorer with the given path selected.
pub fn open_in_explorer_select(path: &Path) -> Result<()> {
    let arg = format!("/select,\"{}\"", path.display());
    Command::new("explorer.exe")
        .raw_arg(&arg)
        .spawn()
        .context("No se pudo abrir el Explorador")?;
    Ok(())
}

/// Opens the native Windows Properties dialog for a file or folder.
pub fn shell_properties(path: &Path) -> Result<()> {
    let file_w = to_wide(&path.to_string_lossy());
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(file_w.as_ptr()),
        nShow: SW_SHOW.0,
        fMask: windows::Win32::UI::Shell::SEE_MASK_INVOKEIDLIST,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut sei).context("No se pudieron abrir las propiedades")?;
    }
    Ok(())
}

/// Moves one or more files/folders to the Recycle Bin.
pub fn recycle(paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    // SHFileOperationW expects a double-null-terminated list of paths.
    let mut buf: Vec<u16> = Vec::new();
    for p in paths {
        buf.extend(p.encode_utf16());
        buf.push(0);
    }
    buf.push(0);

    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(buf.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 {
        anyhow::bail!("No se pudo mover a la Papelera (código {rc})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ps_quote_escapes_single_quotes() {
        assert_eq!(ps_quote("abc"), "'abc'");
        assert_eq!(ps_quote("it's"), "'it''s'");
    }
}
