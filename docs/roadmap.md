# Hoja de ruta técnica de Vigía

Resumen estratégico extraído de la investigación competitiva (*Arquitectura Competitiva y Hoja de Ruta Técnica para Vigía en Windows 10/11*, dic. 2026) frente a 23 utilidades del ecosistema (Process Explorer, System Informer, Argus Task Manager, HWiNFO, CPU-Z, CrystalDiskInfo, NZXT CAM, CCleaner, BleachBit, Wise Disk Cleaner, WizTree, Autoruns, O&O ShutUp10++, Chris Titus WinUtil, privacy.sexy, BCUninstaller, Revo Uninstaller, Geek Uninstaller, Windhawk, TranslucentTB, ExplorerPatcher y Winaero Tweaker).

## Principios irrenunciables (seguridad y rendimiento)

1. **100 % modo usuario (Ring-3) por defecto**: cero drivers kernel propios y prohibido empaquetar `WinRing0.sys` (bloqueado por Defender por CVE-2020-14979). Cualquier sensor profundo (MSR/SMU/Super I/O) se delegará opcionalmente a **PawnIO** (`namazso.PawnIO`).
2. **Sin limpiadores genéricos de registro**: solo se limpian claves asociadas directamente a un programa recién desinstalado y respaldado previamente.
3. **Prohibido tocar `WindowMetrics`**: evita romper fuentes variables (`Segoe UI Variable`) y escalado HiDPI en Windows 11.
4. **Endurecimiento anti-symlink / TOCTOU**: nunca seguir *reparse points* / *junctions* al borrar y bloquear rutas críticas (`Windows`, `Program Files`, raíces de perfil y `Documentos`).
5. **Nunca preseleccionar `Descargas`** en la limpieza.
6. **Personalización en 3 capas** (sin inyectar DLLs en el proceso principal):
   - **Capa 0 (Registro nativo)**: 0 MB residentes, 0 % CPU, 0 conflictos con anti-cheats.
   - **Capa 1 (Automatizaciones externas)**: hooks de usuario sin inyección DLL (volumen con rueda, auto-ocultado al maximizar, mini-monitor).
   - **Capa 2 (Extensión opcional separada)**: barra translúcida XAML TAP con `UnadviseVisualTreeChange`.
7. **Objetivo de memoria en Slint**: evaluar migración de `femtovg` → `skia-d3d` (~17,5 MB base frente a >51 MB en `femtovg`) y patrón *Drop Window on Tray* con `SystemTrayIcon` nativo.

## Roadmap priorizado

### Quick Wins (próximas versiones)
- **Monitor nativo + File Locks + Modo Eficiencia**: `NtQuerySystemInformation`, árbol completo, `PROCESS_POWER_THROTTLING_STATE`, arrastrar archivo para ver bloqueos.
- **Privacidad transaccional + «Anti-Drift» post-Windows Update**: exportación/importación JSON de perfiles y tarea programada disparada solo por el **Evento 19** de Windows Update (0 MB residentes).
- **Personalización Capa 0**: `TaskbarEndTask`, segundos en el reloj (`ShowSecondsInSystemClock`), `LastActiveClick`, `Alt+Tab` solo ventanas, vista compacta del Explorador y controles nativos de barra Win11 26H2+.
- **Telemetría Hardware Ring-3**: `smbios-lib` (DDR/velocidad/slots), DXGI/D3DKMT/DXCore (GPU/NPU), `nvml-wrapper` / ADLX / IGCL (temp/potencia GPU), `IOCTL_STORAGE_QUERY_PROPERTY` (SMART/NVMe Log `0x02`) y EMI para potencia CPU en Win11.
- **Limpiador seguro ampliado**: escaneo paralelo con `rayon`, lista blanca de cookies por dominio, cachés de Discord/Steam/Spotify/VS Code y `System Slimming`.
- **Desinstalador con cuarentena 14 días**: residuos de alta confianza reversibles y soporte `winget`.

### Esfuerzo Medio
- **Analizador NTFS `$MFT` + Treemap en Slint + Duplicados `blake3`**.
- **Monitor de instalaciones en tiempo real sin driver vía ETW (`ferrisetw`)**.
- **Auditor de inicio forense (ASEP) + historial de 30 días + Hunter Mode**.
- **Personalización Capa 1** (volumen con rueda, auto-ocultado inteligente, acciones en espacio vacío de la barra, mini-monitor flotante).

### Esfuerzo Grande
- Conector opcional **PawnIO** para sensores de silicio (CPU/VRM/ventiladores) y memoria compartida sin límite de 12 h.
- Control de curvas de ventiladores con histéresis y salvaguarda Zero-RPM.
- Extensión opcional descargable de barra translúcida XAML TAP (Capa 2).
- Edición portable forense + CLI JSON con `--dry-run` + servidor MCP local de solo lectura.
