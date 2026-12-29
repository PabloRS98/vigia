//! Optional secure file shredding (overwrite + rename + delete) for HDDs.
//! Note: On SSDs with wear leveling, overwriting does not guarantee physical erasure.

use crate::core::admin_task::is_safe_delete_path;
use anyhow::{Context, Result};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

/// Overwrites a regular file `passes` times (default 1–3), renames it to a neutral name, and deletes it.
/// Refuses symlinks, reparse points, directories, and protected system/user roots.
#[allow(dead_code)]
pub fn shred_file(path: &Path, passes: u8) -> Result<()> {
    if !is_safe_delete_path(path) {
        anyhow::bail!("Ruta protegida o enlace simbólico rechazado");
    }
    let meta = std::fs::symlink_metadata(path).context("Archivo no encontrado")?;
    if !meta.file_type().is_file() {
        anyhow::bail!("Solo se pueden triturar archivos regulares");
    }
    let len = meta.len();
    let num_passes = passes.clamp(1, 3);

    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .context("No se pudo abrir el archivo para sobrescritura")?;
        let patterns: [u8; 3] = [0x00, 0xFF, 0xAA];
        let mut buf = vec![0u8; 65536];
        for p in 0..num_passes {
            file.seek(SeekFrom::Start(0))?;
            buf.fill(patterns[p as usize]);
            let mut rem = len;
            while rem > 0 {
                let chunk = (rem as usize).min(buf.len());
                file.write_all(&buf[..chunk])?;
                rem -= chunk as u64;
            }
            file.sync_all()?;
        }
    }

    let tmp_name = path.with_file_name(format!(".vigia_shred_{}", std::process::id()));
    let target = if std::fs::rename(path, &tmp_name).is_ok() {
        tmp_name
    } else {
        path.to_path_buf()
    };
    std::fs::remove_file(&target).context("No se pudo eliminar el archivo sobrescrito")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shred_file_overwrites_and_removes() {
        let tmp = std::env::temp_dir().join(format!("vigia_shred_test_{}.bin", std::process::id()));
        std::fs::write(&tmp, b"secret-payload-123456").unwrap();
        shred_file(&tmp, 2).unwrap();
        assert!(!tmp.exists());
    }

    #[test]
    fn shred_rejects_system_root() {
        assert!(shred_file(Path::new("C:\\Windows\\System32\\cmd.exe"), 1).is_err());
    }
}
