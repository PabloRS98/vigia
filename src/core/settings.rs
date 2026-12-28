//! Persistent user settings stored in %LOCALAPPDATA%\Vigia\settings.json.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}


#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub refresh_ms: u64,
    pub restore_point_before_changes: bool,
    pub replace_taskmgr: bool,
    pub start_page: String,
    pub group_processes: bool,
    pub check_updates_on_start: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            refresh_ms: 1000,
            restore_point_before_changes: true,
            replace_taskmgr: false,
            start_page: "home".to_string(),
            group_processes: true,
            check_updates_on_start: true,
        }
    }
}

impl Settings {
    pub fn data_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Vigia")
    }

    pub fn path() -> PathBuf {
        Self::data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let p = Self::path();
        let Ok(raw) = std::fs::read_to_string(p) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let dir = Self::data_dir();
        std::fs::create_dir_all(&dir).context("No se pudo crear la carpeta de datos de Vigía")?;
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(Self::path(), json).context("No se pudo guardar settings.json")?;
        Ok(())
    }
}
