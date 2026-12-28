//! Minimal path-pattern expander supporting `%ENV%`, single-segment `*`, file wildcards and trailing `\**`.

use std::path::{Path, PathBuf};

/// Expands `%VAR%` placeholders using process environment variables.
pub fn expand_env(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if let Ok(val) = std::env::var(var) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Simple wildcard matcher supporting `*` and `?` (case-insensitive for Windows paths).
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Resolved target produced from a cleaner pattern.
#[derive(Debug, Clone)]
pub enum CleanTarget {
    /// Recursively clean files inside this root directory (never remove the root itself).
    DirTree(PathBuf),
    /// Remove a single file.
    File(PathBuf),
}

/// Expands a cleaner pattern into concrete existing directories or files.
pub fn expand_pattern(raw: &str) -> Vec<CleanTarget> {
    let expanded = expand_env(raw);
    if expanded.contains('%') {
        return Vec::new();
    }

    let (base_pat, is_tree) = if let Some(stripped) = expanded.strip_suffix("\\**") {
        (stripped, true)
    } else if let Some(stripped) = expanded.strip_suffix("/**") {
        (stripped, true)
    } else {
        (expanded.as_str(), false)
    };

    let matched = expand_segments(base_pat);
    let mut targets = Vec::new();
    for p in matched {
        if is_tree {
            if p.is_dir() {
                targets.push(CleanTarget::DirTree(p));
            }
        } else if p.is_file() {
            targets.push(CleanTarget::File(p));
        }
    }
    targets
}

fn expand_segments(path_str: &str) -> Vec<PathBuf> {
    let parts: Vec<&str> = path_str.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let mut current = if parts[0].ends_with(':') {
        vec![PathBuf::from(format!("{}\\", parts[0]))]
    } else {
        vec![PathBuf::from(parts[0])]
    };

    for seg in &parts[1..] {
        let mut next = Vec::new();
        let has_wild = seg.contains('*') || seg.contains('?');
        for dir in &current {
            if has_wild {
                if let Ok(rd) = std::fs::read_dir(dir) {
                    for entry in rd.flatten() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if wildcard_match(seg, &name) {
                            next.push(entry.path());
                        }
                    }
                }
            } else {
                let candidate = dir.join(seg);
                if candidate.exists() {
                    next.push(candidate);
                }
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }
    current
}

/// Returns true if the file is at least `min_age_hours` old (or `min_age_hours == 0`).
pub fn is_older_than(path: &Path, min_age_hours: u64) -> bool {
    if min_age_hours == 0 {
        return true;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(age) = modified.elapsed() else {
        return false;
    };
    age.as_secs() >= min_age_hours * 3600
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_matching_works() {
        assert!(wildcard_match("thumbcache_*.db", "thumbcache_96.db"));
        assert!(wildcard_match("THUMBCACHE_*.DB", "thumbcache_idx.db"));
        assert!(!wildcard_match("thumbcache_*.db", "iconcache_96.db"));
        assert!(wildcard_match("Profile *", "Profile 1"));
    }

    #[test]
    fn env_expansion_replaces_known_var() {
        unsafe { std::env::set_var("VIGIA_TEST_VAR", "C:\\TestDir") };
        assert_eq!(
            expand_env("%VIGIA_TEST_VAR%\\Sub"),
            "C:\\TestDir\\Sub"
        );
        unsafe { std::env::remove_var("VIGIA_TEST_VAR") };
    }

    #[test]
    fn expand_pattern_finds_files_and_dirs() {
        let base = std::env::temp_dir().join(format!("vigia_glob_{}", std::process::id()));
        let sub = base.join("Default").join("Cache");
        let _ = std::fs::create_dir_all(&sub);
        let file = base.join("thumbcache_32.db");
        let _ = std::fs::write(&file, b"abc");

        let trees = expand_pattern(&format!("{}\\*\\Cache\\**", base.display()));
        assert_eq!(trees.len(), 1);
        let files = expand_pattern(&format!("{}\\thumbcache_*.db", base.display()));
        assert_eq!(files.len(), 1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
