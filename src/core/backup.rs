//! Backup storage for tweak changes in %LOCALAPPDATA%\Vigia\backups\.

use crate::core::settings::Settings;
use anyhow::Result;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    /// "" / "reg" | "reg_key" | "service" | "task"
    #[serde(default)]
    pub entry_kind: String,
    pub hive: String,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub previous_value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFile {
    pub id: String,
    pub created_at: String,
    pub label: String,
    pub tweak_ids: Vec<String>,
    pub entries: Vec<BackupEntry>,
}

pub fn backups_dir() -> PathBuf {
    Settings::data_dir().join("backups")
}

pub fn list_backups() -> Vec<BackupFile> {
    let dir = backups_dir();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(b) = serde_json::from_str::<BackupFile>(&raw) {
                out.push(b);
            }
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

#[allow(dead_code)]
pub fn save_backup(label: &str, tweak_ids: Vec<String>, entries: Vec<BackupEntry>) -> Result<BackupFile> {
    let dir = backups_dir();
    std::fs::create_dir_all(&dir)?;
    let now = Local::now();
    let id = now.format("%Y%m%d-%H%M%S-%3f").to_string();
    let file = BackupFile {
        id: id.clone(),
        created_at: now.format("%d/%m/%Y %H:%M:%S").to_string(),
        label: label.to_string(),
        tweak_ids,
        entries,
    };
    let path = dir.join(format!("{id}.json"));
    std::fs::write(path, serde_json::to_string_pretty(&file)?)?;
    Ok(file)
}
