//! Layered background system sampler powered by `sysinfo`.
//! - Zero-copy snapshots via `Arc<SystemSnapshot>` with monotonic `seq`.
//! - Pauses expensive queries when minimized or on non-monitor pages.
//! - Caches per-process strings keyed by `(pid, start_time)`.

use crate::core::hardware::{GpuTelemetry, poll_nvidia_gpu};
use crate::core::history::MetricHistory;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{
    Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind,
};

pub const HISTORY_LEN: usize = 60;

const PAGE_OTHER: u8 = 0;
const PAGE_HOME: u8 = 1;
const PAGE_PROCESSES: u8 = 2;
const PAGE_PERFORMANCE: u8 = 3;
const PAGE_CLEANER: u8 = 4;

fn page_code(page: &str) -> u8 {
    match page {
        "home" => PAGE_HOME,
        "processes" => PAGE_PROCESSES,
        "performance" => PAGE_PERFORMANCE,
        "cleaner" => PAGE_CLEANER,
        _ => PAGE_OTHER,
    }
}

#[derive(Debug, Clone)]
pub struct ProcessSample {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub name_lower: String,
    pub exe_path: String,
    pub exe_lower: String,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub disk_bytes_per_sec: u64,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct DiskSample {
    pub name: String,
    pub mount: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub read_bps: u64,
    pub write_bps: u64,
    pub history: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct NetSample {
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub history: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub seq: u64,
    pub cpu_global: f32,
    pub cpu_history: Vec<f32>,
    pub cpu_brand: String,
    pub cpu_freq_mhz: u64,
    pub logical_cores: usize,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_available: u64,
    pub mem_percent: f32,
    pub swap_used: u64,
    pub swap_total: u64,
    pub mem_history: Vec<f32>,
    pub uptime_secs: u64,
    pub disks: Vec<DiskSample>,
    pub net: NetSample,
    pub gpu: Option<GpuTelemetry>,
    pub gpu_history: Vec<f32>,
    pub processes: Vec<ProcessSample>,
    pub hour_cpu: Vec<f32>,
    pub hour_mem: Vec<f32>,
    pub hour_net: Vec<f32>,
    pub day_cpu: Vec<f32>,
    pub day_mem: Vec<f32>,
    pub day_net: Vec<f32>,
}

struct SamplerControls {
    interval_ms: AtomicU64,
    active_page: AtomicU8,
    window_visible: AtomicBool,
    background_tracking: AtomicBool,
    stop: AtomicBool,
}

pub struct SharedSampler {
    latest: Arc<Mutex<Arc<SystemSnapshot>>>,
    controls: Arc<SamplerControls>,
}

impl SharedSampler {
    pub fn start(initial_interval_ms: u64, initial_page: &str, bg_tracking: bool) -> Self {
        let latest = Arc::new(Mutex::new(Arc::new(SystemSnapshot::default())));
        let controls = Arc::new(SamplerControls {
            interval_ms: AtomicU64::new(initial_interval_ms.clamp(250, 5000)),
            active_page: AtomicU8::new(page_code(initial_page)),
            window_visible: AtomicBool::new(true),
            background_tracking: AtomicBool::new(bg_tracking),
            stop: AtomicBool::new(false),
        });

        let latest_bg = Arc::clone(&latest);
        let ctrl_bg = Arc::clone(&controls);

        std::thread::Builder::new()
            .name("vigia-sampler".into())
            .spawn(move || run_loop(latest_bg, ctrl_bg))
            .expect("No se pudo iniciar el hilo de muestreo");

        Self { latest, controls }
    }

    pub fn snapshot(&self) -> Arc<SystemSnapshot> {
        self.latest
            .lock()
            .map(|g| Arc::clone(&g))
            .unwrap_or_else(|_| Arc::new(SystemSnapshot::default()))
    }

    pub fn set_interval_ms(&self, ms: u64) {
        self.controls
            .interval_ms
            .store(ms.clamp(250, 5000), Ordering::Relaxed);
    }

    pub fn set_active_page(&self, page: &str) {
        self.controls
            .active_page
            .store(page_code(page), Ordering::Relaxed);
    }

    pub fn set_window_visible(&self, visible: bool) {
        self.controls
            .window_visible
            .store(visible, Ordering::Relaxed);
    }

    pub fn set_background_tracking(&self, enabled: bool) {
        self.controls
            .background_tracking
            .store(enabled, Ordering::Relaxed);
    }

    pub fn shutdown(&self) {
        self.controls.stop.store(true, Ordering::Relaxed);
    }
}

fn sleep_interruptible(total_ms: u64, step_ms: u64, stop: &AtomicBool) -> bool {
    let mut elapsed = 0u64;
    while elapsed < total_ms {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        let chunk = step_ms.min(total_ms - elapsed);
        std::thread::sleep(Duration::from_millis(chunk));
        elapsed += chunk;
    }
    stop.load(Ordering::Relaxed)
}

fn push_hist(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY_LEN {
        q.pop_front();
    }
    q.push_back(v.clamp(0.0, 100.0));
}

fn run_loop(latest: Arc<Mutex<Arc<SystemSnapshot>>>, ctrl: Arc<SamplerControls>) {
    let mut sys = match System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(sysinfo::CpuRefreshKind::everything())
            .with_memory(sysinfo::MemoryRefreshKind::everything()),
    ) {
        Ok(s) => s,
        Err(e) => {
            crate::core::logging::log_line("ERROR", &format!("sampler init System failed: {e}"));
            return;
        }
    };
    let mut disks = match Disks::new_with_refreshed_list() {
        Ok(d) => d,
        Err(e) => {
            crate::core::logging::log_line("ERROR", &format!("sampler init Disks failed: {e}"));
            return;
        }
    };
    let mut networks = match Networks::new_with_refreshed_list() {
        Ok(n) => n,
        Err(e) => {
            crate::core::logging::log_line("ERROR", &format!("sampler init Networks failed: {e}"));
            return;
        }
    };

    let proc_kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet);

