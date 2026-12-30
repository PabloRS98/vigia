//! GitHub Releases auto-updater for Vigía.
//! Uses Windows built-in `curl.exe` (hidden via CREATE_NO_WINDOW) for zero extra TLS bloat.

use crate::core::winutil::run_hidden;
use anyhow::{Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};

const REPO_API_LATEST: &str = "https://api.github.com/repos/PabloRS98/vigia/releases/latest";
const OLD_EXE_NAME: &str = "vigia.old.exe";
const NEW_EXE_NAME: &str = "vigia.new.exe";
const FAILED_EXE_NAME: &str = "vigia.failed.exe";
const UPDATE_PENDING_NAME: &str = "vigia.update.pending";
const UPDATE_OK_NAME: &str = "vigia.update.ok";

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub release_url: String,
    pub notes: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Parses a semantic version string like "v0.1.2" or "1.0.0-rc.1" into (major, minor, patch, pre).
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let no_build = clean.split('+').next()?;
    let (core, pre) = match no_build.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (no_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch, pre))
}

/// Returns true if `latest` is strictly newer than `current` (supporting pre-release suffixes).
pub fn is_newer(current: &str, latest: &str) -> bool {
    let (Some((cmaj, cmin, cpat, cpre)), Some((lmaj, lmin, lpat, lpre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    match (lmaj, lmin, lpat).cmp(&(cmaj, cmin, cpat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (cpre, lpre) {
            (Some(_), None) => true,
            (Some(c), Some(l)) => compare_prerelease(&l, &c) == std::cmp::Ordering::Greater,
            _ => false,
        },
    }
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    for (pa, pb) in a.split('.').zip(b.split('.')) {
        let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
            (Ok(na), Ok(nb)) => na.cmp(&nb),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => pa.cmp(pb),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a.split('.').count().cmp(&b.split('.').count())
}

/// Parses a `SHA256SUMS.txt` body and returns the expected lowercase hex digest for `asset_name`.
pub fn parse_sha256sums_line(body: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.to_ascii_lowercase();
    for line in body.trim_start_matches('\u{feff}').lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let clean_name = name.trim_start_matches('*').to_ascii_lowercase();
        if hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && (clean_name == target || clean_name.ends_with(&format!("/{target}")))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn update_display_version(version: &str) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Vigia",
        KEY_WRITE,
    ) {
        let _ = key.set_value("DisplayVersion", &version);
    }
}

/// Returns true if a previous executable backup (`vigia.old.exe`) exists next to the running binary.
pub fn has_previous_version() -> bool {
    std::env::current_exe()
        .ok()
        .map(|cur| cur.with_file_name(OLD_EXE_NAME).exists())
        .unwrap_or(false)
}

/// Returns true if an update is currently awaiting startup confirmation.
pub fn has_pending_update() -> bool {
    std::env::current_exe()
        .ok()
        .map(|cur| cur.with_file_name(UPDATE_PENDING_NAME).exists())
        .unwrap_or(false)
}

/// Called by the newly updated binary only after its window has opened and stayed healthy.
pub fn mark_update_confirmed() {
    if let Ok(cur) = std::env::current_exe() {
        let _ = std::fs::write(cur.with_file_name(UPDATE_OK_NAME), b"ok");
        let _ = std::fs::remove_file(cur.with_file_name(UPDATE_PENDING_NAME));
    }
}

/// Cleans up `vigia.old.exe` in `dir` ONLY when no update is pending confirmation
/// and the `vigia.update.ok` marker confirms the new version opened cleanly.
pub fn cleanup_old_exe_in_dir(dir: &Path) {
    let pending = dir.join(UPDATE_PENDING_NAME);
    let ok = dir.join(UPDATE_OK_NAME);
    if pending.exists() {
        return;
    }
    if ok.exists() {
        let _ = std::fs::remove_file(&ok);
        let old = dir.join(OLD_EXE_NAME);
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Removes leftover `vigia.old.exe` only after a previous update confirmed healthy startup.
pub fn cleanup_old_exe() {
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        cleanup_old_exe_in_dir(dir);
    }
}

/// Checks whether the directory containing the executable is writable in the current privilege context.
pub fn can_write_install_dir(dir: &Path) -> bool {
    let probe = dir.join(format!(".vigia_write_test_{}", std::process::id()));
    let ok = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

fn pick_windows_exe_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe")
                && n.contains("vigia")
                && !n.contains("setup")
                && n.contains("x64")
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".exe") && n.contains("vigia") && !n.contains("setup")
            })
        })
}

