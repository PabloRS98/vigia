//! Post-uninstall leftovers scanner with confidence scoring and 14-day reversible quarantine.

use crate::core::settings::Settings;
use anyhow::{Context, Result};
use chrono::{Duration, Local};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct LeftoverItem {
    pub path: PathBuf,
    pub confidence: u8, // 0..=100
    pub reason: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineItem {
    pub original_path: String,
    pub stored_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineEntry {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub expires_at: String,
    pub items: Vec<QuarantineItem>,
}

pub fn quarantine_dir() -> PathBuf {
    Settings::data_dir().join("quarantine")
}

const VENDOR_BLOCKLIST: &[&str] = &[
    "microsoft",
    "windows",
    "google",
    "adobe",
    "apple",
    "nvidia",
    "intel",
    "amd",
    "mozilla",
    "valve",
    "steam",
    "common",
    "system",
    "programs",
];

/// Computes a conservative confidence score (0..=100) for a folder matching an app name.
/// Never matches short prefixes of the app name or bare vendor names to avoid false positives.
pub fn score_folder_match(folder_name: &str, app_name: &str, _publisher: &str) -> u8 {
    let f = normalize_token(folder_name);
    let a = normalize_token(app_name);
    if f.len() < 4 || a.len() < 4 {
        return 0;
    }
    if VENDOR_BLOCKLIST.contains(&f.as_str()) {
        return 0;
    }
    if f == a {
        return 95;
    }
    // Only match when the folder name starts with the full app name (e.g. "DiscordPTB" for "Discord").
    if a.len() >= 5 && f.starts_with(&a) {
        return 80;
    }
    0
}

fn normalize_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Scans standard AppData / ProgramData roots for folders likely left behind by `app_name`.
pub fn scan_leftovers(app_name: &str, publisher: &str) -> Vec<LeftoverItem> {
    let mut roots = Vec::new();
    for var in ["APPDATA", "LOCALAPPDATA", "ProgramData"] {
        if let Some(v) = std::env::var_os(var) {
            roots.push(PathBuf::from(v));
        }
    }

    let mut found = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let score = score_folder_match(name, app_name, publisher);
            if score < 55 {
                continue;
            }
            let bytes = shallow_dir_bytes(&path);
            let reason = if score >= 80 {
                "Coincidencia alta por nombre"
            } else if score >= 68 {
                "Coincidencia media por nombre"
            } else {
                "Coincidencia por editor"
            }
            .to_string();
            found.push(LeftoverItem {
                path,
                confidence: score,
                reason,
                bytes,
            });
        }
    }
    found.sort_by(|a, b| b.confidence.cmp(&a.confidence).then(b.bytes.cmp(&a.bytes)));
    found
}

fn shallow_dir_bytes(root: &Path) -> u64 {
    walkdir::WalkDir::new(root)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .take(500)
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

/// Moves the given paths into a 14-day reversible quarantine folder under `%LOCALAPPDATA%\Vigia\quarantine`.
pub fn quarantine_paths(paths: &[PathBuf], label: &str) -> Result<QuarantineEntry> {
    let now = Local::now();
    let id = now.format("%Y%m%d-%H%M%S-%3f").to_string();
    let entry_dir = quarantine_dir().join(&id);
    std::fs::create_dir_all(&entry_dir)?;

    let mut items = Vec::new();
    for (idx, src) in paths.iter().enumerate() {
        if !src.exists() {
            continue;
        }
        let base = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("item");
        let stored_name = format!("{idx}_{base}");
        let dst = entry_dir.join(&stored_name);
        if std::fs::rename(src, &dst).is_ok() {
            items.push(QuarantineItem {
                original_path: src.to_string_lossy().to_string(),
                stored_name,
            });
        }
    }

    if items.is_empty() {
        let _ = std::fs::remove_dir_all(&entry_dir);
        anyhow::bail!("No se pudo mover ningún elemento a cuarentena (puede requerir permisos o estar en otro disco)");
    }

    let entry = QuarantineEntry {
        id: id.clone(),
        label: label.to_string(),
        created_at: now.format("%d/%m/%Y %H:%M").to_string(),
        expires_at: (now + Duration::days(14)).format("%Y-%m-%d").to_string(),
        items,
    };
    let manifest = entry_dir.join("manifest.json");
    std::fs::write(manifest, serde_json::to_string_pretty(&entry)?)?;
    Ok(entry)
}

fn is_single_normal_segment(s: &str) -> bool {
    let mut comps = Path::new(s).components();
    matches!(comps.next(), Some(std::path::Component::Normal(_))) && comps.next().is_none()
}

#[allow(dead_code)]
pub fn list_quarantine() -> Vec<QuarantineEntry> {
    let Ok(rd) = std::fs::read_dir(quarantine_dir()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let manifest = entry.path().join("manifest.json");
        if let Ok(raw) = std::fs::read_to_string(manifest)
            && let Ok(q) = serde_json::from_str::<QuarantineEntry>(&raw)
        {
            out.push(q);
        }
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

#[allow(dead_code)]
pub fn restore_quarantine(id: &str) -> Result<usize> {
    if !is_single_normal_segment(id) {
        anyhow::bail!("ID de cuarentena no válido");
    }
    let entry_dir = quarantine_dir().join(id);
    let manifest = entry_dir.join("manifest.json");
    let raw = std::fs::read_to_string(&manifest).context("Manifiesto de cuarentena no encontrado")?;
    let entry: QuarantineEntry = serde_json::from_str(&raw)?;
    let mut restored = 0usize;
    let mut failed = 0usize;
    for item in &entry.items {
        if !is_single_normal_segment(&item.stored_name) {
            failed += 1;
            continue;
        }
        let src = entry_dir.join(&item.stored_name);
        let dst = PathBuf::from(&item.original_path);
        if src.exists() && !dst.exists() {
            if let Some(parent) = dst.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::rename(&src, &dst).is_ok() {
                restored += 1;
            } else {
                failed += 1;
            }
        } else {
            failed += 1;
        }
    }
    // Only remove quarantine directory if every item was successfully restored.
    if failed == 0 {
        let _ = std::fs::remove_dir_all(&entry_dir);
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confidence_scoring() {
        assert_eq!(score_folder_match("Spotify", "Spotify", "Spotify AB"), 95);
        assert!(score_folder_match("DiscordPTB", "Discord", "Discord Inc.") >= 68);
        assert_eq!(score_folder_match("ab", "ab", "ab"), 0);
    }

    #[test]
    fn quarantine_and_restore_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("vigia_qtest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("leftover.txt");
        std::fs::write(&file, b"data").unwrap();

        let entry = quarantine_paths(std::slice::from_ref(&file), "TestApp").unwrap();
        assert!(!file.exists());
        assert_eq!(entry.items.len(), 1);

        let restored = restore_quarantine(&entry.id).unwrap();
        assert_eq!(restored, 1);
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