    let mut cpu_hist: VecDeque<f32> = VecDeque::from(vec![0.0; HISTORY_LEN]);
    let mut mem_hist: VecDeque<f32> = VecDeque::from(vec![0.0; HISTORY_LEN]);
    let mut net_hist: VecDeque<f32> = VecDeque::from(vec![0.0; HISTORY_LEN]);
    let mut gpu_hist: VecDeque<f32> = VecDeque::from(vec![0.0; HISTORY_LEN]);
    let mut disk_hists: HashMap<String, VecDeque<f32>> = HashMap::new();
    // (pid, start_time) -> (name_lower, exe_path, exe_lower)
    let mut proc_cache: HashMap<(u32, u64), (String, String, String)> = HashMap::new();
    let mut last_processes: Vec<ProcessSample> = Vec::new();
    let mut last_disks: Vec<DiskSample> = Vec::new();
    let mut last_net = NetSample::default();
    let mut last_gpu: Option<GpuTelemetry> = None;

    let mut last_tick = Instant::now();
    let mut last_net_tick = Instant::now();
    let mut first = true;
    let mut history = MetricHistory::load();
    let mut last_save = Instant::now();
    let mut seq = 0u64;

    loop {
        if ctrl.stop.load(Ordering::Relaxed) {
            break;
        }

        let visible = ctrl.window_visible.load(Ordering::Relaxed);
        let bg_track = ctrl.background_tracking.load(Ordering::Relaxed);
        let page = ctrl.active_page.load(Ordering::Relaxed);

        if !first {
            if !visible && !bg_track {
                // Idle pause: wake quickly if window restores or app shuts down.
                if sleep_interruptible(2000, 200, &ctrl.stop) {
                    break;
                }
                continue;
            }
            let sleep_ms = if !visible && bg_track {
                5000
            } else {
                ctrl.interval_ms.load(Ordering::Relaxed).clamp(250, 5000)
            };
            if sleep_interruptible(sleep_ms, 250, &ctrl.stop) {
                break;
            }
        }

        let elapsed = last_tick.elapsed().as_secs_f64().max(0.1);
        last_tick = Instant::now();

        let need_processes = first || (visible && page == PAGE_PROCESSES);
        let need_disks =
            first || (visible && matches!(page, PAGE_HOME | PAGE_PERFORMANCE | PAGE_CLEANER));
        let need_net =
            first || (visible && page == PAGE_PERFORMANCE) || last_net_tick.elapsed().as_secs() >= 30;
        let need_gpu = first || (visible && page == PAGE_PERFORMANCE);

        sys.refresh_cpu_all();
        sys.refresh_memory();

        let logical_cores = sys.cpus().len().max(1);
        let cpu_global = sys.global_cpu_usage();
        let cpu_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default();
        let cpu_freq_mhz = sys.cpus().first().map(|c| c.frequency()).unwrap_or(0);

        let mem_total = sys.total_memory();
        let mem_used = sys.used_memory();
        let mem_available = sys.available_memory();
        let swap_used = sys.used_swap();
        let swap_total = sys.total_swap();
        let mem_percent = if mem_total > 0 {
            (mem_used as f64 / mem_total as f64 * 100.0) as f32
        } else {
            0.0
        };

        push_hist(&mut cpu_hist, cpu_global);
        push_hist(&mut mem_hist, mem_percent);

        if need_disks {
            disks.refresh(true);
            let mut disk_samples = Vec::new();
            for d in disks.iter() {
                let mount = d.mount_point().to_string_lossy().to_string();
                let usage = d.usage();
                let read_bps = (usage.read_bytes as f64 / elapsed) as u64;
                let write_bps = (usage.written_bytes as f64 / elapsed) as u64;
                let total_bps = read_bps.saturating_add(write_bps);
                let activity_pct = (total_bps as f64 / (200.0 * 1024.0 * 1024.0) * 100.0) as f32;

                let q = disk_hists
                    .entry(mount.clone())
                    .or_insert_with(|| VecDeque::from(vec![0.0; HISTORY_LEN]));
                push_hist(q, activity_pct);

                let label = d.name().to_string_lossy().to_string();
                disk_samples.push(DiskSample {
                    name: if label.is_empty() {
                        mount.clone()
                    } else {
                        format!("{label} ({mount})")
                    },
                    mount,
                    total_bytes: d.total_space(),
                    available_bytes: d.available_space(),
                    read_bps,
                    write_bps,
                    history: q.iter().copied().collect(),
                });
            }
            last_disks = disk_samples;
        }

        let mut net_pct = 0.0f32;
        if need_net {
            let net_elapsed = last_net_tick.elapsed().as_secs_f64().max(0.1);
            last_net_tick = Instant::now();
            networks.refresh(true);
            let mut rx_total = 0u64;
            let mut tx_total = 0u64;
            for data in networks.values() {
                rx_total = rx_total.saturating_add(data.received());
                tx_total = tx_total.saturating_add(data.transmitted());
            }
            let rx_bps = (rx_total as f64 / net_elapsed) as u64;
            let tx_bps = (tx_total as f64 / net_elapsed) as u64;
            net_pct =
                (rx_bps.saturating_add(tx_bps) as f64 / (10.0 * 1024.0 * 1024.0) * 100.0) as f32;
            push_hist(&mut net_hist, net_pct);
            last_net = NetSample {
                rx_bps,
                tx_bps,
                history: net_hist.iter().copied().collect(),
            };
        }

        if need_processes {
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, proc_kind);
            let mut alive_keys: HashSet<(u32, u64)> = HashSet::with_capacity(sys.processes().len());
            let mut processes = Vec::with_capacity(sys.processes().len());

            for (pid, p) in sys.processes() {
                let pid_u32 = pid.as_u32();
                if pid_u32 == 0 {
                    continue;
                }
                let key = (pid_u32, p.start_time());
                alive_keys.insert(key);
                let name = p.name().to_string_lossy().to_string();
                let (name_lower, exe_path, exe_lower) =
                    proc_cache.entry(key).or_insert_with(|| {
                        let exe = p
                            .exe()
                            .map(|e| e.to_string_lossy().to_string())
                            .unwrap_or_default();
                        let nl = name.to_ascii_lowercase();
                        let el = exe.to_ascii_lowercase();
                        (nl, exe, el)
                    });

                let du = p.disk_usage();
                let disk_bps =
                    ((du.read_bytes.saturating_add(du.written_bytes)) as f64 / elapsed) as u64;
                let status = format!("{:?}", p.status());
                processes.push(ProcessSample {
                    pid: pid_u32,
                    parent_pid: p.parent().map(|pp| pp.as_u32()),
                    name,
                    name_lower: name_lower.clone(),
                    exe_path: exe_path.clone(),
                    exe_lower: exe_lower.clone(),
                    cpu_percent: (p.cpu_usage() / logical_cores as f32).clamp(0.0, 100.0),
                    memory_bytes: p.memory(),
                    disk_bytes_per_sec: disk_bps,
                    status,
                });
            }
            proc_cache.retain(|k, _| alive_keys.contains(k));
            last_processes = processes;
        }

