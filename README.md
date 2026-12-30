# Vigía

**English** | [Español](README.es.md)

**Vigía** is a **free, open-source** Windows 10/11 task manager, disk cleaner, privacy manager, and uninstaller built in **Rust** with a native **Slint (Fluent)** interface.

Inspired by the philosophy of [Argus](https://github.com/Ray-lea/Argus), written from scratch under the **MIT** license.

## Downloads

[![CI](https://github.com/PabloRS98/vigia/actions/workflows/ci.yml/badge.svg?style=flat-square)](https://github.com/PabloRS98/vigia/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/PabloRS98/vigia?label=Release&style=flat-square)](https://github.com/PabloRS98/vigia/releases/latest)
[![MIT License](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)
[![Website](https://img.shields.io/badge/web-pablors.net-111827?style=flat-square)](https://pablors.net)
[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-pablors-FFDD00?style=flat-square&logo=buy-me-a-coffee&logoColor=black)](https://buymeacoffee.com/pablors)

| Download | Description |
| --- | --- |
| [**vigia-windows-x64-portable.zip**](https://github.com/PabloRS98/vigia/releases/latest) | Full package including `vigia.exe` and install/uninstall scripts (`scripts/install.ps1`). |
| [**vigia-windows-x64.exe**](https://github.com/PabloRS98/vigia/releases/latest) | Standalone portable executable for Windows 10/11 (x64), no installation required. |
| [**All Releases**](https://github.com/PabloRS98/vigia/releases) | Full release history, changelogs, and checksums. |

> **SmartScreen note:** because this executable is not yet signed with a commercial certificate, Windows Defender SmartScreen may display a warning on first run (*More info → Run anyway*).

## Screenshots

![Home](docs/screenshots/home.png)

| Performance | Privacy |
| --- | --- |
| ![Performance](docs/screenshots/performance.png) | ![Privacy](docs/screenshots/privacy.png) |

| Cleaner | Settings |
| --- | --- |
| ![Cleaner](docs/screenshots/cleaner.png) | ![Settings](docs/screenshots/settings.png) |

## Key Features

- **Home Dashboard**: smooth circular donut gauges for CPU, Memory, and Main Disk, reclaimable space estimate, privacy score, enabled startup entries, and a **One-Click Optimize** action.
- **Processes**: collapsible groups (*Apps*, *Background*, *Windows Processes*), **custom user-defined groups** saved to `settings.json`, sortable columns, CPU heat bars, live search, and quick actions (*End task*, *Open location*, *Properties*, *Search web*).
- **Performance**: smooth real-time charts for CPU, Memory, each Drive (read/write throughput & usage), and Network, with **60 s / 1 h / 24 h** persistent history and a contextual hardware details panel (including ACPI temperature when available).
- **Startup**: enumerates `Run` keys (`HKCU`, `HKLM`, `WOW6432Node`) and Startup folders while respecting real `StartupApproved` state.
- **Services**: lists all Win32 services with live status badges, startup type, and a filter to hide Windows services.
- **Cleaner**:
  - User & Windows temporary files (24 h minimum age), Recycle Bin, thumbnails, Windows Update cache, Delivery Optimization, WER, crash dumps, and browser caches (Chrome, Edge, Brave, Firefox — skips open browsers and never touches cookies/history).
  - Optional: shader caches, DISM component cleanup, and disabling hibernation.
  - Extra tabs: **Drives** and **Large Files (> 100 MB)** with per-drive selector, live progress, and cancel button.
- **Privacy & Telemetry**: safe and moderate toggles for telemetry, `DiagTrack`/`dmwappushservice`, advertising ID, suggestions, Bing search, Copilot, Recall, activity history, scheduled telemetry tasks, and widgets.
- **Optimization**: Game Mode, Game DVR, HAGS, background apps, menu/mouse tweaks, classic context menu, file extensions, taskbar alignment, and Ultimate Performance power plan.
- **Change History**: local backups in `%LOCALAPPDATA%\Vigia\backups\` for one-click rollback, plus quick access to Windows System Restore (`rstrui.exe`).
- **Applications (Uninstaller)**: Win32 programs (auto-detects silent uninstall flags for MSI, Inno Setup, and NSIS) and Microsoft Store apps (with recommended bloatware tagging, protected system-package guard, **last-used age**, and **sortable columns**).
- **Settings**: System / Dark / Light theme, **Simple / Advanced mode**, refresh interval, automatic restore point, start with Windows, background tracking (1 h / 24 h history), optional Task Manager (`taskmgr.exe`) replacement via IFEO, and **built-in GitHub Releases auto-updater**.
- **Customization (Layer 0 · Ring-3)**: 13 native, reversible taskbar, Explorer, and visual performance tweaks (0 MB RAM, no DLL injection) plus a floating mini-monitor.

## Installation on Windows

From the downloaded portable zip or a local clone:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

This installs `vigia.exe` to `%LOCALAPPDATA%\Programs\Vigia\`, creates a Start Menu shortcut, optionally asks to enable startup/background tracking, and registers Vigía in *Settings → Apps* (with `uninstall.ps1`).

## Build from Source

Requirements:
- Rust stable (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools / Community with **C++ x64** and **Windows 11 SDK**

```powershell
# Development build
cargo build

# Run unit tests
cargo test

# Optimized release build
cargo build --release
```

## Security

- Vigía **never** writes to `HKCU` from the elevated helper (`--admin-task` is strictly reserved for `HKLM`, services, scheduled tasks, restore points, and system cleanup).
- All child processes run hidden via `CREATE_NO_WINDOW`.
- Automatic restore-point and local backup options protect system changes.

## License

[MIT](LICENSE)

## Support

Vigía is free and open source. If it saves you time or helps keep your Windows PC clean and fast, you can support its development:

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-pablors-FFDD00?style=for-the-badge&logo=buy-me-a-coffee&logoColor=black)](https://buymeacoffee.com/pablors)
