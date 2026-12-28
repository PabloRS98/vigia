//! GitHub Releases auto-updater for Vigía.
//! Uses Windows built-in `curl.exe` (hidden via CREATE_NO_WINDOW) for zero extra TLS bloat.

use crate::core::winutil::run_hidden;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::PathBuf;

const REPO_API_LATEST: &str = "https://api.github.com/repos/PabloRS98/vigia/releases/latest";

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub download_url: String,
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

/// Parses a semantic version string like "v0.1.2" or "0.1.2" into (major, minor, patch).
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Returns true if `latest` is strictly newer than `current`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Removes leftover `vigia.old.exe` created by a previous in-place update.
pub fn cleanup_old_exe() {
    if let Ok(cur) = std::env::current_exe() {
        let old = cur.with_file_name("vigia.old.exe");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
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

    let download_url = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && n.contains("vigia")
        })
        .map(|a| a.browser_download_url.clone())
        .unwrap_or_default();

    let version = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    Ok(Some(UpdateInfo {
        version,
        tag: rel.tag_name,
        download_url,
        release_url: rel.html_url,
        notes: rel.body,
    }))
}

/// Downloads the new executable, swaps it in place with the running exe, and spawns the new process.
/// Returns `Ok(true)` if the new process was launched and the caller should quit.
pub fn download_and_install(url: &str) -> Result<bool> {
    if url.trim().is_empty() {
        anyhow::bail!("Esta versión no incluye un ejecutable directo.");
    }
    let allowed = url.starts_with("https://github.com/PabloRS98/vigia/")
        || url.starts_with("https://objects.githubusercontent.com/");
    if !allowed {
        anyhow::bail!("URL de actualización no permitida.");
    }

    let cur = std::env::current_exe().context("No se pudo obtener la ruta actual")?;
    if cur
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("\\target\\")
    {
        anyhow::bail!("No se puede autoactualizar una compilación de desarrollo (target\\).");
    }

    let new_path: PathBuf = cur.with_file_name("vigia.new.exe");
    let old_path: PathBuf = cur.with_file_name("vigia.old.exe");
    let _ = std::fs::remove_file(&new_path);

    let new_str = new_path.to_string_lossy().to_string();
    let out = run_hidden(
        "curl.exe",
        &[
            "-fsSL",
            "--proto",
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

    // Rename running executable out of the way, then move new executable into place.
    let _ = std::fs::remove_file(&old_path);
    std::fs::rename(&cur, &old_path)
        .context("No se pudo reemplazar el ejecutable actual (prueba como administrador)")?;
    if let Err(e) = std::fs::rename(&new_path, &cur) {
        // Roll back immediately if swap fails.
        let _ = std::fs::rename(&old_path, &cur);
        return Err(anyhow::anyhow!("Error instalando la nueva versión: {e}"));
    }

    // Pass current PID so the new instance waits for our SingleInstance mutex to be released.
    let pid = std::process::id().to_string();
    std::process::Command::new(&cur)
        .args(["--wait-pid", &pid])
        .spawn()
        .context("Actualización instalada, pero no se pudo reiniciar Vigía")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert_eq!(parse_semver("v0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver("1.2.3-beta.1"), Some((1, 2, 3)));
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.1.9", "0.2.0"));
        assert!(is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("0.1.0", "v0.1.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
    }
}
