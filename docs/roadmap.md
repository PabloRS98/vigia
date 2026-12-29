# Hoja de ruta técnica de Vigía

Roadmap consolidado a partir de la **auditoría técnica de Neon** y la **investigación competitiva** (*Arquitectura Competitiva y Hoja de Ruta Técnica para Vigía en Windows 10/11*, dic. 2026) frente a 23 utilidades del ecosistema.

## Principios irrenunciables (seguridad y rendimiento)

1. **100 % modo usuario (Ring-3) por defecto**: cero drivers kernel propios y prohibido empaquetar `WinRing0.sys` (bloqueado por Defender por CVE-2020-14979). Cualquier sensor profundo (MSR/SMU/Super I/O) se delegará opcionalmente a **PawnIO** (`namazso.PawnIO`).
2. **Sin limpiadores genéricos de registro**: solo se limpian claves asociadas directamente a un programa recién desinstalado y respaldado previamente.
3. **Prohibido tocar `WindowMetrics`**: evita romper fuentes variables (`Segoe UI Variable`) y escalado HiDPI en Windows 11.
4. **Endurecimiento anti-symlink / TOCTOU**: nunca seguir *reparse points* / *junctions* al borrar y bloquear rutas críticas (`Windows`, `Program Files`, raíces de perfil y `Documentos`).
5. **Nunca preseleccionar `Descargas`** en la limpieza.
6. **Personalización en 3 capas** (sin inyectar DLLs en el proceso principal):
   - **Capa 0 (Registro nativo)**: 0 MB residentes, 0 % CPU, 0 conflictos con anti-cheats.
   - **Capa 1 (Automatizaciones externas)**: hooks de usuario sin inyección DLL.
   - **Capa 2 (Extensión opcional separada)**: barra translúcida XAML TAP con `UnadviseVisualTreeChange`.

## Ya completado (v0.1.0 – v0.3.0)

- [x] Monitor de **Procesos** (grupos minimizables, grupos personalizados guardados, ordenación, barra de calor CPU, búsqueda, acciones rápidas).
- [x] **Rendimiento** (CPU, Memoria, Discos, Red, **GPU NVIDIA NVML** en vivo, **RAM SMBIOS**, histórico persistente 60 s / 1 h / 24 h, animaciones fluidas ~30 fps).
- [x] **Inicio** (gráficos circulares animados, resumen de espacio/privacidad/arranque, Optimizar ahora).
- [x] **Arranque** y **Servicios** (lectura `StartupApproved`, SCM Win32, filtro de servicios de Windows).
- [x] **Limpieza**, **Unidades** y **Archivos grandes (> 100 MB)** (por unidad, progreso en vivo, botón Cancelar).
- [x] **Privacidad y Optimización** (Modo Simple / Avanzado, `DiagTrack` solo en Avanzado, perfiles JSON, **Anti-Drift** con Evento 19 de Windows Update, Historial de copias locales).
- [x] **Personalización Capa 0** (8 ajustes nativos 0 MB RAM + Reiniciar Explorador).
- [x] **Aplicaciones** (Win32 + Store, *bloatware* recomendado, paquetes protegidos, columna *Sin uso desde*, columnas ordenables).
- [x] **Actualizador automático integrado** (GitHub Releases + `--wait-pid` + GitHub Actions).
- [x] **Fix** de «Reiniciar como administrador» (`--wait-pid` con `WaitForSingleObject`).

---

## Fase 0 — Estabilidad, diagnóstico de cierres y rendimiento real (Prioridad máxima)

> Objetivo: que Vigía no se cierre nunca, no degrade el rendimiento del equipo y gaste lo mínimo en reposo.

