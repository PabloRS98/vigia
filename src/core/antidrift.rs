//! Anti-Drift privacy protection (Windows Update Event ID 19 scheduled task)
//! and JSON privacy profile export/import.

use crate::core::settings::Settings;
use crate::core::tweaks::engine::{
    TweakStatus, commit_hkcu_and_backup, evaluate_status, plan_tweaks,
};
use crate::core::tweaks::load_catalog;
use crate::core::winutil::{ps_quote, run_powershell};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const TASK_NAME: &str = "Vigia-AntiDrift";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyProfile {
    pub version: u32,
    pub enabled_ids: Vec<String>,
}

pub fn profile_path() -> PathBuf {
    Settings::data_dir().join("privacy-profile.json")
}

/// Exports currently applied privacy tweak IDs to `%LOCALAPPDATA%\Vigia\privacy-profile.json`.
pub fn export_privacy_profile() -> Result<(PathBuf, usize)> {
    let catalog = load_catalog();
    let enabled_ids: Vec<String> = catalog
        .iter()
        .filter(|t| t.category == "privacy" && evaluate_status(t) == TweakStatus::Applied)
        .map(|t| t.id.clone())
        .collect();
    let count = enabled_ids.len();
    let profile = PrivacyProfile {
        version: 1,
        enabled_ids,
    };
    let dir = Settings::data_dir();
    std::fs::create_dir_all(&dir)?;
    let path = profile_path();
    std::fs::write(&path, serde_json::to_string_pretty(&profile)?)?;
    Ok((path, count))
}

/// Imports and reapplies HKCU tweaks listed in `%LOCALAPPDATA%\Vigia\privacy-profile.json`.
pub fn import_privacy_profile_hkcu() -> Result<(usize, usize)> {
    let path = profile_path();
    let raw = std::fs::read_to_string(&path)
        .context("No se encontró privacy-profile.json (expórtalo primero)")?;
    let profile: PrivacyProfile = serde_json::from_str(&raw)?;
    let catalog = load_catalog();
    let targets: Vec<_> = catalog
        .iter()
        .filter(|t| profile.enabled_ids.contains(&t.id))
        .collect();
    if targets.is_empty() {
        return Ok((0, 0));
    }
    let plan = plan_tweaks(&targets, "Reaplicación Anti-Drift", true);
    let (_backup, ok, err) = commit_hkcu_and_backup(&plan);
    Ok((ok, err))
}

/// Registers a zero-overhead scheduled task triggered ONLY by Windows Update Event ID 19.
pub fn install_antidrift_task() -> Result<()> {
    let exe = std::env::current_exe().context("No se pudo obtener la ruta de Vigía")?;
    let exe_q = ps_quote(&exe.to_string_lossy());
    let script = format!(
        "$xml = @'\n\
<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n\
  <Triggers>\n\
    <EventTrigger>\n\
      <Enabled>true</Enabled>\n\
      <Subscription>&lt;QueryList&gt;&lt;Query Id=\"0\" Path=\"Microsoft-Windows-WindowsUpdateClient/Operational\"&gt;&lt;Select Path=\"Microsoft-Windows-WindowsUpdateClient/Operational\"&gt;*[System[(EventID=19)]]&lt;/Select&gt;&lt;/Query&gt;&lt;/QueryList&gt;</Subscription>\n\
    </EventTrigger>\n\
  </Triggers>\n\
  <Actions Context=\"Author\">\n\
    <Exec>\n\
      <Command>{}</Command>\n\
      <Arguments>--reapply-privacy</Arguments>\n\
    </Exec>\n\
  </Actions>\n\
  <Settings>\n\
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\n\
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\n\
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n\
    <StartWhenAvailable>true</StartWhenAvailable>\n\
  </Settings>\n\
</Task>\n\
'@;\n\
$tmp = Join-Path $env:TEMP 'vigia-antidrift.xml';\n\
Set-Content -Path $tmp -Value $xml -Encoding Unicode;\n\
schtasks /Create /TN {TASK_NAME} /XML $tmp /F | Out-Null;\n\
Remove-Item $tmp -Force -ErrorAction SilentlyContinue;\n\
$null = {exe_q}",
        exe.display()
    );
    let _ = run_powershell(&script)?;
    Ok(())
}

#[allow(dead_code)]
/// Removes the `Vigia-AntiDrift` scheduled task.
pub fn remove_antidrift_task() -> Result<()> {
    let script = format!("schtasks /Delete /TN {TASK_NAME} /F 2>$null | Out-Null");
    let _ = run_powershell(&script)?;
    Ok(())
}
