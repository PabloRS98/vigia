//! Windows services enumeration via SCM APIs.

use crate::core::apps::bloat::SafetyLevel;
use crate::core::winutil::to_wide;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfig2W, QueryServiceConfigW,
    QueryServiceStatus, SC_ENUM_PROCESS_INFO, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE,
    SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION, SERVICE_DEMAND_START, SERVICE_DESCRIPTIONW,
    SERVICE_DISABLED, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_STATE_ALL, SERVICE_STATUS, SERVICE_STOPPED, SERVICE_WIN32,
};

/// Queries whether a Windows service is currently running (`Some(true)`), stopped (`Some(false)`),
/// or in transition / inaccessible (`None`).
pub fn query_service_running(name: &str) -> Option<bool> {
    let name_w = to_wide(name);
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
        let svc = OpenServiceW(scm, PCWSTR(name_w.as_ptr()), SERVICE_QUERY_STATUS).ok();
        let res = svc.and_then(|h| {
            let mut status = SERVICE_STATUS::default();
            let ok = QueryServiceStatus(h, &mut status).is_ok();
            let _ = CloseServiceHandle(h);
            if !ok {
                return None;
            }
            match status.dwCurrentState {
                SERVICE_RUNNING => Some(true),
                SERVICE_STOPPED => Some(false),
                _ => None,
            }
        });
        let _ = CloseServiceHandle(scm);
        res
    }
}

/// Polls a service until it reaches `SERVICE_STOPPED` or `timeout_ms` elapses.
pub fn wait_for_service_stopped(name: &str, timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        if query_service_running(name) == Some(false) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ServiceInfo {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub start_type: String,
    pub binary_path: String,
    pub description: String,
    pub safety: SafetyLevel,
    pub safety_note: String,
    pub is_windows: bool,
    pub is_running: bool,
}

/// Lists all Win32 services with their running state, start type and binary path.
pub fn list_services() -> Vec<ServiceInfo> {
    let mut out = Vec::new();
    let sys_root = std::env::var("SystemRoot")
        .unwrap_or_else(|_| "C:\\Windows".into())
        .to_ascii_lowercase();

    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else {
            return out;
        };

        let mut bytes_needed = 0u32;
        let mut services_returned = 0u32;
        let mut resume_handle = 0u32;

        let _ = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            None,
        );

        if bytes_needed == 0 {
            let _ = CloseServiceHandle(scm);
            return out;
        }

        let mut buffer = vec![0u8; bytes_needed as usize];
        let ok = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            Some(&mut buffer),
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            None,
        )
        .is_ok();

        if ok {
            let slice = std::slice::from_raw_parts(
                buffer.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                services_returned as usize,
            );
            for svc in slice {
                let name = pwstr_to_string(svc.lpServiceName);
                let display_name = pwstr_to_string(svc.lpDisplayName);
                let raw_state = svc.ServiceStatusProcess.dwCurrentState;
                let is_running = raw_state == SERVICE_RUNNING;
                let state = match raw_state {
                    SERVICE_RUNNING => "En ejecución",
                    SERVICE_STOPPED => "Detenido",
                    _ => "En transición",
                }
                .to_string();

                let (start_type, binary_path, raw_desc) = query_config(scm, svc.lpServiceName);
                let lower = binary_path.to_ascii_lowercase();
                let is_windows = lower.contains(&sys_root)
                    || lower.contains("%systemroot%")
                    || lower.contains("\\system32\\");
                let (safety, safety_note, fallback_desc) =
                    classify_service_safety(&name, &display_name, is_windows);
                let description = if !raw_desc.trim().is_empty() {
                    raw_desc
                } else {
                    fallback_desc.to_string()
                };

                out.push(ServiceInfo {
                    name,
                    display_name,
                    state,
                    start_type,
                    binary_path,
                    description,
                    safety,
                    safety_note: safety_note.to_string(),
                    is_windows,
                    is_running,
                });
            }
        }

        let _ = CloseServiceHandle(scm);
    }

    out.sort_by_key(|a| a.display_name.to_lowercase());
    out
}