        if need_gpu {
            let gpu = poll_nvidia_gpu();
            if let Some(ref g) = gpu {
                push_hist(&mut gpu_hist, g.utilization_pct);
            }
            last_gpu = gpu;
        }

        let now_ts = chrono::Utc::now().timestamp();
        let hist_changed = history.record(now_ts, cpu_global, mem_percent, net_pct);
        if hist_changed && last_save.elapsed().as_secs() >= 300 {
            last_save = Instant::now();
            history.save();
        }

        first = false;
        seq += 1;

        let snap = Arc::new(SystemSnapshot {
            seq,
            cpu_global,
            cpu_history: cpu_hist.iter().copied().collect(),
            cpu_brand,
            cpu_freq_mhz,
            logical_cores,
            mem_used,
            mem_total,
            mem_available,
            mem_percent,
            swap_used,
            swap_total,
            mem_history: mem_hist.iter().copied().collect(),
            uptime_secs: System::uptime().unwrap_or(0),
            disks: last_disks.clone(),
            net: last_net.clone(),
            gpu: last_gpu.clone(),
            gpu_history: gpu_hist.iter().copied().collect(),
            processes: if need_processes {
                last_processes.clone()
            } else {
                Vec::new()
            },
            hour_cpu: history.series("hour", "cpu"),
            hour_mem: history.series("hour", "mem"),
            hour_net: history.series("hour", "net"),
            day_cpu: history.series("day", "cpu"),
            day_mem: history.series("day", "mem"),
            day_net: history.series("day", "net"),
        });

