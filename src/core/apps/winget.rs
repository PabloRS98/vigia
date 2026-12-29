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
pub fn parse_winget_table(output: &str) -> Vec<WingetPkg> {
    let lines: Vec<&str> = output.lines().collect();
    let Some(sep_idx) = lines.iter().position(|l| l.starts_with("---")) else {
        return Vec::new();
    };
    if sep_idx == 0 {
        return Vec::new();
    }
    let header = lines[sep_idx - 1];
    let id_col = header.find("Id").unwrap_or(0);
    let ver_col = header.find("Version").or_else(|| header.find("Versión")).unwrap_or(0);
    let avail_col = header.find("Available").or_else(|| header.find("Disponible"));
    if id_col == 0 || ver_col <= id_col {
        return Vec::new();
    }

    let mut out = Vec::new();
    for line in &lines[sep_idx + 1..] {
        if line.trim().is_empty() || line.chars().count() < ver_col {
            continue;
        }
        let slice = |start: usize, end: Option<usize>| -> String {
            let chars: Vec<char> = line.chars().collect();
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
            let rest = slice(ac, None);
            let av = rest.split_whitespace().next().unwrap_or("").to_string();
            let av = if av.eq_ignore_ascii_case("winget") {
                String::new()
            } else {
                av
            };
            (v, av)
        } else {
            (slice(ver_col, None).split_whitespace().next().unwrap_or("").to_string(), String::new())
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
";
        let pkgs = parse_winget_table(sample);
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].id, "7zip.7zip");
        assert_eq!(pkgs[0].available, "24.09");
        assert_eq!(pkgs[1].id, "Git.Git");
        assert_eq!(pkgs[1].available, "");
    }
}
