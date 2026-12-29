//! Duplicate file finder using a 3-stage pipeline:
//! exact byte size -> first 4 KB SHA-256 -> full SHA-256.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use walkdir::WalkDir;

const MIN_SIZE_BYTES: u64 = 1024 * 1024; // 1 MB default floor for fast scans

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub bytes_each: u64,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct DupProgress {
    pub files_scanned: u64,
    pub groups_found: usize,
    pub elapsed_secs: f32,
}

/// Scans `root` for duplicate files ≥ `min_bytes` without following symlinks.
pub fn find_duplicates_with_progress<F>(
    root: &Path,
    min_bytes: u64,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> (Vec<DuplicateGroup>, u64, bool)
where
    F: FnMut(DupProgress),
{
    let start = Instant::now();
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut scanned = 0u64;
    let mut last_report = Instant::now();

    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) {
            return (Vec::new(), scanned, true);
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        scanned += 1;
        if len >= min_bytes {
            by_size.entry(len).or_default().push(entry.into_path());
        }
        if last_report.elapsed().as_millis() >= 250 {
            on_progress(DupProgress {
                files_scanned: scanned,
                groups_found: 0,
                elapsed_secs: start.elapsed().as_secs_f32(),
            });
            last_report = Instant::now();
        }
    }

    // Stage 2: prefix hash (first 4 KB) for size collisions.
    let mut groups: Vec<DuplicateGroup> = Vec::new();
    for (size, paths) in by_size.into_iter().filter(|(_, v)| v.len() >= 2) {
        if cancel.load(Ordering::Relaxed) {
            return (groups, scanned, true);
        }
        let mut by_prefix: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Ok(h) = hash_prefix(&p) {
                by_prefix.entry(h).or_default().push(p);
            }
        }
        // Stage 3: full SHA-256 for prefix collisions.
        for (_, candidates) in by_prefix.into_iter().filter(|(_, v)| v.len() >= 2) {
            if cancel.load(Ordering::Relaxed) {
                return (groups, scanned, true);
            }
            let mut by_full: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
            for p in candidates {
                if cancel.load(Ordering::Relaxed) {
                    return (groups, scanned, true);
                }
                if let Ok(h) = hash_full(&p, &cancel) {
                    by_full.entry(h).or_default().push(p);
                }
            }
            for (_, exact) in by_full.into_iter().filter(|(_, v)| v.len() >= 2) {
                groups.push(DuplicateGroup {
                    bytes_each: size,
                    paths: exact,
                });
            }
        }
        if last_report.elapsed().as_millis() >= 250 {
            on_progress(DupProgress {
                files_scanned: scanned,
                groups_found: groups.len(),
                elapsed_secs: start.elapsed().as_secs_f32(),
            });
            last_report = Instant::now();
        }
    }

    groups.sort_by_key(|g| std::cmp::Reverse(g.bytes_each * (g.paths.len() as u64 - 1)));
    (groups, scanned, false)
}

pub fn default_min_bytes() -> u64 {
    MIN_SIZE_BYTES
}

fn hash_prefix(path: &Path) -> std::io::Result<[u8; 32]> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = [0u8; 4096];
    let n = file.read(&mut buf)?;
    let digest = Sha256::digest(&buf[..n]);
    Ok(digest.into())
}

fn hash_full(path: &Path, cancel: &AtomicBool) -> std::io::Result<[u8; 32]> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "cancelled",
            ));
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_exact_duplicates() {
        let tmp = std::env::temp_dir().join(format!("vigia_dup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("a.bin"), b"same-content-12345").unwrap();
        std::fs::write(tmp.join("b.bin"), b"same-content-12345").unwrap();
        std::fs::write(tmp.join("c.bin"), b"diff-content-99999").unwrap();

        let (groups, scanned, cancelled) =
            find_duplicates_with_progress(&tmp, 1, Arc::new(AtomicBool::new(false)), |_| {});
        assert!(!cancelled);
        assert_eq!(scanned, 3);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].paths.len(), 2);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