        if let Ok(mut g) = latest.lock() {
            *g = snap;
        }
    }

    // Flush metric history cleanly on shutdown.
    history.save();
}

/// Builds an SVG path string for a line chart inside a 100x100 viewbox.
pub fn sparkline_line_path(samples: &[f32]) -> String {
    if samples.len() < 2 {
        return "M 0 100 L 100 100".to_string();
    }
    let step = 100.0 / (samples.len() - 1) as f32;
    let mut out = String::with_capacity(samples.len() * 14);
    for (i, &val) in samples.iter().enumerate() {
        let x = i as f32 * step;
        let y = 100.0 - val.clamp(0.0, 100.0);
        if i == 0 {
            out.push_str(&format!("M {x:.1} {y:.1}"));
        } else {
            out.push_str(&format!(" L {x:.1} {y:.1}"));
        }
    }
    out
}

/// Builds a closed SVG path string for a filled area chart inside a 100x100 viewbox.
pub fn sparkline_area_path(samples: &[f32]) -> String {
    if samples.len() < 2 {
        return "M 0 100 L 100 100 Z".to_string();
    }
    let mut out = sparkline_line_path(samples);
    out.push_str(" L 100 100 L 0 100 Z");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparkline_paths_are_valid() {
        let line = sparkline_line_path(&[0.0, 50.0, 100.0]);
        assert!(line.starts_with("M 0.0 100.0"));
        assert!(line.contains("L 50.0 50.0"));
        assert!(line.ends_with("L 100.0 0.0"));

        let area = sparkline_area_path(&[0.0, 50.0, 100.0]);
        assert!(area.ends_with("L 100 100 L 0 100 Z"));
    }
}
