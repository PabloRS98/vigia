# Vigía

**Vigía** es un administrador de tareas, limpiador, gestor de privacidad y desinstalador **gratuito y de código abierto** para Windows 10/11, escrito en **Rust** con interfaz **Slint (Fluent)**.

Inspirado en la filosofía de [Argus](https://github.com/Ray-lea/Argus), pero desarrollado desde cero bajo licencia **MIT**.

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

## Compilación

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

### Capturas automáticas de UI

```powershell
cargo build --features snapshot
target\debug\vigia.exe --snapshot target\shots\home.png --page home --theme dark
```

## Instalación en Windows

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

Esto compila en modo `release`, copia `vigia.exe` a `%LOCALAPPDATA%\Programs\Vigia\`, crea el acceso directo en el menú Inicio y registra Vigía en *Configuración → Aplicaciones* (con su propio desinstalador `uninstall.ps1`).

## Seguridad

- Vigía **nunca** ejecuta escrituras en `HKCU` desde el proceso elevado (usa un único ayudante `--admin-task` solo para `HKLM`, servicios, tareas y limpieza de sistema).
- Todos los procesos hijos se lanzan con `CREATE_NO_WINDOW`.
- Antes de aplicar cambios de sistema se ofrece crear un punto de restauración y se guarda una copia local reversible.

## Licencia

[MIT](LICENSE)
