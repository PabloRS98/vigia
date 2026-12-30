//! Zero-fatigue system alerts with sustained-duration gating and per-metric cooldowns.

use crate::core::smart::DiskHealth;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertKind {
    CpuHigh,
    MemoryHigh,
    CpuTempHigh,
    DiskHealthDegraded,
}

impl AlertKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CpuHigh => "cpu_high",
            Self::MemoryHigh => "mem_high",
            Self::CpuTempHigh => "cpu_temp_high",
            Self::DiskHealthDegraded => "smart_degraded",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AlertEvent {
    pub kind: AlertKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy)]
pub struct AlertThresholds {
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub cpu_temp_c: f32,
    /// Minimum continuous duration above threshold before CPU/RAM alerts fire.
    pub sustained_duration: Duration,
    /// Minimum number of fresh temperature readings above threshold before alerting.
    pub sustained_temp_reads: u32,
    /// Minimum time between repeated alerts for the same metric.
    pub cooldown: Duration,
}

impl Default for AlertThresholds {
    fn default() -> Self {
        Self {
            cpu_pct: 90.0,
            mem_pct: 90.0,
            cpu_temp_c: 85.0,
            sustained_duration: Duration::from_secs(10),
            sustained_temp_reads: 2,
            cooldown: Duration::from_secs(15 * 60),
        }
    }
}

fn is_degraded_smart_status(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    matches!(
        s.as_str(),
        "warning" | "unhealthy" | "degraded" | "predictive failure"
    )
}

/// Evaluates system metrics and emits at most one alert per metric per cooldown window.
pub struct AlertMonitor {
    thresholds: AlertThresholds,
    cpu_high_since: Option<Instant>,
    mem_high_since: Option<Instant>,
    last_temp_gen: u64,
    temp_high_reads: u32,
    last_fired: HashMap<AlertKind, Instant>,
}

impl AlertMonitor {
    pub fn new(thresholds: AlertThresholds) -> Self {
        Self {
            thresholds,
            cpu_high_since: None,
            mem_high_since: None,
            last_temp_gen: 0,
            temp_high_reads: 0,
            last_fired: HashMap::new(),
        }
    }

    /// Clears active streaks (called when alerts are disabled so stale streaks never carry over).
    pub fn reset_streaks(&mut self) {
        self.cpu_high_since = None;
        self.mem_high_since = None;
        self.temp_high_reads = 0;
    }

    /// Evaluates one sample at `now` and returns any alerts that crossed threshold and cooldown.
    pub fn evaluate(
        &mut self,
        now: Instant,
        cpu_pct: f32,
        mem_pct: f32,
        cpu_temp_c: Option<f32>,
        temp_gen: u64,
        disks: &[DiskHealth],
    ) -> Vec<AlertEvent> {
        let mut out = Vec::new();

        if cpu_pct >= self.thresholds.cpu_pct {
            let since = *self.cpu_high_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= self.thresholds.sustained_duration
                && self.can_fire(AlertKind::CpuHigh, now)
            {
                self.last_fired.insert(AlertKind::CpuHigh, now);
                out.push(AlertEvent {
                    kind: AlertKind::CpuHigh,
                    message: format!("Uso de CPU sostenido alto ({cpu_pct:.0} %)"),
                });
            }
        } else {
            self.cpu_high_since = None;
        }

        if mem_pct >= self.thresholds.mem_pct {
            let since = *self.mem_high_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= self.thresholds.sustained_duration
                && self.can_fire(AlertKind::MemoryHigh, now)
            {
                self.last_fired.insert(AlertKind::MemoryHigh, now);
                out.push(AlertEvent {
                    kind: AlertKind::MemoryHigh,
                    message: format!("Uso de memoria sostenido alto ({mem_pct:.0} %)"),
                });
            }
        } else {
            self.mem_high_since = None;
        }

        // Only advance temperature streak when a fresh reading arrives (temp_gen changes).
        if temp_gen != self.last_temp_gen {
            self.last_temp_gen = temp_gen;
            if cpu_temp_c.is_some_and(|t| t >= self.thresholds.cpu_temp_c) {
                self.temp_high_reads = self.temp_high_reads.saturating_add(1);
                if let Some(temp) = cpu_temp_c
                    && self.temp_high_reads >= self.thresholds.sustained_temp_reads
                    && self.can_fire(AlertKind::CpuTempHigh, now)
                {
                    self.last_fired.insert(AlertKind::CpuTempHigh, now);
                    out.push(AlertEvent {
                        kind: AlertKind::CpuTempHigh,
                        message: format!("Temperatura de CPU alta ({temp:.1} °C)"),
                    });
                }
            } else {
                self.temp_high_reads = 0;
            }
        }

        let unhealthy: Vec<&str> = disks
            .iter()
            .filter(|d| is_degraded_smart_status(&d.health_status))
            .map(|d| d.friendly_name.as_str())
            .collect();
        if !unhealthy.is_empty() && self.can_fire(AlertKind::DiskHealthDegraded, now) {
            self.last_fired.insert(AlertKind::DiskHealthDegraded, now);
            out.push(AlertEvent {
                kind: AlertKind::DiskHealthDegraded,
                message: format!("Salud SMART degradada en: {}", unhealthy.join(", ")),
            });
        }

        out
    }