- [x] **Registro de fallos y panics (`panic_hook`)**: guardar stack traces y errores en `%LOCALAPPDATA%\Vigia\logs\vigia.log` para diagnosticar cierres inesperados.
- [x] **Auditar y corregir cierres en tiempo de ejecución**:
  - [x] Revisar `src/core/hardware.rs` (`nvml-wrapper` / `smbios-lib`), `src/core/apps/store.rs` (inicialización WinRT/COM en hilo secundario), `src/core/elevation.rs` (`WaitForSingleObject` fuera del hilo UI) y timers de Slint.
  - [x] Revisar Event Viewer de Windows para capturar el motivo exacto de los cierres de ayer (si quedaron registrados).
- [x] **Muestreo por capas y pausa en segundo plano**:
  - [x] Comprobar `IsIconic(hwnd)` y `active_page` (`AtomicU8`/`AtomicBool`).
  - [x] Pausar `refresh_processes_specifics`, discos, red y GPU cuando la ventana está minimizada o en pestañas no-monitor.
  - [x] Desactivar el timer de animación de **33 ms** cuando no estés en *Inicio*/*Rendimiento* o cuando los valores ya estén estabilizados.
- [ ] **Tracking ligero en segundo plano con Win32 nativo**: `GetSystemTimes`, `GlobalMemoryStatusEx` y `GetIfTable2` en vez de `sysinfo` completo para el histórico 1 h / 24 h.
- [x] **Zero-copy y caché de procesos**: guardar `Arc<SystemSnapshot>` (sin clonar cientos de `ProcessSample` cada segundo) y cachear metadatos por `(pid, start_time)`.
- [x] **Eliminar reconstrucción masiva de `VecModel`**: actualizar filas *in-place* (`set_row_data`) y no regenerar `Path` SVG si el valor no cambió ≥ 0,1 %.
- [x] **Escritura atómica de `metrics_history.json`** (`tmp` + `rename`) solo cada 5 min y al cerrar.
- [ ] **Control de memoria en Slint**: vigilar fugas de `femtovg` al redimensionar y perfilar la RAM en reposo y minimizado (meta: < 30–40 MB en ventana, < 10 MB en bandeja).

## Fase 1 — Mejoras visuales y estética

> Objetivo: que toda la app se sienta pulida, coherente y nativa de Windows 11 tanto en modo oscuro como en modo claro.

- [x] **Consistencia total en modo claro**: sustituir los widgets nativos que ignoran `Theme.scheme-override` (`LineEdit`, `Button`, `CheckBox`, `ComboBox`) por estilos/componentes alineados con `Theme`.
- [x] **Gráficos a ancho completo y más legibles**: asegurar que los `Sparkline` ocupen el 100 % horizontal de la tarjeta en *Rendimiento*, con etiquetas de escala (0 % / 50 % / 100 %), marco y bordes suaves.
- [x] **Iconos reales de procesos** (`SHGetFileInfoW` con caché por ruta y avatar con inicial si no hay icono).
- [x] **Estética unificada**: revisar espaciados, jerarquía tipográfica, estados vacíos (`EmptyState`) en todas las listas, `ConfirmDialog` estilizado con variante `danger` y `Toast` con auto-ocultado y animación de opacidad.
- [x] **Pulido de paneles de hardware**: cuadrícula real de tarjetas en *Rendimiento* (2 columnas alineadas) para CPU, Memoria, Disco y GPU (incl. temperaturas).
- [x] **Transiciones suaves** en botones, campos, checkboxes, `Toast` y `ConfirmDialog`.
- [ ] **Refinamiento del logo e iconos** en barra de tareas, cabecera y bandeja del sistema (versión oscura/clara del icono si mejora el contraste).

---

## Fase 2 — Seguridad y correcciones pendientes (Auditoría Neon)

- [x] **Sustituir JSON temporal de `elevation.rs` por IPC seguro** en `%LOCALAPPDATA%\Vigia\ipc` (verificación anti-symlink/reparse point + nombres impredecibles).
- [x] **No bloquear el hilo de UI en `elevation.rs`**: `run_elevated_async` mueve `WaitForSingleObject` a un hilo secundario.
- [x] **Endurecer `admin_task.rs`**:
  - [x] `UninstallWin32`: split de línea de comandos en Rust puro sin `cmd.exe /C`.
  - [x] `DeletePaths`: validar *reparse points*/*junctions* y bloquear rutas críticas (`System32`, raíz de disco, perfil, `Documentos`).
  - [x] `ServiceControl`: lista blanca de operaciones (`start`/`stop`/`restart`) y esperar estado real (`wait_for_service_stopped`) en vez de `sleep(800ms)`.
  - [x] `TaskMgrReplace`: validar que `exe` apunta al propio `current_exe()`.
  - [x] `KillProcess`: respetar el campo `tree: bool`.
