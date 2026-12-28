//! Silent uninstall command synthesis for Win32 installers (Quiet, MSI, Inno, NSIS).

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
        // Inno Setup
        if (is_inno || lower.contains("unins000.exe") || lower.contains("unins001.exe"))
            && !lower.contains("/verysilent") {
                return format!("{raw} /VERYSILENT /SUPPRESSMSGBOXES /NORESTART");
            }
        // NSIS
        if (lower.contains("uninst.exe") || lower.contains("uninstall.exe"))
            && !lower.contains(" /s") {
                return format!("{raw} /S");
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
            build_uninstall_command("\"C:\\App\\uninstall.exe\"", "", false, true),
            "\"C:\\App\\uninstall.exe\" /S"
        );
        assert_eq!(
            build_uninstall_command("foo.exe", "foo.exe --quiet", false, true),
            "foo.exe --quiet"
        );
    }
}
