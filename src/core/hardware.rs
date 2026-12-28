//! Ring-3 hardware telemetry without any custom kernel driver:
//! - RAM physical info (SMBIOS Type 17 via `smbios-lib`, zero admin, cached once)
//! - NVIDIA GPU metrics (dynamic `nvml.dll` via `nvml-wrapper`, zero admin, graceful fallback)

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use smbioslib::{SMBiosMemoryDevice, table_load_from_device};
use std::sync::OnceLock;

#[derive(Debug, Clone, Default)]
pub struct RamHardwareInfo {
    pub memory_type: String,
    pub speed_mts: Option<u32>,
    pub populated_slots: usize,
    pub total_slots: usize,
    pub manufacturer: String,
}

#[derive(Debug, Clone)]
pub struct GpuTelemetry {
    pub name: String,
    pub utilization_pct: f32,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub temp_celsius: Option<u32>,
    pub power_watts: Option<f32>,
    pub fan_pct: Option<u32>,
}

/// Reads RAM SMBIOS Type 17 tables once per process (zero admin required).
pub fn ram_hardware_info() -> &'static RamHardwareInfo {
    static CACHE: OnceLock<RamHardwareInfo> = OnceLock::new();
    CACHE.get_or_init(|| {
        let Ok(data) = table_load_from_device() else {
            return RamHardwareInfo::default();
        };
        let mut total_slots = 0usize;
        let mut populated_slots = 0usize;
        let mut memory_type = String::new();
        let mut speed_mts: Option<u32> = None;
        let mut manufacturer = String::new();

        for dev in data.collect::<SMBiosMemoryDevice>() {
            total_slots += 1;
            let has_module = dev
                .size()
                .map(|s| !matches!(s, smbioslib::MemorySize::NotInstalled))
                .unwrap_or(false);
            if has_module {
                populated_slots += 1;
                if memory_type.is_empty()
                    && let Some(mt) = dev.memory_type()
                {
                    let s = format!("{:?}", mt.value);
                    if s != "Unknown" && s != "Other" {
                        memory_type = s.to_uppercase();
                    }
                }
                if speed_mts.is_none() {
                    if let Some(smbioslib::MemorySpeed::MTs(sp)) = dev.configured_memory_speed() {
                        speed_mts = Some(sp as u32);
                    } else if let Some(smbioslib::MemorySpeed::MTs(sp)) = dev.speed() {
                        speed_mts = Some(sp as u32);
                    }
                }
                if manufacturer.is_empty() {
                    let m = dev.manufacturer().to_string();
                    if !m.trim().is_empty() && !m.eq_ignore_ascii_case("unknown") {
                        manufacturer = m.trim().to_string();
                    }
                }
            }
        }

        RamHardwareInfo {
            memory_type,
            speed_mts,
            populated_slots,
            total_slots,
            manufacturer,
        }
    })
}

/// Polls NVIDIA GPU metrics via dynamically loaded `nvml.dll` (returns None on AMD/Intel/no driver).
pub fn poll_nvidia_gpu() -> Option<GpuTelemetry> {
    static NVML: OnceLock<Option<Nvml>> = OnceLock::new();
    let nvml = NVML.get_or_init(|| Nvml::init().ok()).as_ref()?;
    let device = nvml.device_by_index(0).ok()?;
    let name = device.name().unwrap_or_else(|_| "NVIDIA GPU".into());
    let utilization_pct = device
        .utilization_rates()
        .map(|u| u.gpu as f32)
        .unwrap_or(0.0);
    let (mem_used_bytes, mem_total_bytes) = device
        .memory_info()
        .map(|m| (m.used, m.total))
        .unwrap_or((0, 0));
    let temp_celsius = device.temperature(TemperatureSensor::Gpu).ok();
    let power_watts = device.power_usage().ok().map(|mw| mw as f32 / 1000.0);
    let fan_pct = device.fan_speed(0).ok();

    Some(GpuTelemetry {
        name,
        utilization_pct,
        mem_used_bytes,
        mem_total_bytes,
        temp_celsius,
        power_watts,
        fan_pct,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smbios_does_not_panic() {
        let info = ram_hardware_info();
        assert!(info.populated_slots <= info.total_slots);
    }
}
