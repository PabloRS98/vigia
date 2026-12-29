//! Windows Package Manager (winget) integration: list, upgrade and uninstall.

use crate::core::winutil::run_hidden;
use anyhow::{Context, Result};

#[derive(Debug, Clone)]
pub struct WingetPkg {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

/// Lists installed packages via `winget list --disable-interactivity`.
pub fn list_winget_packages() -> Result<Vec<WingetPkg>> {
    let out = run_hidden(
        "winget",
        &[
            "list",
            "--disable-interactivity",
            "--accept-source-agreements",
        ],
    )
    .context("No se encontró winget en el sistema")?;
    if !out.status.success() {
        anyhow::bail!("winget devolvió un error al listar paquetes");
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_winget_table(&text))
}

/// Upgrades a single package silently via `winget upgrade --id <id> --exact`.
pub fn upgrade_winget(id: &str) -> Result<()> {
    let out = run_hidden(
        "winget",
        &[
            "upgrade",
            "--id",
            id,
            "--exact",
            "--silent",
            "--disable-interactivity",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ],
    )
    .context("No se pudo ejecutar winget upgrade")?;
    if !out.status.success() {
        anyhow::bail!("winget upgrade falló para {id}");
    }
    Ok(())
}

/// Uninstalls a single package silently via `winget uninstall --id <id> --exact`.
pub fn uninstall_winget(id: &str) -> Result<()> {
    let out = run_hidden(
        "winget",
        &[
            "uninstall",
            "--id",
            id,
            "--exact",
            "--silent",
            "--disable-interactivity",
        ],
    )
    .context("No se pudo ejecutar winget uninstall")?;
    if !out.status.success() {
        anyhow::bail!("winget uninstall falló para {id}");
    }
    Ok(())
}

/// Parses a column-aligned `winget list` table using the header separator line (`---`).
/// Strips `\r` spinner prefixes and converts UTF-8 byte offsets to char indices.
pub fn parse_winget_table(output: &str) -> Vec<WingetPkg> {
    let lines: Vec<&str> = output
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(l))
        .collect();
    let Some(sep_idx) = lines.iter().position(|l| l.starts_with("---")) else {
        return Vec::new();
    };
    if sep_idx == 0 {
        return Vec::new();
    }
    let header = lines[sep_idx - 1];
    let char_pos = |needle: &str| -> Option<usize> {
        header.find(needle).map(|b| header[..b].chars().count())
    };
    let id_col = char_pos("Id").unwrap_or(0);
    let ver_col = char_pos("Version").or_else(|| char_pos("Versión")).unwrap_or(0);
    let avail_col = char_pos("Available").or_else(|| char_pos("Disponible"));
    let src_col = char_pos("Source").or_else(|| char_pos("Origen"));
    if id_col == 0 || ver_col <= id_col {
        return Vec::new();
    }

    let mut out = Vec::new();
    for line in &lines[sep_idx + 1..] {
        if line.trim().is_empty() || line.chars().count() < ver_col {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let slice = |start: usize, end: Option<usize>| -> String {
            if start >= chars.len() {
                return String::new();
            }
            let e = end.unwrap_or(chars.len()).min(chars.len());
            chars[start..e].iter().collect::<String>().trim().to_string()
        };
        let name = slice(0, Some(id_col));
        let id = slice(id_col, Some(ver_col));
        let (version, available) = if let Some(ac) = avail_col {
            let v = slice(ver_col, Some(ac));
            let av = slice(ac, src_col);
            (v, av)
        } else {
            (slice(ver_col, src_col), String::new())
        };
        if !name.is_empty() && !id.is_empty() {
            out.push(WingetPkg {
                name,
                id,
                version,
                available,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winget_table_parser() {
        let sample = "\
Name           Id                  Version  Available Source
-------------------------------------------------------------
7-Zip 24.08    7zip.7zip           24.08    24.09     winget
Git            Git.Git             2.47.0             winget
StoreApp       XP89DCGQ3K6VLD      1.0.0              msstore
";
        let pkgs = parse_winget_table(sample);
        assert_eq!(pkgs.len(), 3);
        assert_eq!(pkgs[0].id, "7zip.7zip");
        assert_eq!(pkgs[0].available, "24.09");
        assert_eq!(pkgs[1].id, "Git.Git");
        assert_eq!(pkgs[1].available, "");
        assert_eq!(pkgs[2].available, "");
    }

    #[test]
    fn winget_table_parser_spanish_utf8() {
        let sample = "\
Nombre         Id                  Versión  Disponible Origen
--------------------------------------------------------------
7-Zip 24.08    7zip.7zip           24.08    24.09      winget
";
        let pkgs = parse_winget_table(sample);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].available, "24.09");
    }
}
