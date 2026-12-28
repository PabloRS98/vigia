//! Large file scanner (top 100 files >= 100 MB, skips reparse points) with live progress & cancel.

use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use walkdir::WalkDir;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const MIN_LARGE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_RESULTS: usize = 100;

#[derive(Debug, Clone)]
pub struct LargeFile {
    pub path: String,
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub files_scanned: u64,
    pub matches_found: usize,
    pub current_dir: String,
    pub elapsed_secs: f32,
}

pub fn scan_large_files_with_progress<F>(
    root: &Path,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> (Vec<LargeFile>, u64, bool)
where
    F: FnMut(ScanProgress),
{
    let started = Instant::now();
    let mut last_report = Instant::now();
    let mut scanned = 0u64;
    let mut current_dir = root.to_string_lossy().to_string();
    let mut found: Vec<LargeFile> = Vec::new();

    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if let Ok(m) = e.metadata()
                && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            {
                return false;
            }
            true
        });

    let mut cancelled = false;
    for entry in walker.flatten() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if entry.file_type().is_dir() {
            current_dir = entry.path().to_string_lossy().to_string();
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        scanned += 1;
        if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            if len >= MIN_LARGE_BYTES {
                found.push(LargeFile {
                    path: entry.path().to_string_lossy().to_string(),
                    name: entry.file_name().to_string_lossy().to_string(),
                    bytes: len,
                });
            }
        }
        if last_report.elapsed().as_millis() >= 150 {
            last_report = Instant::now();
            on_progress(ScanProgress {
                files_scanned: scanned,
                matches_found: found.len(),
                current_dir: current_dir.clone(),
                elapsed_secs: started.elapsed().as_secs_f32(),
            });
        }
    }

    found.sort_by_key(|f| std::cmp::Reverse(f.bytes));
    found.truncate(MAX_RESULTS);
    (found, scanned, cancelled)
}
