//! Lightweight persistent metric history (1 hour @ 30s resolution, 24 hours @ 10m resolution).

use crate::core::settings::Settings;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;

pub const HOUR_CAP: usize = 120; // 120 * 30s = 60 min
pub const DAY_CAP: usize = 144; // 144 * 10min = 24 h

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetricPoint {
    pub ts: i64,
    pub cpu: f32,
    pub mem: f32,
    pub net_pct: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetricHistory {
    pub hour: VecDeque<MetricPoint>,
    pub day: VecDeque<MetricPoint>,
    last_hour_ts: i64,
    last_day_ts: i64,
}

impl MetricHistory {
    pub fn path() -> PathBuf {
        Settings::data_dir().join("metrics_history.json")
    }

    pub fn load() -> Self {
        let Ok(raw) = std::fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = Settings::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string(self) {
            let path = Self::path();
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok()
                && std::fs::rename(&tmp, &path).is_err()
            {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Records a sample into the 1-hour and 24-hour buckets if enough time elapsed.
    /// Returns true if persisted state changed and should be saved occasionally.
    pub fn record(&mut self, now_ts: i64, cpu: f32, mem: f32, net_pct: f32) -> bool {
        let mut changed = false;
        if now_ts - self.last_hour_ts >= 30 {
            self.last_hour_ts = now_ts;
            if self.hour.len() >= HOUR_CAP {
                self.hour.pop_front();
            }
            self.hour.push_back(MetricPoint {
                ts: now_ts,
                cpu,
                mem,
                net_pct,
            });
            changed = true;
        }
        if now_ts - self.last_day_ts >= 600 {
            self.last_day_ts = now_ts;
            if self.day.len() >= DAY_CAP {
                self.day.pop_front();
            }
            self.day.push_back(MetricPoint {
                ts: now_ts,
                cpu,
                mem,
                net_pct,
            });
            changed = true;
        }
        changed
    }

    pub fn series(&self, range: &str, metric: &str) -> Vec<f32> {
        let src = if range == "day" { &self.day } else { &self.hour };
        src.iter()
            .map(|p| match metric {
                "mem" => p.mem,
                "net" => p.net_pct,
                _ => p.cpu,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_buckets_enforce_caps() {
        let mut h = MetricHistory::default();
        for i in 0..130 {
            h.record(i * 30, 50.0, 40.0, 10.0);
        }
        assert_eq!(h.hour.len(), HOUR_CAP);
        assert!(h.day.len() <= DAY_CAP);
        assert_eq!(h.series("hour", "cpu").len(), HOUR_CAP);
    }
}
