//! Cleaner execution helpers (respects min_age_hours and never removes root directories).

use crate::core::cleaner::glob::{CleanTarget, expand_pattern, is_older_than};
use crate::core::cleaner::rules::{CleanKind, CleanRule, find_rule};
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
    for id in ids {
        let Some(rule) = find_rule(id) else {
            continue;
        };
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
            let res = unsafe {
                SHEmptyRecycleBinW(
                    None,
                    None,
                    SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
                )
            };
            if res.is_ok() {
                s.notes.push("Papelera vaciada".into());
            } else {
                s.notes.push("Papelera ya vacía o sin acceso".into());
            }
            s
        }
        CleanKind::WindowsUpdate => {
            let _ = run_hidden("sc.exe", &["stop", "wuauserv"]);
            let _ = run_hidden("sc.exe", &["stop", "bits"]);
            let s = clean_patterns(rule);
            let _ = run_hidden("sc.exe", &["start", "wuauserv"]);
            let _ = run_hidden("sc.exe", &["start", "bits"]);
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
            match run_hidden("powercfg", &["/h", "off"]) {
                Ok(out) if out.status.success() => {
                    s.notes.push("Hibernación desactivada".into())
                }
                _ => s.notes.push("No se pudo desactivar la hibernación".into()),
            }
            s
        }
    }
}

fn clean_patterns(rule: &CleanRule) -> CleanSummary {
    let mut s = CleanSummary::default();
    for pat in rule.patterns {
        for target in expand_pattern(pat) {
            match target {
                CleanTarget::File(f) => {
                    let sub = clean_single_file(&f, rule.min_age_hours);
                    s.bytes_freed += sub.bytes_freed;
                    s.files_removed += sub.files_removed;
                    s.skipped += sub.skipped;
                }
                CleanTarget::DirTree(root) => {
                    let sub = clean_dir_tree(&root, rule.min_age_hours);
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
pub fn clean_dir_tree(root: &Path, min_age_hours: u64) -> CleanSummary {
    let mut s = CleanSummary::default();
    let mut dirs = Vec::new();
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        let p = entry.path();
        if entry.file_type().is_file() {
            if !is_older_than(p, min_age_hours) {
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
        } else if entry.file_type().is_dir() && p != root {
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
