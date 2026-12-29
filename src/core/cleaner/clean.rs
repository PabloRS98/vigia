//! Cleaner execution helpers (respects min_age_hours and never removes root directories).

use crate::core::cleaner::browser_db::{clean_cookies_db, has_sqlite3, vacuum_sqlite_file};
use crate::core::cleaner::glob::{CleanTarget, expand_pattern, is_older_than};
use crate::core::cleaner::rules::{CleanKind, CleanRule, find_rule};
use crate::core::cleaner::scan::{query_recycle_bin, running_process_names};
use crate::core::services::{query_service_running, wait_for_service_stopped};
use crate::core::settings::Settings;
use crate::core::winutil::{run_hidden, run_powershell};
use std::path::Path;
use walkdir::WalkDir;
use windows::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
};

#[derive(Debug, Default, Clone)]
pub struct CleanSummary {
    pub bytes_freed: u64,
    pub files_removed: u64,
    pub skipped: u64,
    pub notes: Vec<String>,
}

/// Cleans the specified category IDs in the current privilege context.
pub fn clean_categories(ids: &[String]) -> CleanSummary {
    let mut total = CleanSummary::default();
    let running = running_process_names();
    for id in ids {
        let Some(rule) = find_rule(id) else {
            continue;
        };
        let proc_running = rule
            .skip_if_process
            .iter()
            .any(|p| running.contains(&p.to_ascii_lowercase()));
        if proc_running {
            total.notes.push(format!("Omitido (en ejecución): {}", rule.name));
            continue;
        }
        let s = clean_rule(rule);
        total.bytes_freed = total.bytes_freed.saturating_add(s.bytes_freed);
        total.files_removed = total.files_removed.saturating_add(s.files_removed);
        total.skipped = total.skipped.saturating_add(s.skipped);
        total.notes.extend(s.notes);
    }
    total
}

fn clean_rule(rule: &CleanRule) -> CleanSummary {
    match rule.kind {
        CleanKind::Files => clean_patterns(rule),
        CleanKind::RecycleBin => {
            let mut s = CleanSummary::default();
            let (before_bytes, before_count, _) = query_recycle_bin();
            let res = unsafe {
                SHEmptyRecycleBinW(
                    None,
                    None,
                    SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
                )
            };
            if res.is_ok() {
                s.bytes_freed = s.bytes_freed.saturating_add(before_bytes);
                s.files_removed = s.files_removed.saturating_add(before_count);
                s.notes.push("Papelera vaciada".into());
            } else {
                s.notes.push("Papelera ya vacía o sin acceso".into());
            }
            s
        }
        CleanKind::WindowsUpdate => {
            let wu_was_running = query_service_running("wuauserv") == Some(true);
            let bits_was_running = query_service_running("bits") == Some(true);
            if wu_was_running {
                let _ = run_hidden("sc.exe", &["stop", "wuauserv"]);
                let _ = wait_for_service_stopped("wuauserv", 8_000);
            }
            if bits_was_running {
                let _ = run_hidden("sc.exe", &["stop", "bits"]);
                let _ = wait_for_service_stopped("bits", 8_000);
            }
            let s = clean_patterns(rule);
            if wu_was_running {
                let _ = run_hidden("sc.exe", &["start", "wuauserv"]);
            }
            if bits_was_running {
                let _ = run_hidden("sc.exe", &["start", "bits"]);
            }
            s
        }
        CleanKind::DeliveryOpt => {
            let mut s = CleanSummary::default();
            match run_powershell("Delete-DeliveryOptimizationCache -Force -ErrorAction SilentlyContinue") {
                Ok(_) => s.notes.push("Caché de optimización de distribución limpiada".into()),
                Err(e) => s.notes.push(format!("Optimización de distribución: {e}")),
            }
            s
        }
        CleanKind::DismComponents => {
            let mut s = CleanSummary::default();
            match run_hidden("dism.exe", &["/Online", "/Cleanup-Image", "/StartComponentCleanup"]) {
                Ok(out) if out.status.success() => {
                    s.notes.push("Limpieza de componentes DISM completada".into())
                }
                _ => s.notes.push("DISM no pudo completarse".into()),
            }
            s
        }
        CleanKind::DisableHibernation => {
            let mut s = CleanSummary::default();
            let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            let hiber_path = Path::new(&sys_drive).join("hiberfil.sys");
            let before = std::fs::metadata(&hiber_path).map(|m| m.len()).unwrap_or(0);
            match run_hidden("powercfg", &["/h", "off"]) {
                Ok(out) if out.status.success() => {
                    if before > 0 && !hiber_path.exists() {
                        s.bytes_freed = s.bytes_freed.saturating_add(before);
                    }
                    s.notes.push("Hibernación desactivada".into());
                }
                _ => s.notes.push("No se pudo desactivar la hibernación".into()),
            }
            s
        }
        CleanKind::DnsFlush => {
            let mut s = CleanSummary::default();
            match run_hidden("ipconfig", &["/flushdns"]) {
                Ok(out) if out.status.success() => s.notes.push("Caché DNS vaciada".into()),
                _ => s.notes.push("No se pudo vaciar la caché DNS".into()),
            }
            s
        }
        CleanKind::BrowserCookies => {
            let mut s = CleanSummary::default();
            if !has_sqlite3() {
                s.notes
                    .push("Cookies omitidas: sqlite3.exe no está instalado en PATH".into());
                return s;
            }
            let whitelist = Settings::load().cleaner_cookie_whitelist;
            for pat in rule.patterns {
                for target in expand_pattern(pat) {
                    if let CleanTarget::File(f) = target
                        && !is_reparse_point(&f)
                    {
                        match clean_cookies_db(&f, &whitelist) {
                            Ok(saved) => {
                                s.bytes_freed = s.bytes_freed.saturating_add(saved);
                                s.files_removed += 1;
                            }
                            Err(_) => s.skipped += 1,
                        }
                    }
                }
            }
            s.notes.push("Cookies limpiadas respetando whitelist".into());
            s
        }
        CleanKind::SqliteVacuum => {
            let mut s = CleanSummary::default();
            if !has_sqlite3() {
                s.notes
                    .push("VACUUM omitido: sqlite3.exe no está instalado en PATH".into());
                return s;
            }
            for pat in rule.patterns {
                for target in expand_pattern(pat) {
                    if let CleanTarget::File(f) = target
                        && !is_reparse_point(&f)
                    {
                        match vacuum_sqlite_file(&f) {
                            Ok(saved) => {
                                s.bytes_freed = s.bytes_freed.saturating_add(saved);
                                s.files_removed += 1;
                            }
                            Err(_) => s.skipped += 1,
                        }
                    }
                }
            }
            s.notes.push("Bases SQLite compactadas (VACUUM)".into());
            s
        }
    }
}

