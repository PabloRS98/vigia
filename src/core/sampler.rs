//! Background system sampler powered by `sysinfo`.
//! Collects CPU, memory, disks, networks and per-process metrics with 60-sample history.

use crate::core::hardware::{GpuTelemetry, poll_nvidia_gpu};
use crate::core::history::MetricHistory;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{
    Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind,
};

pub const HISTORY_LEN: usize = 60;

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ProcessSample {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub exe_path: String,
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

#[derive(Debug, Clone)]
#[derive(Default)]
pub struct NetSample {
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub history: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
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


pub struct SharedSampler {
    latest: Arc<Mutex<SystemSnapshot>>,
    interval_ms: Arc<Mutex<u64>>,
}

impl SharedSampler {
    pub fn start(initial_interval_ms: u64) -> Self {
        let latest = Arc::new(Mutex::new(SystemSnapshot::default()));
        let interval_ms = Arc::new(Mutex::new(initial_interval_ms.clamp(250, 5000)));

        let latest_bg = Arc::clone(&latest);
        let interval_bg = Arc::clone(&interval_ms);

        std::thread::Builder::new()
            .name("vigia-sampler".into())
            .spawn(move || run_loop(latest_bg, interval_bg))
            .expect("No se pudo iniciar el hilo de muestreo");

        Self {
            latest,
            interval_ms,
        }
    }

    pub fn snapshot(&self) -> SystemSnapshot {
        self.latest.lock().map(|g| g.clone()).unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn set_interval_ms(&self, ms: u64) {
        if let Ok(mut g) = self.interval_ms.lock() {
            *g = ms.clamp(250, 5000);
        }
    }
}

fn push_hist(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY_LEN {
        q.pop_front();
    }
    q.push_back(v.clamp(0.0, 100.0));
}

fn run_loop(latest: Arc<Mutex<SystemSnapshot>>, interval_ms: Arc<Mutex<u64>>) {
    let mut sys = match System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(sysinfo::CpuRefreshKind::everything())
            .with_memory(sysinfo::MemoryRefreshKind::everything()),
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("vigia-sampler: failed to init System: {e}");
            return;
        }
    };
    let mut disks = match Disks::new_with_refreshed_list() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("vigia-sampler: failed to init Disks: {e}");
            return;
        }
    };
    let mut networks = match Networks::new_with_refreshed_list() {
        Ok(n) => n,
        Err(e) => {
            eprintln!("vigia-sampler: failed to init Networks: {e}");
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
    let mut last_tick = Instant::now();
    let mut first = true;
    let mut history = MetricHistory::load();
    let mut last_save = Instant::now();

    loop {
        if !first {
            let sleep_ms = interval_ms.lock().map(|g| *g).unwrap_or(1000);
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
        first = false;

        let elapsed = last_tick.elapsed().as_secs_f64().max(0.1);
        last_tick = Instant::now();

        sys.refresh_cpu_all();
        sys.refresh_memory();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, proc_kind);
        disks.refresh(true);
        networks.refresh(true);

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

        // Disk samples
        let mut disk_samples = Vec::new();
        for d in disks.iter() {
            let mount = d.mount_point().to_string_lossy().to_string();
            let usage = d.usage();
            let read_bps = (usage.read_bytes as f64 / elapsed) as u64;
            let write_bps = (usage.written_bytes as f64 / elapsed) as u64;
            let total_bps = read_bps.saturating_add(write_bps);
            // Scale activity to 0..100 assuming 200 MB/s as full bar.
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

        // Network aggregate
        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        for data in networks.values() {
            rx_total = rx_total.saturating_add(data.received());
            tx_total = tx_total.saturating_add(data.transmitted());
        }
        let rx_bps = (rx_total as f64 / elapsed) as u64;
        let tx_bps = (tx_total as f64 / elapsed) as u64;
        let net_pct =
            (rx_bps.saturating_add(tx_bps) as f64 / (10.0 * 1024.0 * 1024.0) * 100.0) as f32;
        push_hist(&mut net_hist, net_pct);

        // Processes
        let mut processes = Vec::with_capacity(sys.processes().len());
        for (pid, p) in sys.processes() {
            let pid_u32 = pid.as_u32();
            if pid_u32 == 0 {
                continue;
            }
            let du = p.disk_usage();
            let disk_bps =
                ((du.read_bytes.saturating_add(du.written_bytes)) as f64 / elapsed) as u64;
            let status = format!("{:?}", p.status());
            processes.push(ProcessSample {
                pid: pid_u32,
                parent_pid: p.parent().map(|pp| pp.as_u32()),
                name: p.name().to_string_lossy().to_string(),
                exe_path: p
                    .exe()
                    .map(|e| e.to_string_lossy().to_string())
                    .unwrap_or_default(),
                cpu_percent: (p.cpu_usage() / logical_cores as f32).clamp(0.0, 100.0),
                memory_bytes: p.memory(),
                disk_bytes_per_sec: disk_bps,
                status,
            });
        }

        let now_ts = chrono::Utc::now().timestamp();
        let hist_changed = history.record(now_ts, cpu_global, mem_percent, net_pct);
        if hist_changed && last_save.elapsed().as_secs() >= 60 {
            last_save = Instant::now();
            history.save();
        }

        let gpu = poll_nvidia_gpu();
        if let Some(ref g) = gpu {
            push_hist(&mut gpu_hist, g.utilization_pct);
        }

        let snap = SystemSnapshot {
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
            disks: disk_samples,
            net: NetSample {
                rx_bps,
                tx_bps,
                history: net_hist.iter().copied().collect(),
            },
            gpu,
            gpu_history: gpu_hist.iter().copied().collect(),
            processes,
            hour_cpu: history.series("hour", "cpu"),
            hour_mem: history.series("hour", "mem"),
            hour_net: history.series("hour", "net"),
            day_cpu: history.series("day", "cpu"),
            day_mem: history.series("day", "mem"),
            day_net: history.series("day", "net"),
        };

        if let Ok(mut g) = latest.lock() {
            *g = snap;
        }
    }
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