unsafe fn query_config(
    scm: windows::Win32::System::Services::SC_HANDLE,
    name: PWSTR,
) -> (String, String, String) {
    unsafe {
        let Ok(handle) = OpenServiceW(scm, name, SERVICE_QUERY_CONFIG) else {
            return ("Desconocido".into(), String::new(), String::new());
        };
        let mut needed = 0u32;
        let _ = QueryServiceConfigW(handle, None, 0, &mut needed);
        let (start, path) = if needed > 0 {
            let mut buf = vec![0u8; needed as usize];
            if QueryServiceConfigW(
                handle,
                Some(buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW),
                needed,
                &mut needed,
            )
            .is_ok()
            {
                let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                let s = match cfg.dwStartType {
                    SERVICE_AUTO_START => "Automático",
                    SERVICE_DEMAND_START => "Manual",
                    SERVICE_DISABLED => "Deshabilitado",
                    _ => "Otro",
                }
                .to_string();
                let p = pwstr_to_string(cfg.lpBinaryPathName);
                (s, p)
            } else {
                ("Desconocido".into(), String::new())
            }
        } else {
            ("Desconocido".into(), String::new())
        };

        let mut desc_needed = 0u32;
        let _ = QueryServiceConfig2W(handle, SERVICE_CONFIG_DESCRIPTION, None, &mut desc_needed);
        let desc = if desc_needed > 0 {
            let mut dbuf = vec![0u8; desc_needed as usize];
            if QueryServiceConfig2W(
                handle,
                SERVICE_CONFIG_DESCRIPTION,
                Some(&mut dbuf),
                &mut desc_needed,
            )
            .is_ok()
            {
                let d = &*(dbuf.as_ptr() as *const SERVICE_DESCRIPTIONW);
                pwstr_to_string(d.lpDescription)
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        let _ = CloseServiceHandle(handle);
        (start, path, desc)
    }
}

/// Classifies how safe it is to disable a Windows service and provides a Spanish explanation.
pub fn classify_service_safety(
    name: &str,
    _display_name: &str,
    is_windows: bool,
) -> (SafetyLevel, &'static str, &'static str) {
    match name.to_ascii_lowercase().as_str() {
        "rpcss" | "dcomlaunch" | "lsm" | "samss" | "plugplay" | "power" | "profsvc"
        | "gpsvc" | "eventlog" | "cryptsvc" | "winmgmt" | "bfe" | "mpssvc" => (
            SafetyLevel::Critical,
            "NO deshabilitar: servicio esencial para que Windows arranque y funcione correctamente.",
            "Servicio base del sistema operativo Windows.",
        ),
        "windefend" | "wscsvc" | "securityhealthservice" | "sense" => (
            SafetyLevel::Critical,
            "NO deshabilitar: protege tu equipo frente a malware y amenazas.",
            "Servicio de seguridad y protección de Windows Defender.",
        ),
        "audiosrv" | "audioendpointbuilder" => (
            SafetyLevel::Critical,
            "Si lo deshabilitas te quedarás sin sonido en el PC.",
            "Gestiona el audio y los dispositivos de salida/entrada de sonido.",
        ),
        "dhcp" | "dnscache" | "netman" | "nsi" | "wlansvc" | "lanmanworkstation" => (
            SafetyLevel::Critical,
            "Si lo deshabilitas perderás la conexión a Internet o a la red local.",
            "Servicio esencial de red y conectividad de Windows.",
        ),
        "wuauserv" | "bits" | "trustedinstaller" => (
            SafetyLevel::Caution,
            "Precaución: deshabilitarlo impide recibir actualizaciones y parches de seguridad de Windows.",
            "Gestiona la descarga e instalación de actualizaciones de Windows.",
        ),
        "themes" => (
            SafetyLevel::Caution,
            "Deshabilitarlo vuelve la interfaz de Windows al aspecto clásico antiguo.",
            "Controla los temas visuales y el estilo moderno de Windows.",
        ),
        "spooler" => (
            SafetyLevel::Safe,
            "Seguro deshabilitarlo si NO usas impresora ni imprimes a PDF.",
            "Cola de impresión de Windows.",
        ),
        "diagtrack" | "dmwappushservice" => (
            SafetyLevel::Safe,
            "Seguro deshabilitarlo si quieres reducir telemetría y diagnóstico enviado a Microsoft.",
            "Servicio de telemetría y experiencias conectadas de Microsoft.",
        ),
        "fax" => (
            SafetyLevel::Safe,
            "Seguro deshabilitarlo: casi nadie usa fax hoy en día.",
            "Permite enviar y recibir faxes.",
        ),
        "mapsbroker" | "retaildemo" => (
            SafetyLevel::Safe,
            "Seguro deshabilitarlo si no usas Mapas descargados ni el modo demostración.",
            "Servicio secundario opcional de Windows.",
        ),
        "xboxgipsvc" | "xblauthmanager" | "xblgamesave" | "xboxnetapisvc" => (
            SafetyLevel::Safe,
            "Seguro deshabilitarlo si no juegas con Xbox / Game Pass en PC.",
            "Servicios de integración con Xbox Live y Game Pass.",
        ),
        "sysmain" | "wsearch" => (
            SafetyLevel::Caution,
            "Deshabilitarlo puede reducir uso de disco en HDD, pero hace más lentas las búsquedas o aperturas de apps.",
            "Indexación de búsqueda o precarga inteligente de aplicaciones (Superfetch).",
        ),
        "bthserv" => (
            SafetyLevel::Caution,
            "Solo seguro si NO usas dispositivos Bluetooth.",
            "Gestiona la conexión con dispositivos Bluetooth.",
        ),
        "termservice" => (
            SafetyLevel::Caution,
            "Deshabilitarlo bloquea el acceso por Escritorio remoto (RDP).",
            "Servicio de Escritorio remoto de Windows.",
        ),
        _ if !is_windows => (
            SafetyLevel::Caution,
            "Servicio de una aplicación de terceros: deshabilitarlo puede hacer que ese programa deje de funcionar.",
            "Servicio instalado por un programa externo (no forma parte del núcleo de Windows).",
        ),
        _ => (
            SafetyLevel::Caution,
            "Servicio de Windows: revisa su descripción antes de detenerlo o deshabilitarlo.",
            "Windows no proporciona una descripción detallada para este servicio.",
        ),
    }
}

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.0.is_null() {
        return String::new();
    }
    unsafe { p.to_string().unwrap_or_default() }
}