fn load_exclusions() -> Vec<String> {
    Settings::load()
        .cleaner_exclusions
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn is_excluded(path: &Path, exclusions: &[String]) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    let low = path.to_string_lossy().to_ascii_lowercase();
    exclusions.iter().any(|ex| low.contains(ex))
}

fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink() || (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
        .unwrap_or(false)
}

fn clean_patterns(rule: &CleanRule) -> CleanSummary {
    let mut s = CleanSummary::default();
    let exclusions = load_exclusions();
    for pat in rule.patterns {
        for target in expand_pattern(pat) {
            match target {
                CleanTarget::File(f) => {
                    if is_excluded(&f, &exclusions) || is_reparse_point(&f) {
                        s.skipped += 1;
                        continue;
                    }
                    let sub = clean_single_file(&f, rule.min_age_hours);
                    s.bytes_freed += sub.bytes_freed;
                    s.files_removed += sub.files_removed;
                    s.skipped += sub.skipped;
                }
                CleanTarget::DirTree(root) => {
                    if is_reparse_point(&root) {
                        s.skipped += 1;
                        continue;
                    }
                    let sub = clean_dir_tree_with_exclusions(&root, rule.min_age_hours, &exclusions);
                    s.bytes_freed += sub.bytes_freed;
                    s.files_removed += sub.files_removed;
                    s.skipped += sub.skipped;
                }
            }
        }
    }
    s
}

fn clean_single_file(path: &Path, min_age_hours: u64) -> CleanSummary {
    let mut s = CleanSummary::default();
    if !is_older_than(path, min_age_hours) {
        s.skipped += 1;
        return s;
    }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    match std::fs::remove_file(path) {
        Ok(()) => {
            s.bytes_freed += size;
            s.files_removed += 1;
        }
        Err(_) => s.skipped += 1,
    }
    s
}

/// Removes files older than `min_age_hours` and then empty subdirectories, preserving `root`.
#[cfg(test)]
pub fn clean_dir_tree(root: &Path, min_age_hours: u64) -> CleanSummary {
    clean_dir_tree_with_exclusions(root, min_age_hours, &[])
}

fn clean_dir_tree_with_exclusions(
    root: &Path,
    min_age_hours: u64,
    exclusions: &[String],
) -> CleanSummary {
    let mut s = CleanSummary::default();
    let mut dirs = Vec::new();
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        let p = entry.path();
        if entry.file_type().is_file() {
            if is_excluded(p, exclusions) || !is_older_than(p, min_age_hours) {
                s.skipped += 1;
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            match std::fs::remove_file(p) {
                Ok(()) => {
                    s.bytes_freed += size;
                    s.files_removed += 1;
                }
                Err(_) => s.skipped += 1,
            }
        } else if entry.file_type().is_dir() && p != root && !is_excluded(p, exclusions) {
            dirs.push(p.to_path_buf());
        }
    }
    // Remove deepest empty directories first; never remove `root`.
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = std::fs::remove_dir(d);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_dir_tree_preserves_root_and_respects_age() {
        let root = std::env::temp_dir().join(format!("vigia_clean_test_{}", std::process::id()));
        let sub = root.join("nested");
        let _ = std::fs::create_dir_all(&sub);
        let f = sub.join("recent.tmp");
        let _ = std::fs::write(&f, b"hello");

        // With 24h min age, fresh file must be skipped.
        let s1 = clean_dir_tree(&root, 24);
        assert_eq!(s1.files_removed, 0);
        assert_eq!(s1.skipped, 1);
        assert!(root.exists());
        assert!(f.exists());

        // With 0h min age, file and empty nested dir are removed, root stays.
        let s2 = clean_dir_tree(&root, 0);
        assert_eq!(s2.files_removed, 1);
        assert_eq!(s2.bytes_freed, 5);
        assert!(root.exists());
        assert!(!sub.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