    fn can_fire(&self, kind: AlertKind, now: Instant) -> bool {
        match self.last_fired.get(&kind) {
            Some(prev) => now.saturating_duration_since(*prev) >= self.thresholds.cooldown,
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_duration_and_cooldown_prevent_fatigue() {
        let mut mon = AlertMonitor::new(AlertThresholds {
            cpu_pct: 90.0,
            mem_pct: 90.0,
            cpu_temp_c: 85.0,
            sustained_duration: Duration::from_secs(10),
            sustained_temp_reads: 2,
            cooldown: Duration::from_secs(600),
        });
        let t0 = Instant::now();

        // Short spikes do not alert.
        assert!(mon.evaluate(t0, 95.0, 50.0, None, 0, &[]).is_empty());
        assert!(mon.evaluate(t0 + Duration::from_secs(5), 95.0, 50.0, None, 0, &[]).is_empty());
        // Reaching 10s sustained triggers once.
        let fired = mon.evaluate(t0 + Duration::from_secs(10), 95.0, 50.0, None, 0, &[]);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].kind, AlertKind::CpuHigh);

        // Inside cooldown window -> silent.
        assert!(mon.evaluate(t0 + Duration::from_secs(60), 96.0, 50.0, None, 0, &[]).is_empty());
        // After cooldown window -> fires again.
        let refired = mon.evaluate(t0 + Duration::from_secs(611), 96.0, 50.0, None, 0, &[]);
        assert_eq!(refired.len(), 1);
        assert_eq!(refired[0].kind, AlertKind::CpuHigh);
    }

    #[test]
    fn temp_requires_fresh_readings_and_unknown_smart_is_ignored() {
        let mut mon = AlertMonitor::new(AlertThresholds {
            sustained_temp_reads: 2,
            cooldown: Duration::from_secs(600),
            ..AlertThresholds::default()
        });
        let disks = vec![
            DiskHealth {
                friendly_name: "USB Unknown".into(),
                media_type: "Unspecified".into(),
                health_status: "Unknown".into(),
                temperature_c: None,
                wear_pct: None,
                power_on_hours: None,
                drive_letters: vec!["E".into()],
            },
            DiskHealth {
                friendly_name: "NVMe Test".into(),
                media_type: "SSD".into(),
                health_status: "Warning".into(),
                temperature_c: Some(68),
                wear_pct: Some(92),
                power_on_hours: Some(9000),
                drive_letters: vec!["C".into()],
            },
        ];
        let t0 = Instant::now();

        // First fresh high temp read does not fire yet; Warning SMART fires once (Unknown ignored).
        let fired = mon.evaluate(t0, 20.0, 30.0, Some(90.0), 1, &disks);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].kind, AlertKind::DiskHealthDegraded);
        assert!(!fired[0].message.contains("USB Unknown"));

        // Same cached temp_gen=1 repeated does NOT advance temp streak.
        assert!(mon.evaluate(t0 + Duration::from_secs(1), 20.0, 30.0, Some(90.0), 1, &disks).is_empty());

        // Second fresh temp reading (temp_gen=2) fires CpuTempHigh.
        let temp_fired = mon.evaluate(t0 + Duration::from_secs(30), 20.0, 30.0, Some(91.0), 2, &disks);
        assert_eq!(temp_fired.len(), 1);
        assert_eq!(temp_fired[0].kind, AlertKind::CpuTempHigh);
    }
}