/// Checks GitHub Releases API for a version newer than `current_version`.
pub fn check_for_update(current_version: &str) -> Result<Option<UpdateInfo>> {
    let out = run_hidden(
        "curl.exe",
        &[
            "-fsSL",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "10",
            "--max-time",
            "15",
            "-H",
            "User-Agent: vigia-updater",
            "-H",
            "Accept: application/vnd.github+json",
            REPO_API_LATEST,
        ],
    )
    .context("No se pudo ejecutar curl.exe")?;

    if !out.status.success() {
        anyhow::bail!("No se pudo consultar GitHub Releases");
    }

    let rel: GhRelease =
        serde_json::from_slice(&out.stdout).context("Respuesta inválida de GitHub")?;

    if !is_newer(current_version, &rel.tag_name) {
        return Ok(None);
    }

    let (asset_name, download_url) = pick_windows_exe_asset(&rel.assets)
        .map(|a| (a.name.clone(), a.browser_download_url.clone()))
        .unwrap_or_default();

    let sha256_url = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n == "sha256sums" || n == "sha256sums.txt"
        })
        .map(|a| a.browser_download_url.clone());

    let version = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    Ok(Some(UpdateInfo {
        version,
        tag: rel.tag_name,
        asset_name,
        download_url,
        sha256_url,
        release_url: rel.html_url,
        notes: rel.body,
    }))
}

fn is_allowed_github_url(url: &str) -> bool {
    url.starts_with("https://github.com/PabloRS98/vigia/releases/download/")
        && !url.contains("..")
        && !url.contains('@')
}

/// Returns true if the current executable runs from a dev build or external package manager.
pub fn is_externally_managed() -> bool {
    let Ok(cur) = std::env::current_exe() else {
        return false;
    };
    let cur_lower = cur.to_string_lossy().to_ascii_lowercase();
    cur_lower.contains("\\target\\")
        || cur_lower.contains("\\microsoft\\winget\\")
        || cur_lower.contains("\\scoop\\apps\\")
        || cur_lower.contains("\\windowsapps\\")
}

/// Downloads SHA256SUMS.txt first (fail-closed), verifies URLs, downloads the new executable,
/// verifies SHA-256, swaps it in place, updates `DisplayVersion`, and spawns the new process.
/// Returns `Ok(true)` if the new process was launched and the caller should quit.
pub fn download_and_install(info: &UpdateInfo) -> Result<bool> {
    let url = info.download_url.as_str();
    if url.trim().is_empty() {
        anyhow::bail!("Esta versión no incluye un ejecutable directo.");
    }
    if !is_allowed_github_url(url) {
        anyhow::bail!("URL de actualización no permitida.");
    }

    if is_externally_managed() {
        anyhow::bail!(
            "Autoactualización desactivada en compilación de desarrollo (target\\) o gestor de paquetes (Winget/Scoop/Store)."
        );
    }

    let cur = std::env::current_exe().context("No se pudo obtener la ruta actual")?;
    if let Some(dir) = cur.parent()
        && !can_write_install_dir(dir)
    {
        anyhow::bail!(
            "La carpeta de Vigía está protegida. Reabre Vigía como administrador para actualizar."
        );
    }

    // Fail-closed: fetch and parse SHA256SUMS.txt BEFORE writing any executable to disk.
    let Some(sum_url) = info.sha256_url.as_deref() else {
        anyhow::bail!("La release no incluye SHA256SUMS.txt; descarga manualmente desde GitHub.");
    };
    if !is_allowed_github_url(sum_url) {
        anyhow::bail!("URL de SHA256SUMS no permitida.");
    }
    let sum_res = run_hidden(
        "curl.exe",
        &[
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-H",
            "User-Agent: vigia-updater",
            sum_url,
        ],
    )
    .context("No se pudo descargar SHA256SUMS.txt")?;
    if !sum_res.status.success() {
        anyhow::bail!("No se pudo verificar la integridad SHA-256 de la descarga.");
    }
    let body = String::from_utf8_lossy(&sum_res.stdout);
    let Some(expected) = parse_sha256sums_line(&body, &info.asset_name) else {
        anyhow::bail!("SHA256SUMS.txt no contiene el hash del ejecutable.");
    };

    let new_path: PathBuf = cur.with_file_name(NEW_EXE_NAME);
    let old_path: PathBuf = cur.with_file_name(OLD_EXE_NAME);
    let _ = std::fs::remove_file(&new_path);

    let new_str = new_path.to_string_lossy().to_string();
    let out = run_hidden(
        "curl.exe",
        &[
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "15",
            "--max-time",
            "180",
            "-H",
            "User-Agent: vigia-updater",
            "-o",
            &new_str,
            url,
        ],
    )
    .context("No se pudo descargar la actualización")?;

    if !out.status.success() || !new_path.exists() {
        let _ = std::fs::remove_file(&new_path);
        anyhow::bail!("Error al descargar el ejecutable actualizado");
    }

    let actual = match sha256_file(&new_path) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&new_path);
            return Err(e);
        }
    };
    if actual != expected {
        let _ = std::fs::remove_file(&new_path);
        anyhow::bail!(
            "La verificación SHA-256 de la descarga no coincide (posible archivo corrupto)"
        );
    }

    // Rename running executable out of the way, then move new executable into place.
    let _ = std::fs::remove_file(&old_path);
    std::fs::rename(&cur, &old_path)
        .context("No se pudo reemplazar el ejecutable actual (prueba como administrador)")?;
    if let Err(e) = std::fs::rename(&new_path, &cur) {
        // Roll back immediately if swap fails.
        let _ = std::fs::rename(&old_path, &cur);
        return Err(anyhow::anyhow!("Error instalando la nueva versión: {e}"));
    }

    let pending_path = cur.with_file_name(UPDATE_PENDING_NAME);
    let ok_path = cur.with_file_name(UPDATE_OK_NAME);
    let _ = std::fs::remove_file(&ok_path);
    let _ = std::fs::write(&pending_path, info.version.as_bytes());

    update_display_version(&info.version);

    // Pass current PID so the new instance waits for our SingleInstance mutex to be released,
    // and ask it to confirm startup only after its window is open and stable.
    let pid = std::process::id().to_string();
    let child = match std::process::Command::new(&cur)
        .args(["--wait-pid", &pid, "--confirm-update"])
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            // Immediate spawn failure: restore previous executable right away.
            let _ = std::fs::rename(&cur, cur.with_file_name(FAILED_EXE_NAME));
            let _ = std::fs::rename(&old_path, &cur);
            let _ = std::fs::remove_file(&pending_path);
            return Err(anyhow::anyhow!(
                "No se pudo iniciar la nueva versión ({e}); se restauró la anterior."
            ));
        }
    };

    // Launch the OLD, known-good binary as an independent watchdog so rollback never
    // depends on the new version being able to start.
    let new_pid = child.id().to_string();
    let cur_str = cur.to_string_lossy().to_string();
    let _ = std::process::Command::new(&old_path)
        .args(["--watch-update", &new_pid, &cur_str])
        .spawn();
    Ok(true)
}

