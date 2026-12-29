//! Headless CLI JSON interface for automation, scripting and dry-run inspections.
//! Usage:
//!   vigia.exe --cli-json status
//!   vigia.exe --cli-json scan
//!   vigia.exe --cli-json privacy
//!   vigia.exe --cli-json clean --dry-run

use crate::core::cleaner::scan::scan_all;
use crate::core::tweaks::engine::evaluate_status;
use crate::core::tweaks::load_catalog;
use serde::Serialize;
use sysinfo::{Disks, MemoryRefreshKind, RefreshKind, System};

#[derive(Serialize)]
struct StatusReport {
    version: &'static str,
    cpu_percent: f32,
    mem_used_bytes: u64,
    mem_total_bytes: u64,
    process_count: usize,
    uptime_secs: u64,
    disks: Vec<DiskReport>,
}

#[derive(Serialize)]
struct DiskReport {
    name: String,
    mount: String,
    total_bytes: u64,
    available_bytes: u64,
}

#[derive(Serialize)]
struct ScanReport {
    total_reclaimable_bytes: u64,
    categories: Vec<ScanCategoryReport>,
}

#[derive(Serialize)]
struct ScanCategoryReport {
    id: String,
    name: String,
    bytes: u64,
    files: u64,
    recommended: bool,
    admin: bool,
    skipped_browser_open: bool,
}

#[derive(Serialize)]
struct PrivacyReport {
    applied: usize,
    total: usize,
    tweaks: Vec<PrivacyTweakReport>,
}

#[derive(Serialize)]
struct PrivacyTweakReport {
    id: String,
    title: String,
    status: &'static str,
    recommended: bool,
    risk: String,
}

#[derive(Serialize)]
struct CleanDryRunReport {
    dry_run: bool,
    would_clean_bytes: u64,
    categories: Vec<String>,
}

/// Runs a headless CLI JSON command and returns the JSON string output.
pub fn run_cli_json(subcmd: &str, dry_run: bool) -> Result<String, String> {
    match subcmd {
        "status" => {
            let mut sys = System::new_with_specifics(
                RefreshKind::nothing()
                    .with_memory(MemoryRefreshKind::everything())
                    .with_cpu(sysinfo::CpuRefreshKind::nothing().with_usage()),
            )
            .map_err(|e| e.to_string())?;
            std::thread::sleep(std::time::Duration::from_millis(200));
            sys.refresh_cpu_usage();
            let disks_sys = Disks::new_with_refreshed_list().map_err(|e| e.to_string())?;
            let disks = disks_sys
                .iter()
                .map(|d| DiskReport {
                    name: d.name().to_string_lossy().to_string(),
                    mount: d.mount_point().to_string_lossy().to_string(),
                    total_bytes: d.total_space(),
                    available_bytes: d.available_space(),
                })
                .collect();
            let report = StatusReport {
                version: env!("CARGO_PKG_VERSION"),
                cpu_percent: sys.global_cpu_usage(),
                mem_used_bytes: sys.used_memory(),
                mem_total_bytes: sys.total_memory(),
                process_count: sys.processes().len(),
                uptime_secs: System::uptime().unwrap_or(0),
                disks,
            };
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
        }
        "scan" => {
            let entries = scan_all();
            let total_reclaimable_bytes: u64 = entries.iter().map(|e| e.bytes).sum();
            let categories = entries
                .into_iter()
                .map(|e| ScanCategoryReport {
                    id: e.id,
                    name: e.name,
                    bytes: e.bytes,
                    files: e.file_count,
                    recommended: e.recommended,
                    admin: e.admin,
                    skipped_browser_open: e.skipped_browser_open,
                })
                .collect();
            serde_json::to_string_pretty(&ScanReport {
                total_reclaimable_bytes,
                categories,
            })
            .map_err(|e| e.to_string())
        }
        "privacy" => {
            let catalog = load_catalog();
            let mut applied = 0usize;
            let mut tweaks = Vec::new();
            for t in catalog.iter().filter(|t| t.category == "privacy") {
                let st = evaluate_status(t);
                if st == crate::core::tweaks::engine::TweakStatus::Applied {
                    applied += 1;
                }
                tweaks.push(PrivacyTweakReport {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    status: st.label(),
                    recommended: t.recommended,
                    risk: t.risk.clone(),
                });
            }
            let total = tweaks.len();
            serde_json::to_string_pretty(&PrivacyReport {
                applied,
                total,
                tweaks,
            })
            .map_err(|e| e.to_string())
        }
        "clean" => {
            if !dry_run {
                return Err(
                    "Por seguridad, --cli-json clean requiere --dry-run (usa la interfaz gráfica para borrar)."
                        .into(),
                );
            }
            let entries = scan_all();
            let rec: Vec<_> = entries.into_iter().filter(|e| e.recommended && !e.skipped_browser_open).collect();
            let would_clean_bytes: u64 = rec.iter().map(|e| e.bytes).sum();
            let categories = rec.into_iter().map(|e| e.id).collect();
            serde_json::to_string_pretty(&CleanDryRunReport {
                dry_run: true,
                would_clean_bytes,
                categories,
            })
            .map_err(|e| e.to_string())
        }
        "smart" => {
            let health = crate::core::smart::query_disk_health();
            serde_json::to_string_pretty(&health).map_err(|e| e.to_string())
        }
        other => Err(format!(
            "Subcomando desconocido: {other}. Usa: status | scan | privacy | smart | clean --dry-run"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_json_privacy_outputs_valid_json() {
        let out = run_cli_json("privacy", true).unwrap();
        let val: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert!(val["total"].as_u64().unwrap() > 0);
    }

    #[test]
    fn cli_json_clean_requires_dry_run() {
        assert!(run_cli_json("clean", false).is_err());
    }
}
