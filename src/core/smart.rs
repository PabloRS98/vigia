//! Read-only physical disk health & SMART metrics (temperature, wear, power-on hours).
//! Uses Windows Storage CIM cmdlets (Ring-3, zero kernel drivers).

use crate::core::winutil::run_powershell;
use serde::Deserialize;

#[derive(Debug, Clone, serde::Serialize)]
pub struct DiskHealth {
    pub friendly_name: String,
    pub media_type: String,
    pub health_status: String,
    pub temperature_c: Option<i32>,
    pub wear_pct: Option<u32>,
    pub power_on_hours: Option<u64>,
    #[serde(default)]
    pub drive_letters: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawDiskHealth {
    #[serde(default)]
    friendly_name: String,
    #[serde(default)]
    media_type: String,
    #[serde(default)]
    health_status: String,
    temperature: Option<i32>,
    wear: Option<u32>,
    power_on_hours: Option<u64>,
    #[serde(default)]
    drive_letters: Vec<String>,
}

/// Queries physical disk health and SMART counters (call infrequently, e.g. every 30-60s).
pub fn query_disk_health() -> Vec<DiskHealth> {
    let script = r#"
$disks = Get-PhysicalDisk -ErrorAction SilentlyContinue
$out = foreach ($d in $disks) {
    $c = $null
    try { $c = $d | Get-StorageReliabilityCounter -ErrorAction Stop } catch {}
    $letters = @()
    try {
        $num = [int]$d.DeviceId
        $letters = @(Get-Partition -DiskNumber $num -ErrorAction SilentlyContinue | Where-Object { $_.DriveLetter } | ForEach-Object { [string]$_.DriveLetter })
    } catch {}
    [PSCustomObject]@{
        friendly_name = [string]$d.FriendlyName
        media_type = [string]$d.MediaType
        health_status = [string]$d.HealthStatus
        temperature = if ($c) { $c.Temperature } else { $null }
        wear = if ($c) { $c.Wear } else { $null }
        power_on_hours = if ($c) { $c.PowerOnHours } else { $null }
        drive_letters = $letters
    }
}
if ($out) { $out | ConvertTo-Json -Depth 3 -Compress }
"#;
    let Ok(raw) = run_powershell(script) else {
        return Vec::new();
    };
    parse_disk_health_json(&raw)
}

/// Parses single-object or array JSON output from `Get-PhysicalDisk`.
pub fn parse_disk_health_json(raw: &str) -> Vec<DiskHealth> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let items: Vec<RawDiskHealth> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed).unwrap_or_default()
    } else if let Ok(one) = serde_json::from_str::<RawDiskHealth>(trimmed) {
        vec![one]
    } else {
        Vec::new()
    };

    items
        .into_iter()
        .map(|r| DiskHealth {
            friendly_name: r.friendly_name,
            media_type: r.media_type,
            health_status: r.health_status,
            temperature_c: r.temperature,
            wear_pct: r.wear,
            power_on_hours: r.power_on_hours,
            drive_letters: r.drive_letters,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_array_disk_health() {
        let single = r#"{"friendly_name":"Samsung SSD 980","media_type":"SSD","health_status":"Healthy","temperature":41,"wear":4,"power_on_hours":1200}"#;
        let out = parse_disk_health_json(single);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].temperature_c, Some(41));
        assert_eq!(out[0].wear_pct, Some(4));

        let arr = format!("[{single}]");
        assert_eq!(parse_disk_health_json(&arr).len(), 1);
    }
}