- [x] **Integridad en `updater.rs`**: verificar `SHA-256` (archivo `SHA256SUMS.txt` en la release), soportar sufijos *pre-release* (`1.0.0-rc.1 < 1.0.0`) y actualizar `DisplayVersion` en el registro al autoactualizarse.
- [x] **Mejoras en `tweaks/engine.rs` y `backup.rs`**:
  - [x] Evaluar estado real de servicios en `evaluate_status` (clave `Start` en registro).
  - [x] Respaldar también `RegKey`, `Service` y `Task` para rollback completo.
  - [x] Guardar backup + aplicar `HKCU` **después** de confirmar elevación UAC en tweaks que requieren admin (`plan_tweaks` + `commit_hkcu_and_backup`).
  - [x] Leer `replace_taskmgr` desde el registro real en lugar de `settings.json`, y limpiar/bloquear IFEO en `uninstall.ps1`.
- [x] **Mejoras en `cleaner/*` y `apps/*`**:
  - [x] Comprobar `skip_if_process` también en `clean_categories` (no solo en `scan_rule`).
  - [x] Esperar a que `wuauserv` y `bits` se detengan antes de limpiar Windows Update y no arrancarlos si estaban deshabilitados.
  - [x] Reportar bytes reales liberados en Papelera e hibernación.
  - [x] Evitar `admin: true` sobre `%LOCALAPPDATA%` en `wer_user` y `crash_dumps_user`.
  - [x] Deshabilitar botón *Limpiar* mientras limpia y quitar fila al enviar archivo grande a Papelera.
  - [x] En `win32.rs`, usar ID compuesto `hive_tag + key_name` para evitar colisiones entre `HKLM`, `WOW6432Node` y `HKCU`.
  - [x] En `uninstall.rs`, entrecomillar `UninstallString` con espacios antes de añadir flags silenciosos.
  - [x] En `store.rs`, inicializar WinRT/COM (`CoInitializeEx`) en el hilo secundario.
- [x] **Pulido UI/UX**:
  - [x] `on_kill_selected`: respetar `tree: bool` (conectar `kill_process_tree`).
  - [x] *Percent-encoding* real en `on_search_web`.
  - [x] Conectar `ConfirmDialog` a acciones destructivas y auto-ocultar `Toast` tras 4 s.
  - [x] Mover `list_services` y `refresh_summary` (Inicio) fuera del hilo UI.
  - [x] Re-aplicar `DWMWA_USE_IMMERSIVE_DARK_MODE` al cambiar de tema en Ajustes.
  - [x] Hacer que **Optimizar con un clic** ejecute también la limpieza recomendada (no solo privacidad).
  - [x] Añadir acciones en **Servicios** (Iniciar / Detener / Reiniciar / Tipo de inicio).
  - [x] Conectar `SharedSampler::set_interval_ms` para aplicar cambios de frecuencia **sin reiniciar**.

---

*(Las tareas de optimización de CPU/RAM en reposo de la auditoría de Neon se han integrado en la **Fase 0** para priorizar la estabilidad y eliminar cualquier impacto en el rendimiento del equipo.)*

## Fase 3 — Quick Wins pendientes

