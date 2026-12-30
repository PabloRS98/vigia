//! Persistent user settings stored in %LOCALAPPDATA%\Vigia\settings.json.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomProcessGroup {
    pub name: String,
    pub pattern: String,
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
    pub background_tracking: bool,
    pub alerts_enabled: bool,
    pub advanced_mode: bool,
    pub custom_process_groups: Vec<CustomProcessGroup>,
    pub cleaner_exclusions: Vec<String>,
    pub cleaner_cookie_whitelist: Vec<String>,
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
            background_tracking: false,
            alerts_enabled: false,
            advanced_mode: false,
            custom_process_groups: Vec::new(),
            cleaner_exclusions: Vec::new(),
            cleaner_cookie_whitelist: Vec::new(),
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
