# Vigía

**Vigía** es un administrador de tareas, limpiador, gestor de privacidad y desinstalador **gratuito y de código abierto** para Windows 10/11, escrito en **Rust** con interfaz **Slint (Fluent)**.

Inspirado en la filosofía de [Argus](https://github.com/Ray-lea/Argus), pero desarrollado desde cero bajo licencia **MIT**.

## Descargas

[![Última versión](https://img.shields.io/github/v/release/PabloRS98/vigia?label=Release&style=flat-square)](https://github.com/PabloRS98/vigia/releases/latest)
[![Licencia MIT](https://img.shields.io/badge/Licencia-MIT-blue?style=flat-square)](LICENSE)

| Descarga | Descripción |
| --- | --- |
| [**vigia-0.1.0-windows-x64-portable.zip**](https://github.com/PabloRS98/vigia/releases/latest/download/vigia-0.1.0-windows-x64-portable.zip) | Paquete completo con `vigia.exe` y scripts de instalación/desinstalación (`scripts/install.ps1`). |
| [**vigia-0.1.0-windows-x64.exe**](https://github.com/PabloRS98/vigia/releases/latest/download/vigia-0.1.0-windows-x64.exe) | Ejecutable directo portátil para Windows 10/11 (x64), sin instalación. |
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

- **Inicio**: resumen en vivo de CPU, memoria y disco principal con mini-gráficos, espacio recuperable estimado, puntuación de privacidad, programas de arranque y botón **Optimizar ahora** con un clic.
- **Procesos**: lista agrupada (*Aplicaciones*, *Segundo plano*, *Procesos de Windows*), ordenable por columna, con barra de calor de CPU, búsqueda instantánea y acciones (*Finalizar tarea*, *Abrir ubicación*, *Propiedades*, *Buscar en la web*).
- **Rendimiento**: gráficos en tiempo real de CPU, Memoria, cada disco (lectura/escritura y ocupación) y Red, más información estática del hardware y compilación de Windows.
- **Arranque**: lee claves `Run` (HKCU, HKLM, WOW6432Node) y carpetas de Inicio, respetando el estado real de `StartupApproved` y permitiendo activar/desactivar entradas.
- **Servicios**: lista todos los servicios Win32 con filtro para ocultar servicios de Windows, tipo de inicio y estado en tiempo real.
- **Limpieza**:
  - Temporales de usuario y Windows (respetando antigüedad mínima de 24 h).
  - Papelera de reciclaje, miniaturas, informes de errores (WER) y volcados.
  - Caché de Windows Update y Optimización de distribución (con elevación UAC única).
  - Cachés de Chrome, Edge, Brave y Firefox (no toca historial ni cookies; omite navegadores abiertos).
  - Opcionales: caché de shaders, limpieza de componentes DISM y desactivar hibernación.
  - Pestañas adicionales: **Unidades** y **Archivos grandes (> 100 MB)**.
- **Privacidad y telemetría**: 15 ajustes seguros y moderados (telemetría, servicios `DiagTrack`/`dmwappushservice`, ID de publicidad, sugerencias, Bing, Copilot, Recall, historial de actividad, tareas programadas de telemetría, widgets).
- **Optimización**: Modo de juego, Game DVR, HAGS, apps en segundo plano, aceleración de menús/ratón, menú contextual clásico, extensiones de archivo, barra de tareas y plan de *Máximo rendimiento*.
- **Historial de cambios**: guarda copias de seguridad locales en `%LOCALAPPDATA%\Vigia\backups\` antes de aplicar cambios para poder deshacerlos en un clic, más acceso rápido a Restaurar sistema (`rstrui.exe`).
- **Aplicaciones (desinstalador)**: programas Win32 (detección automática de modo silencioso para MSI, Inno Setup y NSIS) y apps de Microsoft Store (con clasificación de *bloatware* recomendado y lista de paquetes protegidos que nunca se ofrecen).
- **Ajustes**: tema (Sistema / Oscuro / Claro), frecuencia de actualización, punto de restauración automático, inicio con Windows y reemplazo opcional de `taskmgr.exe` (solo cuando Vigía está instalado).

## Instalación en Windows

Desde el paquete descargado (`vigia-0.1.0-windows-x64-portable.zip`) o desde el repositorio clonado:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

Esto instala `vigia.exe` en `%LOCALAPPDATA%\Programs\Vigia\` (compilando en `release` solo si no hay un `vigia.exe` ya incluido), crea el acceso directo en el menú Inicio y registra Vigía en *Configuración → Aplicaciones* (con su propio desinstalador `uninstall.ps1`).

## Compilación desde código fuente

Requisitos:
- Rust stable (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools / Community con **VC++ x64** y **Windows 11 SDK**

```powershell
# Compilar en desarrollo
cargo build

# Ejecutar tests unitarios
cargo test

# Compilar versión optimizada
cargo build --release
```

## Seguridad

- Vigía **nunca** ejecuta escrituras en `HKCU` desde el proceso elevado (usa un único ayudante `--admin-task` solo para `HKLM`, servicios, tareas y limpieza de sistema).
- Todos los procesos hijos se lanzan con `CREATE_NO_WINDOW`.
- Antes de aplicar cambios de sistema se ofrece crear un punto de restauración y se guarda una copia local reversible.

## Licencia

[MIT](LICENSE)