- [x] **Bandeja del sistema (`SystemTrayIcon`)** nativa de Slint 1.19 (*Abrir Vigía* / *Ocultar en bandeja* / *Salir*).
- [x] **Cachés de apps de terceros**: Discord, Steam (`htmlcache`), Spotify, VS Code, Slack/Teams, npm/pip/Cargo y subcarpetas modernas de Chromium (`Service Worker\CacheStorage`, `GrShaderCache`, `DawnWebGPUCache`).
- [x] **Lista de exclusiones (whitelist)** en Limpieza (`cleaner_exclusions` en `settings.json`) + caché DNS y logs antiguos (`CBS`, `DISM`).
- [x] **Más ajustes de privacidad**: OneDrive, telemetría de Edge/Office, *Clipboard Cloud Sync*, *Wi-Fi Sense*, P2P de *Delivery Optimization*, anuncios de *Spotlight/Lockscreen* y permisos globales de cámara/micrófono (Modo Avanzado).
- [x] **Filtros de estado en Privacidad/Optimización** (*Todos / Aplicados / No aplicados / Parciales*).
- [x] **Finalizar árbol** en barra de acciones de *Procesos* (junto a *Finalizar tarea*).
- [x] **Control avanzado de Procesos**: suspender/reanudar (`NtSuspendProcess`/`NtResumeProcess`), prioridad (`Baja`/`Normal`/`Alta`) y **File Locks** (Windows Restart Manager API).
- [x] **Mejoras en Aplicaciones**: ruta de instalación, tipo de instalador (`MSI`/`Inno`/`NSIS`/`Win32`/`Store`), detección de **entradas huérfanas** y botones *Abrir carpeta* / *Abrir registro*.

## Fase 4 — Esfuerzo Medio

- [x] **Escáner de residuos tras desinstalar (Leftovers Scanner)** con puntuación de confianza y **cuarentena reversible de 14 días**.
- [x] **Soporte `winget`**: listar, actualizar y desinstalar paquetes desde Vigía (nueva pestaña `winget` en *Aplicaciones*).
- [x] **Cola de desinstalación silenciosa con progreso real** (Win32 y `winget`).
- [x] **Gestor ampliado de Arranque**: añadido soporte `RunOnce` (usuario y sistema).
- [x] **Limpieza granular de navegadores (opt-in)**: cookies con whitelist por dominio (`cleaner_cookie_whitelist`), historial, sesiones y **VACUUM de bases SQLite** (`core::cleaner::browser_db`, vía `sqlite3.exe`).
- [x] **Buscador de archivos duplicados** (tamaño → primeros 4 KB → `SHA-256`) en `core::cleaner::duplicates`.
- [x] **Personalización Capa 1 (sin inyección DLL)**: **Mini-monitor flotante** (`MiniMonitorWindow`, always-on-top, CPU/RAM/Disco C:).

## Fase 5 — Esfuerzo Grande

- [ ] **Monitor avanzado de GPU/NPU**: DXGI/PDH/D3DKMT genérico + `ADLX` (AMD) e `IGCL` (Intel).
- [ ] **Salud SMART y temperatura de discos** (`IOCTL_STORAGE_QUERY_PROPERTY` / NVMe Log `0x02` cada 30–60 s).
- [ ] **Analizador NTFS `$MFT`** ultrarrápido (tipo WizTree libre).
- [ ] **Monitor de instalaciones en tiempo real sin driver vía ETW (`ferrisetw`)**.
- [x] **Borrado seguro (*shredding*)** en `core::cleaner::shred` (sobrescritura + rename + borrado, anti-symlink y bloqueo de rutas críticas).
- [ ] **Conector opcional PawnIO** (sensores CPU/VRM/ventiladores sin driver propio) y **control de curvas de ventilador** con histéresis.
- [ ] **Extensión opcional descargable Capa 2** (barra translúcida XAML TAP con `UnadviseVisualTreeChange`).
- [x] **CLI JSON (`--dry-run`)** (`vigia.exe --cli-json status|scan|privacy|clean --dry-run`).
