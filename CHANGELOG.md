# Changelog

All notable changes to **Vigía** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.0] - 2026-12-30

### Added
- Independent rollback watchdog (`vigia.old.exe --watch-update`) that monitors the newly updated executable without depending on it booting, keeping `vigia.old.exe` until the new window confirms healthy startup after 2 seconds.
- Automatic rollback to the previous version on startup failure with a user-visible warning, plus a manual **Volver a la versión anterior** button in Settings while a backup exists.
- Startup update prompt asking **Actualizar ahora** / **Más tarde** when a newer release is found (preserving `%LOCALAPPDATA%\Vigia\settings.json`).
- Windows-only CI workflow (`.github/workflows/ci.yml`) running `cargo test` and `cargo clippy --all-targets -- -D warnings`.
- Protected-folder write check and Winget/Scoop/Store/`target\` guards in the auto-updater (`src/core/updater.rs`).
- Lightweight zero-fatigue system alerts (`src/core/alerts.rs`) with per-metric cooldowns, real elapsed-time sustained gating, and SMART health mapped by drive letter (`Get-Partition`).
- Layer-0 Windows customization tweaks (13 native, reversible `HKCU` tweaks with group badges and no DLL injection or `WindowMetrics` changes).

### Fixed
- Blank/white screen when restoring Vigía from the system tray or minimized state by waking Slint's renderer (`request_redraw()` + `RedrawWindow`).
- `on_undo_backup` now refreshes the Customization page alongside Privacy/Optimize/History.
- Removed `taskbar_hide_widgets` (blocked by `UCPD.sys` on Win11 23H2/24H2+) and duplicate `taskbar_hide_taskview`.

### Changed
- Standardized repository hygiene for the `pablors.net` ecosystem (`CHANGELOG.md`, `SECURITY.md`, badges, and `pablors.net` links).
- Normalized Windows release artifact naming to `Vigia_<version>_windows_x64.{exe,zip}` with unified `SHA256SUMS.txt` and tag/version check in `release.yml`.
- Confirmed Vigía remains **Windows-only** (no macOS/Linux port).

## [0.6.3] - 2026-12-29

### Added
- Built-in GitHub Releases auto-updater with strict fail-closed `SHA256SUMS.txt` verification.
- Buy Me a Coffee support link and `.github/FUNDING.yml`.
- Windows x64 release workflow producing standalone `.exe`, portable `.zip`, and `SHA256SUMS.txt`.
