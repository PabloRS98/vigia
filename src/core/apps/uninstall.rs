//! Silent uninstall command synthesis for Win32 installers (Quiet, MSI, Inno, NSIS).

/// Wraps an unquoted executable path containing spaces in double quotes before appending flags.
pub fn quote_exe_if_needed(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('"') || !trimmed.contains(' ') {
        return trimmed.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(pos) = lower.find(".exe") {
        let end = pos + 4;
        let exe = &trimmed[..end];
        let rest = &trimmed[end..];
        if rest.is_empty() {
            return format!("\"{exe}\"");
        }
        if rest.starts_with(' ') {
            return format!("\"{exe}\"{rest}");
        }
    }
    format!("\"{trimmed}\"")
}

/// Returns true if the uninstall command delegates to an external game launcher
/// (Steam, Epic, Battle.net, Riot, Ubisoft, EA, GOG) that can freeze if flooded concurrently.
pub fn is_launcher_uninstall(cmd: &str) -> bool {
    let l = cmd.to_ascii_lowercase();
    l.contains("steam://")
        || l.contains("steam.exe")
        || l.contains("epicgameslauncher")
        || l.contains("battle.net")
        || l.contains("battlenet")
        || l.contains("riotclientservices")
        || l.contains("uplay://")
        || l.contains("upc.exe")
        || l.contains("ea://")
        || l.contains("origin://")
        || l.contains("gog galaxy")
}

/// Builds the best uninstall command string for a Win32 app.
pub fn build_uninstall_command(
    uninstall_string: &str,
    quiet_uninstall_string: &str,
    is_inno: bool,
    prefer_silent: bool,
) -> String {
    if prefer_silent && !quiet_uninstall_string.trim().is_empty() {
        return quiet_uninstall_string.trim().to_string();
    }

    let raw = uninstall_string.trim();
    if prefer_silent {
        let lower = raw.to_ascii_lowercase();
        // MSI: MsiExec.exe /I{GUID} or /X{GUID}
        if lower.contains("msiexec")
            && let Some(start) = raw.find('{')
                && let Some(rel_end) = raw[start..].find('}') {
                    let guid = &raw[start..=start + rel_end];
                    return format!("msiexec.exe /x {guid} /qn /norestart");
                }
        let quoted = quote_exe_if_needed(raw);
        // Inno Setup
        if (is_inno || lower.contains("unins000.exe") || lower.contains("unins001.exe"))
            && !lower.contains("/verysilent") {
                return format!("{quoted} /VERYSILENT /SUPPRESSMSGBOXES /NORESTART");
            }
        // NSIS
        if (lower.contains("uninst.exe") || lower.contains("uninstall.exe"))
            && !lower.contains(" /s") {
                return format!("{quoted} /S");
            }
    }

    raw.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_command_detection() {
        assert_eq!(
            build_uninstall_command("MsiExec.exe /I{1234-ABCD}", "", false, true),
            "msiexec.exe /x {1234-ABCD} /qn /norestart"
        );
        assert_eq!(
            build_uninstall_command("\"C:\\App\\unins000.exe\"", "", true, true),
            "\"C:\\App\\unins000.exe\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
        );
        assert_eq!(
            build_uninstall_command("C:\\Program Files\\App\\unins000.exe", "", true, true),
            "\"C:\\Program Files\\App\\unins000.exe\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
        );
        assert_eq!(
            build_uninstall_command("\"C:\\App\\uninstall.exe\"", "", false, true),
            "\"C:\\App\\uninstall.exe\" /S"
        );
        assert_eq!(
            build_uninstall_command("foo.exe", "foo.exe --quiet", false, true),
            "foo.exe --quiet"
        );
    }

    #[test]
    fn detects_launcher_uninstallers() {
        assert!(is_launcher_uninstall("\"C:\\Program Files (x86)\\Steam\\steam.exe\" steam://uninstall/1234"));
        assert!(is_launcher_uninstall("C:\\Epic\\EpicGamesLauncher.exe"));
        assert!(!is_launcher_uninstall("msiexec.exe /x {1234-ABCD} /qn /norestart"));
        assert!(!is_launcher_uninstall("\"C:\\App\\unins000.exe\" /VERYSILENT"));
    }
}
