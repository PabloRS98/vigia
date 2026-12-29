//! Read-only cleaner analyzer: estimates reclaimable bytes and file counts per category.

use crate::core::cleaner::glob::{CleanTarget, expand_pattern, is_older_than};
use crate::core::cleaner::rules::{CleanKind, CleanRule, rules};
use crate::core::settings::Settings;
use std::collections::HashSet;
use std::path::Path;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use walkdir::WalkDir;
use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ScanEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub admin: bool,
    pub recommended: bool,
    pub bytes: u64,
    pub file_count: u64,
    pub size_unknown: bool,
    pub skipped_browser_open: bool,
}

/// Scans all cleaner categories without modifying any files.
pub fn scan_all() -> Vec<ScanEntry> {
    let running = running_process_names();
    rules().iter().map(|r| scan_rule(r, &running)).collect()
}

/// Quick scan of only recommended non-admin categories for the Home dashboard.
pub fn scan_recommended_bytes() -> u64 {
    let running = running_process_names();
    rules()
        .iter()
        .filter(|r| r.recommended)
        .map(|r| scan_rule(r, &running).bytes)
        .sum()
}

pub fn scan_rule(rule: &CleanRule, running: &HashSet<String>) -> ScanEntry {
    let browser_open = rule
        .skip_if_process
        .iter()
        .any(|p| running.contains(&p.to_ascii_lowercase()));

    if browser_open {
        return ScanEntry {
            id: rule.id.into(),
            name: rule.name.into(),
            description: rule.description.into(),
            admin: rule.admin,
            recommended: rule.recommended,
            bytes: 0,
            file_count: 0,
            size_unknown: false,
            skipped_browser_open: true,
        };
    }

    let (bytes, file_count, size_unknown) = match rule.kind {
        CleanKind::Files | CleanKind::WindowsUpdate => scan_patterns(rule),
        CleanKind::RecycleBin => query_recycle_bin(),
        CleanKind::DeliveryOpt
        | CleanKind::DismComponents
        | CleanKind::DnsFlush
        | CleanKind::BrowserCookies
        | CleanKind::SqliteVacuum => (0, 0, true),
        CleanKind::DisableHibernation => {
            let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            let p = Path::new(&sys_drive).join("hiberfil.sys");
            match std::fs::metadata(p) {
                Ok(m) => (m.len(), 1, false),
                Err(_) => (0, 0, false),
            }
        }
    };

    ScanEntry {
        id: rule.id.into(),
        name: rule.name.into(),
        description: rule.description.into(),
        admin: rule.admin,
        recommended: rule.recommended,
        bytes,
        file_count,
        size_unknown,
        skipped_browser_open: false,
    }
}

fn scan_patterns(rule: &CleanRule) -> (u64, u64, bool) {
    let exclusions: Vec<String> = Settings::load()
        .cleaner_exclusions
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let is_excluded = |p: &Path| -> bool {
        if exclusions.is_empty() {
            return false;
        }
        let low = p.to_string_lossy().to_ascii_lowercase();
        exclusions.iter().any(|ex| low.contains(ex))
    };
    let mut bytes = 0u64;
    let mut count = 0u64;
    for pat in rule.patterns {
        for target in expand_pattern(pat) {
            match target {
                CleanTarget::File(f) => {
                    if !is_excluded(&f)
                        && is_older_than(&f, rule.min_age_hours)
                        && let Ok(m) = std::fs::metadata(&f) {
                            bytes = bytes.saturating_add(m.len());
                            count += 1;
                        }
                }
                CleanTarget::DirTree(root) => {
                    for entry in WalkDir::new(&root).follow_links(false).into_iter().flatten() {
                        if entry.file_type().is_file()
                            && !is_excluded(entry.path())
                            && is_older_than(entry.path(), rule.min_age_hours)
                            && let Ok(m) = entry.metadata() {
                                bytes = bytes.saturating_add(m.len());
                                count += 1;
                            }
                    }
                }
            }
        }
    }
    (bytes, count, false)
}

pub(crate) fn query_recycle_bin() -> (u64, u64, bool) {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    let res = unsafe { SHQueryRecycleBinW(None, &mut info) };
    if res.is_ok() {
        (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64, false)
    } else {
        (0, 0, true)
    }
}

pub(crate) fn running_process_names() -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(mut sys) = System::new_with_specifics(sysinfo::RefreshKind::nothing()) {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        for p in sys.processes().values() {
            set.insert(p.name().to_string_lossy().to_ascii_lowercase());
        }
    }
    set
}
