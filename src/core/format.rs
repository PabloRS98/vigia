//! Spanish (es-ES) formatting helpers for sizes, percentages, rates and durations.

/// Formats a byte count using decimal-comma es-ES style (e.g. "1,5 GB", "820 MB").
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format_es(b / TB, 2, "TB")
    } else if b >= GB {
        format_es(b / GB, 1, "GB")
    } else if b >= MB {
        let decimals = if b >= 100.0 * MB { 0 } else { 1 };
        format_es(b / MB, decimals, "MB")
    } else if b >= KB {
        format_es(b / KB, 0, "KB")
    } else {
        format!("{bytes} B")
    }
}

/// Formats a transfer rate in bytes per second (e.g. "3,2 MB/s").
pub fn format_rate(bytes_per_sec: u64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec))
}

/// Formats a percentage with one decimal digit and comma separator (e.g. "12,3 %").
pub fn format_percent(value: f32) -> String {
    let clamped = if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let s = format!("{clamped:.1}").replace('.', ",");
    format!("{s} %")
}

/// Formats a duration in seconds as "D d HH:MM:SS" or "HH:MM:SS".
pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hours = rem / 3_600;
    let mins = (rem % 3_600) / 60;
    let s = rem % 60;
    if days > 0 {
        format!("{days} d {hours:02}:{mins:02}:{s:02}")
    } else {
        format!("{hours:02}:{mins:02}:{s:02}")
    }
}

fn format_es(value: f64, decimals: usize, unit: &str) -> String {
    let s = format!("{value:.decimals$}").replace('.', ",");
    format!("{s} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_formatting() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(820 * 1024 * 1024), "820 MB");
        assert_eq!(format_bytes(15 * 1024 * 1024 / 10), "1,5 MB");
        assert_eq!(format_bytes(1536 * 1024 * 1024), "1,5 GB");
    }

    #[test]
    fn percent_formatting() {
        assert_eq!(format_percent(12.34), "12,3 %");
        assert_eq!(format_percent(0.0), "0,0 %");
        assert_eq!(format_percent(150.0), "100,0 %");
    }

    #[test]
    fn rate_and_uptime() {
        assert_eq!(format_rate(3 * 1024 * 1024 + 200 * 1024), "3,2 MB/s");
        assert_eq!(format_uptime(3661), "01:01:01");
        assert_eq!(format_uptime(90061), "1 d 01:01:01");
    }
}
