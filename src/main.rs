#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;

use core::elevation;
use core::settings::{Settings, ThemeMode};
use slint::ComponentHandle;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow};
use windows::core::w;

slint::include_modules!();

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Elevated helper mode: execute JSON task file and exit without UI.
    if let Some(pos) = args.iter().position(|a| a == "--admin-task") {
        if let Some(path) = args.get(pos + 1) {
            let _ = core::admin_task::run_from_file(&PathBuf::from(path));
        }
        return;
    }

    // Optional snapshot mode (compiled only with --features snapshot).
    let snapshot_path = args
        .iter()
        .position(|a| a == "--snapshot")
        .and_then(|pos| args.get(pos + 1))
        .map(PathBuf::from);
    let initial_page = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|pos| args.get(pos + 1))
        .cloned();

    // Single-instance check (skip when taking automated snapshots).
    if snapshot_path.is_none() && !acquire_single_instance() {
        activate_existing_window();
        return;
    }

    let settings = Settings::load();
    let ui = AppWindow::new().expect("No se pudo crear la ventana principal");

    // Apply initial theme preference.
    apply_theme(&ui, &settings.theme);

    // Populate admin info.
    {
        let admin = ui.global::<AdminInfo>();
        admin.set_is_admin(elevation::is_elevated());
        admin.on_relaunch_as_admin(|| {
            if elevation::relaunch_as_admin().is_ok() {
                let _ = slint::quit_event_loop();
            }
        });
    }

    // Navigation wiring.
    {
        let nav = ui.global::<Nav>();
        let page = initial_page.unwrap_or_else(|| settings.start_page.clone());
        set_nav_page(&nav, &page);

        let weak = ui.as_weak();
        nav.on_navigate(move |page| {
            if let Some(ui) = weak.upgrade() {
                set_nav_page(&ui.global::<Nav>(), page.as_str());
            }
        });
    }

    // Toast dismiss wiring.
    {
        let toast = ui.global::<Toast>();
        let weak = ui.as_weak();
        toast.on_dismiss(move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Toast>().set_visible(false);
            }
        });
    }

    // Confirm dialog cancel wiring.
    {
        let confirm = ui.global::<Confirm>();
        let weak = ui.as_weak();
        confirm.on_cancelled(move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Confirm>().set_open(false);
            }
        });
    }

    // Enable dark title bar on Windows 11 when using dark theme.
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(80), move || {
        if let Some(ui) = weak.upgrade() {
            let dark = ui.global::<Theme>().get_is_dark();
            apply_dwm_dark_titlebar(&ui, dark);
        }
    });

    #[cfg(feature = "snapshot")]
    if let Some(out_path) = snapshot_path {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(1200), move || {
            if let Some(ui) = weak.upgrade() {
                if let Ok(img) = ui.window().take_snapshot() {
                    let _ = std::fs::create_dir_all(
                        out_path.parent().unwrap_or_else(|| std::path::Path::new(".")),
                    );
                    if let Some(buf) = image::RgbaImage::from_raw(
                        img.width(),
                        img.height(),
                        img.as_bytes().to_vec(),
                    ) {
                        let _ = buf.save(&out_path);
                    }
                }
            }
            let _ = slint::quit_event_loop();
        });
    }

    ui.run().expect("Error en el bucle de eventos");
}

fn set_nav_page(nav: &Nav<'_>, page: &str) {
    let (title, show_search) = match page {
        "home" => ("Inicio", false),
        "processes" => ("Procesos", true),
        "performance" => ("Rendimiento", false),
        "startup" => ("Arranque", true),
        "services" => ("Servicios", true),
        "cleaner" => ("Limpieza", false),
        "privacy" => ("Privacidad", true),
        "apps" => ("Aplicaciones", true),
        "optimize" => ("Optimización", false),
        "history" => ("Historial de cambios", false),
        "settings" => ("Ajustes", false),
        _ => ("Inicio", false),
    };
    nav.set_current_page(page.into());
    nav.set_page_title(title.into());
    nav.set_show_search(show_search);
}

fn apply_theme(ui: &AppWindow, mode: &ThemeMode) {
    let theme = ui.global::<Theme>();
    let v = match mode {
        ThemeMode::System => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Light => 2,
    };
    theme.set_scheme_override(v);
}

fn apply_dwm_dark_titlebar(ui: &AppWindow, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = ui.window().window_handle().window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            let hwnd = HWND(win32.hwnd.get() as *mut _);
            let value: i32 = if dark { 1 } else { 0 };
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &value as *const _ as *const _,
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }
    }
}

fn acquire_single_instance() -> bool {
    unsafe {
        let _ = CreateMutexW(None, false, w!("Local\\Vigia.SingleInstance"));
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn activate_existing_window() {
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, w!("Vigía")) {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
