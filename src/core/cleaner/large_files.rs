//! Large file scanner (top 100 files >= 100 MB, skips reparse points).

use std::os::windows::fs::MetadataExt;
use std::path::Path;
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

pub fn scan_large_files(root: &Path) -> Vec<LargeFile> {
    let mut found: Vec<LargeFile> = Vec::new();
    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            // Skip junctions/symlinks/OneDrive placeholders.
            if let Ok(m) = e.metadata()
                && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return false;
                }
            true
        });

    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        if len >= MIN_LARGE_BYTES {
            let name = entry.file_name().to_string_lossy().to_string();
            found.push(LargeFile {
                path: entry.path().to_string_lossy().to_string(),
                name,
                bytes: len,
            });
        }
    }

    found.sort_by_key(|f| std::cmp::Reverse(f.bytes));
    found.truncate(MAX_RESULTS);
    found
}
