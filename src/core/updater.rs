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
    for line in body.lines() {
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

    let (asset_name, download_url) = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && n.contains("vigia")
        })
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
}

/// Downloads the new executable, verifies SHA-256 when available, swaps it in place,
/// updates `DisplayVersion` in the uninstall registry key, and spawns the new process.
/// Returns `Ok(true)` if the new process was launched and the caller should quit.
pub fn download_and_install(info: &UpdateInfo) -> Result<bool> {
    let url = info.download_url.as_str();
    if url.trim().is_empty() {
        anyhow::bail!("Esta versión no incluye un ejecutable directo.");
    }
    if !is_allowed_github_url(url) {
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

    // Fail-closed SHA-256 verification when SHA256SUMS(.txt) is published.
    let Some(sum_url) = info.sha256_url.as_deref() else {
        let _ = std::fs::remove_file(&new_path);
        anyhow::bail!("La release no incluye SHA256SUMS.txt; descarga manualmente desde GitHub.");
    };
    if !is_allowed_github_url(sum_url) {
        let _ = std::fs::remove_file(&new_path);
        anyhow::bail!("URL de SHA256SUMS no permitida.");
    }
    let sum_res = run_hidden(
        "curl.exe",
        &[
            "-fsSL",
            "--proto",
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
        let _ = std::fs::remove_file(&new_path);
        anyhow::bail!("No se pudo verificar la integridad SHA-256 de la descarga.");
    }
    let body = String::from_utf8_lossy(&sum_res.stdout);
    let Some(expected) = parse_sha256sums_line(&body, &info.asset_name) else {
        let _ = std::fs::remove_file(&new_path);
        anyhow::bail!("SHA256SUMS.txt no contiene el hash del ejecutable.");
    };
    let actual = sha256_file(&new_path)?;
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

    update_display_version(&info.version);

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
        let body = format!("{digest}  vigia-0.4.0-windows-x64.exe\n");
        assert_eq!(
            parse_sha256sums_line(&body, "vigia-0.4.0-windows-x64.exe"),
            Some(digest.to_string())
        );
        assert_eq!(parse_sha256sums_line(&body, "other.exe"), None);
    }
}
