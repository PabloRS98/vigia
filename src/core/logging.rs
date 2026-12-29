//! Lightweight crash & error logger writing to %LOCALAPPDATA%\Vigia\logs\vigia.log.

use crate::core::settings::Settings;
use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
static LOG_LOCK: Mutex<()> = Mutex::new(());

pub fn log_path() -> PathBuf {
    Settings::data_dir().join("logs").join("vigia.log")
}

/// Appends a single timestamped line to `vigia.log`, rotating to `vigia.log.old` if > 2 MB.
pub fn log_line(level: &str, msg: &str) {
    let _guard = LOG_LOCK.lock().ok();
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() >= MAX_LOG_BYTES
    {
        let backup = path.with_extension("log.old");
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::rename(&path, &backup);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "[{ts}] [{level}] {msg}");
    }
}

/// Installs a global panic hook so silent crashes in GUI builds are always recorded.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let tname = thread.name().unwrap_or("unnamed");
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".into()
        };
        let bt = std::backtrace::Backtrace::capture();
        log_line(
            "PANIC",
            &format!("thread='{tname}' at {location}: {payload}\n{bt}"),
        );
        prev(info);
    }));
}
