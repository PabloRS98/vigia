# Vigía

[English](README.md) | **Español**

**Vigía** es un administrador de tareas, limpiador, gestor de privacidad y desinstalador **gratuito y de código abierto** para Windows 10/11, escrito en **Rust** con interfaz **Slint (Fluent)**.

Inspirado en la filosofía de [Argus](https://github.com/Ray-lea/Argus), pero desarrollado desde cero bajo licencia **MIT**.

## Descargas

[![CI](https://github.com/PabloRS98/vigia/actions/workflows/ci.yml/badge.svg?style=flat-square)](https://github.com/PabloRS98/vigia/actions/workflows/ci.yml)
[![Última versión](https://img.shields.io/github/v/release/PabloRS98/vigia?label=Release&style=flat-square)](https://github.com/PabloRS98/vigia/releases/latest)
[![Licencia MIT](https://img.shields.io/badge/Licencia-MIT-blue?style=flat-square)](LICENSE)
[![Web](https://img.shields.io/badge/web-pablors.net-111827?style=flat-square)](https://pablors.net)
[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-pablors-FFDD00?style=flat-square&logo=buy-me-a-coffee&logoColor=black)](https://buymeacoffee.com/pablors)

| Descarga | Descripción |
| --- | --- |
| [**vigia-windows-x64-portable.zip**](https://github.com/PabloRS98/vigia/releases/latest) | Paquete completo con `vigia.exe` y scripts de instalación/desinstalación (`scripts/install.ps1`). |
| [**vigia-windows-x64.exe**](https://github.com/PabloRS98/vigia/releases/latest) | Ejecutable directo portátil para Windows 10/11 (x64), sin instalación. |
| [**Todas las versiones**](https://github.com/PabloRS98/vigia/releases) | Historial completo de releases y notas de versión. |

> **Nota de SmartScreen:** al ser un ejecutable nuevo sin certificado de firma comercial, Windows Defender SmartScreen puede mostrar un aviso la primera vez (*Más información → Ejecutar de todas formas*).

## Capturas

![Inicio](docs/screenshots/home.png)

| Rendimiento | Privacidad |
| --- | --- |
| ![Rendimiento](docs/screenshots/performance.png) | ![Privacidad](docs/screenshots/privacy.png) |

| Limpieza | Ajustes |
| --- | --- |
| ![Limpieza](docs/screenshots/cleaner.png) | ![Ajustes](docs/screenshots/settings.png) |

## Funciones principales

- **Inicio**: gráficos circulares fluidos para CPU, memoria y disco principal, espacio recuperable estimado, puntuación de privacidad, programas de arranque y botón **Optimizar ahora**.
- **Procesos**: grupos minimizables (*Aplicaciones*, *Segundo plano*, *Procesos de Windows*), **grupos personalizados** guardados en `settings.json`, columnas ordenables, barra de calor de CPU, búsqueda en vivo y acciones rápidas.
- **Rendimiento**: gráficos fluidos de CPU, memoria, cada disco y red, con histórico persistente (**60 s / 1 h / 24 h**) y panel de detalles contextual (incluyendo temperatura ACPI cuando esté disponible).
- **Arranque**: claves `Run` (HKCU, HKLM, WOW6432Node) y carpetas de Inicio respetando el estado real de `StartupApproved`.
- **Servicios**: todos los servicios Win32 con filtro para ocultar servicios de Windows.
- **Limpieza**: temporales (24 h), papelera, miniaturas, Windows Update, Optimización de distribución, WER, volcados, cachés de navegadores (Chrome/Edge/Brave/Firefox sin tocar historial ni cookies), **Unidades** y **Archivos grandes (> 100 MB)** por unidad con progreso y botón Cancelar.
- **Privacidad, Optimización e Historial**: ajustes seguros y moderados (telemetría, servicios, anuncios, Bing, Copilot, Recall, tareas, juegos, interfaz), copias locales en `%LOCALAPPDATA%\Vigia\backups\` para deshacer en un clic y acceso a Restaurar sistema (`rstrui.exe`).
- **Aplicaciones**: desinstalador Win32 (modo silencioso MSI/Inno/NSIS) y Microsoft Store (bloatware recomendado + paquetes protegidos), columna **Sin uso desde** y **columnas ordenables**.
- **Ajustes**: tema Sistema/Oscuro/Claro, **Modo simple / avanzado**, frecuencia de actualización, punto de restauración automático, inicio con Windows, seguimiento en segundo plano, reemplazo opcional de `taskmgr.exe` y **actualizador automático integrado**.
- **Personalización (Capa 0 · Ring-3)**: 13 ajustes nativos y reversibles de barra de tareas, Explorador y efectos visuales (0 MB RAM, sin inyección de DLLs) junto con mini-monitor flotante.

## Instalación en Windows

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

## Compilación desde código fuente

```powershell
cargo build
cargo test
cargo build --release
```

## Licencia

[MIT](LICENSE)

## Apoyar el proyecto

Vigía es gratuito y de código abierto. Si te resulta útil para mantener tu PC limpio y rápido, puedes invitarme a un café:

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-pablors-FFDD00?style=for-the-badge&logo=buy-me-a-coffee&logoColor=black)](https://buymeacoffee.com/pablors)
