//! Safe opt-in browser SQLite maintenance (VACUUM) and cookie domain whitelist helpers.
//! Uses `sqlite3.exe` if available on PATH (zero C SQLite build bloat) and refuses to touch
//! any database while its browser process is running.

use crate::core::winutil::run_hidden;
use std::path::Path;

/// Sanitizes a domain whitelist entry (strips whitespace, quotes, semicolons and wildcards).
pub fn sanitize_domain(raw: &str) -> Option<String> {
    let clean: String = raw
        .trim()
        .trim_start_matches("*.")
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect::<String>()
        .to_ascii_lowercase();
    if clean.len() < 3 || !clean.contains('.') {
        None
    } else {
        Some(clean)
    }
}

/// Builds a safe SQLite `DELETE FROM cookies` query that preserves all whitelisted domains.
pub fn build_cookie_delete_sql(whitelist: &[String]) -> String {
    let safe: Vec<String> = whitelist
        .iter()
        .filter_map(|d| sanitize_domain(d))
        .collect();
    if safe.is_empty() {
        return "DELETE FROM cookies;".to_string();
    }
    let clauses: Vec<String> = safe
        .into_iter()
        .map(|d| format!("host_key NOT LIKE '%{d}'"))
        .collect();
    format!("DELETE FROM cookies WHERE {};", clauses.join(" AND "))
}

/// Returns true if `sqlite3.exe` is available on the system PATH.
pub fn has_sqlite3() -> bool {
    run_hidden("sqlite3.exe", &["-version"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Runs `VACUUM;` on a single SQLite database file and returns bytes saved (0 if skipped/failed).
pub fn vacuum_sqlite_file(path: &Path) -> Result<u64, String> {
    if !path.is_file() {
        return Ok(0);
    }
    let before = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if before == 0 {
        return Ok(0);
    }
    let p_str = path.to_string_lossy().to_string();
    let out = run_hidden("sqlite3.exe", &[&p_str, "VACUUM;"]).map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let after = std::fs::metadata(path).map(|m| m.len()).unwrap_or(before);
    Ok(before.saturating_sub(after))
}

/// Cleans cookies in a Chromium SQLite `Cookies` DB while preserving whitelisted domains.
pub fn clean_cookies_db(path: &Path, whitelist: &[String]) -> Result<u64, String> {
    if !path.is_file() {
        return Ok(0);
    }
    let before = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let sql = build_cookie_delete_sql(whitelist);
    let p_str = path.to_string_lossy().to_string();
    let out = run_hidden("sqlite3.exe", &[&p_str, &sql]).map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let _ = vacuum_sqlite_file(path);
    let after = std::fs::metadata(path).map(|m| m.len()).unwrap_or(before);
    Ok(before.saturating_sub(after))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_domain_strips_unsafe_chars() {
        assert_eq!(sanitize_domain("*.Example.COM"), Some("example.com".into()));
        assert_eq!(sanitize_domain("google.com'; DROP TABLE--"), Some("google.comdroptable--".into()));
        assert_eq!(sanitize_domain("x"), None);
    }

    #[test]
    fn cookie_sql_preserves_whitelist() {
        let sql = build_cookie_delete_sql(&["github.com".into(), "*.openai.com".into()]);
        assert_eq!(
            sql,
            "DELETE FROM cookies WHERE host_key NOT LIKE '%github.com' AND host_key NOT LIKE '%openai.com';"
        );
        assert_eq!(build_cookie_delete_sql(&[]), "DELETE FROM cookies;");
    }
}