/// Checks if a Windows PID is still running.
#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, GetExitCodeProcess,
    };
    const STILL_ACTIVE: u32 = 259;
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code).is_ok();
        let _ = CloseHandle(handle);
        ok && code == STILL_ACTIVE
    }
}

/// Restores `target_exe` from `backup_exe` (preserving the broken binary as `vigia.failed.exe`).
pub fn restore_from_backup(backup_exe: &Path, target_exe: &Path) -> Result<()> {
    let failed_path = target_exe.with_file_name(FAILED_EXE_NAME);
    let _ = std::fs::remove_file(&failed_path);
    if target_exe.exists() {
        let _ = std::fs::rename(target_exe, &failed_path);
    }
    std::fs::copy(backup_exe, target_exe)
        .context("No se pudo restaurar la versión anterior desde vigia.old.exe")?;
    let _ = std::fs::remove_file(target_exe.with_file_name(UPDATE_PENDING_NAME));
    Ok(())
}

/// Independent watchdog executed by the previous (`vigia.old.exe`) binary.
/// Returns `Ok(true)` if the new version confirmed healthy startup, or `Ok(false)` if rolled back/timed out.
pub fn watch_update(new_pid: u32, target_exe: &Path, timeout_secs: u64, relaunch: bool) -> Result<bool> {
    let ok_path = target_exe.with_file_name(UPDATE_OK_NAME);
    let pending_path = target_exe.with_file_name(UPDATE_PENDING_NAME);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);

    while std::time::Instant::now() < deadline {
        if ok_path.exists() {
            let _ = std::fs::remove_file(&pending_path);
            return Ok(true);
        }
        if !is_pid_alive(new_pid) {
            let self_exe = std::env::current_exe().unwrap_or_else(|_| target_exe.with_file_name(OLD_EXE_NAME));
            restore_from_backup(&self_exe, target_exe)?;
            if relaunch {
                let _ = std::process::Command::new(target_exe)
                    .arg("--rollback-notice")
                    .spawn();
            }
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    // Timed out while process is still alive without confirmation: keep vigia.old.exe intact.
    Ok(false)
}

/// Manual rollback requested from Settings when `vigia.old.exe` exists.
pub fn rollback_to_previous() -> Result<bool> {
    let cur = std::env::current_exe().context("No se pudo obtener la ruta actual")?;
    if let Some(dir) = cur.parent()
        && !can_write_install_dir(dir)
    {
        anyhow::bail!("La carpeta de Vigía está protegida. Reabre Vigía como administrador.");
    }
    let old_path = cur.with_file_name(OLD_EXE_NAME);
    if !old_path.exists() {
        anyhow::bail!("No hay ninguna versión anterior guardada para restaurar.");
    }
    let failed_path = cur.with_file_name(FAILED_EXE_NAME);
    let _ = std::fs::remove_file(&failed_path);
    std::fs::rename(&cur, &failed_path)
        .context("No se pudo apartar el ejecutable actual")?;
    if let Err(e) = std::fs::rename(&old_path, &cur) {
        let _ = std::fs::rename(&failed_path, &cur);
        return Err(anyhow::anyhow!("No se pudo restaurar la versión anterior: {e}"));
    }
    let _ = std::fs::remove_file(cur.with_file_name(UPDATE_PENDING_NAME));
    let _ = std::fs::remove_file(cur.with_file_name(UPDATE_OK_NAME));
    let pid = std::process::id().to_string();
    std::process::Command::new(&cur)
        .args(["--wait-pid", &pid])
        .spawn()
        .context("Versión anterior restaurada, pero no se pudo reiniciar Vigía")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert_eq!(parse_semver("v0.1.0"), Some((0, 1, 0, None)));
        assert_eq!(
            parse_semver("1.2.3-beta.1"),
            Some((1, 2, 3, Some("beta.1".into())))
        );
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.1.9", "0.2.0"));
        assert!(is_newer("0.9.9", "1.0.0"));
        assert!(is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(is_newer("1.0.0-rc.2", "1.0.0-rc.10"));
        assert!(is_newer("1.0.0-alpha.1", "1.0.0-beta.1"));
        assert!(!is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(!is_newer("0.1.0", "v0.1.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
    }

    #[test]
    fn sha256sums_parser() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let body = format!("\u{feff}{digest}  Vigia_0.6.4_windows_x64.exe\n");
        assert_eq!(
            parse_sha256sums_line(&body, "Vigia_0.6.4_windows_x64.exe"),
            Some(digest.to_string())
        );
        let legacy = format!("{digest}  vigia-0.4.0-windows-x64.exe\n");
        assert_eq!(
            parse_sha256sums_line(&legacy, "vigia-0.4.0-windows-x64.exe"),
            Some(digest.to_string())
        );
        assert_eq!(parse_sha256sums_line(&body, "other.exe"), None);
    }

    #[test]
    fn picks_real_release_exe_not_zip_or_setup() {
        let assets = vec![
            GhAsset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://example/sums".into(),
            },
            GhAsset {
                name: "vigia-0.6.3-windows-x64-portable.zip".into(),
                browser_download_url: "https://example/zip".into(),
            },
            GhAsset {
                name: "vigia-0.6.3-windows-x64-setup.exe".into(),
                browser_download_url: "https://example/setup".into(),
            },
            GhAsset {
                name: "vigia-0.6.3-windows-x64.exe".into(),
                browser_download_url: "https://example/exe".into(),
            },
        ];
        assert_eq!(
            pick_windows_exe_asset(&assets).map(|a| a.name.as_str()),
            Some("vigia-0.6.3-windows-x64.exe")
        );
    }

    #[test]
    fn rollback_and_cleanup_wait_for_confirmation() {
        let dir = std::env::temp_dir().join(format!("vigia_upd_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("vigia.exe");
        let old = dir.join(OLD_EXE_NAME);
        let pending = dir.join(UPDATE_PENDING_NAME);
        let ok = dir.join(UPDATE_OK_NAME);
        let failed = dir.join(FAILED_EXE_NAME);

        std::fs::write(&old, b"OLD_VERSION").unwrap();
        std::fs::write(&target, b"BROKEN_NEW_VERSION").unwrap();
        std::fs::write(&pending, b"0.9.9").unwrap();

        // While pending exists, cleanup must NOT delete vigia.old.exe.
        cleanup_old_exe_in_dir(&dir);
        assert!(old.exists());

        // Simulate rollback from backup.
        restore_from_backup(&old, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"OLD_VERSION");
        assert_eq!(std::fs::read(&failed).unwrap(), b"BROKEN_NEW_VERSION");
        assert!(!pending.exists());

        // Once confirmed via vigia.update.ok and no pending marker, cleanup deletes vigia.old.exe.
        std::fs::write(&ok, b"ok").unwrap();
        cleanup_old_exe_in_dir(&dir);
        assert!(!old.exists());
        assert!(!ok.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn watch_update_detects_confirmation_file() {
        let dir = std::env::temp_dir().join(format!("vigia_watch_ok_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("vigia.exe");
        let pending = dir.join(UPDATE_PENDING_NAME);
        let ok = dir.join(UPDATE_OK_NAME);
        std::fs::write(&target, b"NEW_OK").unwrap();
        std::fs::write(&pending, b"0.9.9").unwrap();
        std::fs::write(&ok, b"ok").unwrap();

        assert!(watch_update(std::process::id(), &target, 3, false).unwrap());
        assert!(!pending.exists());
        assert_eq!(std::fs::read(&target).unwrap(), b"NEW_OK");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
