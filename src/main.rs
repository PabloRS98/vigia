#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;

use core::elevation;
use core::sampler::SharedSampler;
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
    core::logging::install_panic_hook();
    core::logging::log_line("INFO", &format!("Vigía v{} started", env!("CARGO_PKG_VERSION")));

    let args: Vec<String> = std::env::args().skip(1).collect();

    // Elevated helper mode: execute JSON task file and exit without UI.
    if let Some(pos) = args.iter().position(|a| a == "--admin-task") {
        if let Some(path) = args.get(pos + 1)
            && let Err(e) = core::admin_task::run_from_file(&PathBuf::from(path))
        {
            core::logging::log_line("ERROR", &format!("--admin-task failed ({path}): {e}"));
        }
        return;
    }

    // Anti-Drift mode: silently reapply saved HKCU privacy profile after Windows Update Event 19.
    if args.iter().any(|a| a == "--reapply-privacy") {
        let _ = core::antidrift::import_privacy_profile_hkcu();
        return;
    }

    // Read-only local MCP server over stdio (`vigia.exe --mcp-stdio`).
    if args.iter().any(|a| a == "--mcp-stdio") {
        core::mcp::serve_stdio();
        return;
    }

    // Headless CLI JSON mode (e.g. `vigia.exe --cli-json status` or `clean --dry-run`).
    if let Some(pos) = args.iter().position(|a| a == "--cli-json") {
        let subcmd = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("status");
        let dry_run = args.iter().any(|a| a == "--dry-run");
        match core::cli::run_cli_json(subcmd, dry_run) {
            Ok(json) => {
                println!("{json}");
                return;
            }
            Err(e) => {
                eprintln!("{{\"error\": {:?}}}", e);
                std::process::exit(1);
            }
        }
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
    let theme_override = args
        .iter()
        .position(|a| a == "--theme")
        .and_then(|pos| args.get(pos + 1))
        .and_then(|t| match t.as_str() {
            "dark" => Some(ThemeMode::Dark),
            "light" => Some(ThemeMode::Light),
            _ => None,
        });

    // Independent rollback watchdog executed by the previous (known-good) binary.
    if let Some(pos) = args.iter().position(|a| a == "--watch-update") {
        if let (Some(pid_str), Some(target)) = (args.get(pos + 1), args.get(pos + 2))
            && let Ok(new_pid) = pid_str.parse::<u32>()
        {
            let _ = core::updater::watch_update(new_pid, &PathBuf::from(target), 30, true);
        }
        return;
    }

    let confirm_update = args.iter().any(|a| a == "--confirm-update");
    let rollback_notice = args.iter().any(|a| a == "--rollback-notice");

    // Clean up any leftover executable only after a previous update confirmed healthy startup.
    if !core::updater::has_pending_update() {
        core::updater::cleanup_old_exe();
    }

    // If restarted by the auto-updater or "relaunch as admin", wait until the previous PID actually exits.
    if let Some(pos) = args.iter().position(|a| a == "--wait-pid")
        && let Some(pid_str) = args.get(pos + 1)
        && let Ok(pid) = pid_str.parse::<u32>()
    {
        wait_for_pid_exit(pid, 5000);
    }

    // Single-instance check (skip when taking automated snapshots).
    if snapshot_path.is_none() && !acquire_single_instance() {
        activate_existing_window();
        return;
    }

    let settings = Settings::load();
    let ui = AppWindow::new().expect("No se pudo crear la ventana principal");

    // Apply initial theme preference.
    let active_theme = theme_override.unwrap_or_else(|| settings.theme.clone());
    apply_theme(&ui, &active_theme);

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
    let initial_nav_page = initial_page.unwrap_or_else(|| settings.start_page.clone());
    let sampler = std::rc::Rc::new(SharedSampler::start(
        settings.refresh_ms,
        &initial_nav_page,
        settings.background_tracking,
    ));

    {
        let nav = ui.global::<Nav>();
        set_nav_page(&nav, &initial_nav_page);

        let weak = ui.as_weak();
        let sampler_nav = std::rc::Rc::clone(&sampler);
        nav.on_navigate(move |page| {
            if let Some(ui) = weak.upgrade() {
                set_nav_page(&ui.global::<Nav>(), page.as_str());
                sampler_nav.set_active_page(page.as_str());
                match page.as_str() {
                    "home" => app::home::refresh_summary(&ui),
                    "processes" => app::processes::mark_dirty(),
                    "startup" => app::startup::refresh(&ui),
                    "services" => app::services::refresh(&ui),
                    "privacy" => app::tweaks::refresh_privacy(&ui),
                    "optimize" => app::tweaks::refresh_optimize(&ui),
                    "customize" => app::tweaks::refresh_customize(&ui),
                    "history" => app::tweaks::refresh_history(&ui),
                    "apps" => app::apps::refresh(&ui),
                    _ => {}
                }
            }
        });

        let weak = ui.as_weak();
        nav.on_search_changed(move |_q| {
            if let Some(ui) = weak.upgrade() {
                let page = ui.global::<Nav>().get_current_page().to_string();
                match page.as_str() {
                    "processes" => app::processes::mark_dirty(),
                    "startup" => app::startup::refresh(&ui),
                    "services" => app::services::apply_filter(&ui),
                    "apps" => app::apps::push_rows(&ui),
                    "privacy" => app::tweaks::refresh_privacy(&ui),
                    _ => {}
                }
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

    // Confirm dialog wiring.
    app::wire_confirm(&ui);

    // Wire page handlers.
    app::home::wire(&ui);
    app::processes::wire(&ui);
    app::performance::wire(&ui);
    app::startup::wire(&ui);
    app::services::wire(&ui);
    app::cleaner::wire(&ui);
    app::tweaks::wire(&ui);
    app::apps::wire(&ui);
    app::settings::wire(&ui, &settings, std::rc::Rc::clone(&sampler));

    // Silent background update check on startup (skip during automated snapshots).
    if snapshot_path.is_none() && settings.check_updates_on_start {
        app::settings::start_update_check(&ui, true);
    }

    // Confirm healthy startup to the independent rollback watchdog only after the window is alive.
    if confirm_update {
        slint::Timer::single_shot(std::time::Duration::from_secs(2), || {
            core::updater::mark_update_confirmed();
        });
    }

    // Inform the user if the previous update failed to open and was rolled back automatically.
    if rollback_notice {
        let weak_rb = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
            if let Some(ui) = weak_rb.upgrade() {
                app::show_toast(
                    &ui,
                    "warning",
                    "La nueva versión no pudo abrirse; se restauró la versión anterior.",
                );
            }
        });
    }

    // Populate initial page if navigating directly.
    match ui.global::<Nav>().get_current_page().as_str() {
        "home" => app::home::refresh_summary(&ui),
        "startup" => app::startup::refresh(&ui),
        "services" => app::services::refresh(&ui),
        "privacy" => app::tweaks::refresh_privacy(&ui),
        "optimize" => app::tweaks::refresh_optimize(&ui),
        "customize" => app::tweaks::refresh_customize(&ui),
        "history" => app::tweaks::refresh_history(&ui),
        "apps" => app::apps::refresh(&ui),
        _ => {}
    }

    // Optional floating always-on-top Mini-Monitor window (Capa 1, zero DLL injection).
    let mini_mon = std::rc::Rc::new(std::cell::RefCell::new(None::<MiniMonitorWindow>));
    {
        let weak_ui = ui.as_weak();
        let mini_ref = std::rc::Rc::clone(&mini_mon);
        ui.global::<CustomizeState>().on_toggle_mini_monitor(move || {
            let mut slot = mini_ref.borrow_mut();
            if let Some(win) = slot.take() {
                let _ = win.hide();
                if let Some(ui) = weak_ui.upgrade() {
                    ui.global::<CustomizeState>().set_mini_monitor_open(false);
                }
            } else if let Ok(win) = MiniMonitorWindow::new() {
                let weak_ui_close = weak_ui.clone();
                let mini_close = std::rc::Rc::clone(&mini_ref);
                win.on_close_requested(move || {
                    if let Some(w) = mini_close.borrow_mut().take() {
                        let _ = w.hide();
                    }
                    if let Some(ui) = weak_ui_close.upgrade() {
                        ui.global::<CustomizeState>().set_mini_monitor_open(false);
                    }
                });
                let _ = win.show();
                *slot = Some(win);
                if let Some(ui) = weak_ui.upgrade() {
                    ui.global::<CustomizeState>().set_mini_monitor_open(true);
                }
            }
        });
    }

    // Refresh visible pages on a timer (skips all UI work when window is minimized).
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    let sampler_tick = std::rc::Rc::clone(&sampler);
    let mini_tick = std::rc::Rc::clone(&mini_mon);
    let was_minimized = std::rc::Rc::new(std::cell::Cell::new(false));
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(settings.refresh_ms.clamp(250, 5000)),
        move || {
            if let Some(ui) = weak.upgrade() {
                let mini_open = mini_tick.borrow().is_some();
                let minimized = is_window_minimized(&ui);
                sampler_tick.set_window_visible(!minimized || mini_open);
                let prev_min = was_minimized.replace(minimized);
                if prev_min && !minimized {
                    // Window returned from tray/minimized (including via second-instance ShowWindow):
                    // wake Slint's renderer so it never gets stuck on a blank/white surface.
                    let _ = ui.show();
                    ui.window().request_redraw();
                    let weak_rd = ui.as_weak();
                    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
                        if let Some(ui) = weak_rd.upgrade() {
                            ui.window().request_redraw();
                        }
                    });
                }
                let snap = sampler_tick.snapshot();
                if let Some(win) = mini_tick.borrow().as_ref() {
                    win.set_cpu_text(format!("{:.0} %", snap.cpu_global).into());
                    win.set_ram_text(format!("{:.0} %", snap.mem_percent).into());
                    let disk_pct = snap
                        .disks
                        .iter()
                        .find(|d| d.mount.to_ascii_uppercase().starts_with('C'))
                        .or_else(|| snap.disks.first())
                        .map(|d| {
                            if d.total_bytes > 0 {
                                d.total_bytes.saturating_sub(d.available_bytes) as f32
                                    / d.total_bytes as f32
                                    * 100.0
                            } else {
                                0.0
                            }
                        })
                        .unwrap_or(0.0);
                    win.set_disk_text(format!("{disk_pct:.0} %").into());
                }
                if minimized {
                    return;
                }
                app::home::update_metrics(&ui, &snap);
                app::processes::update(&ui, &snap);
                app::performance::update(&ui, &snap);
                app::cleaner::update_drives(&ui, &snap);
            }
        },
    );

    // Smooth 33ms animation timer (no work when minimized, off-page, or settled).
    let anim_timer = slint::Timer::default();
    let weak = ui.as_weak();
    anim_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(33),
        move || {
            if let Some(ui) = weak.upgrade() {
                if is_window_minimized(&ui) {
                    return;
                }
                let page = ui.global::<Nav>().get_current_page();
                if page == "home" {
                    app::home::tick_animation(&ui);
                } else if page == "performance" {
                    app::performance::tick_animation(&ui);
                }
            }
        },
    );

    // Enable dark title bar on Windows 11 when using dark theme.
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(80), move || {
        if let Some(ui) = weak.upgrade() {
            let dark = ui.global::<Theme>().get_is_dark();
            apply_dwm_dark_titlebar(&ui, dark);
        }
    });

    #[cfg(feature = "snapshot")]
    let is_snapshot = snapshot_path.is_some();
    #[cfg(not(feature = "snapshot"))]
    let is_snapshot = false;

    #[cfg(feature = "snapshot")]
    let _snap_timer = if let Some(out_path) = snapshot_path {
        let weak = ui.as_weak();
        let sampler_snap = std::rc::Rc::clone(&sampler);
        let started = std::time::Instant::now();
        let ready_at = std::rc::Rc::new(std::cell::Cell::new(None::<std::time::Instant>));
        let poll_timer = slint::Timer::default();
        poll_timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(200),
            move || {
                let snap = sampler_snap.snapshot();
                let elapsed = started.elapsed();
                if ready_at.get().is_none() && (!snap.processes.is_empty() || elapsed.as_secs() >= 8) {
                    ready_at.set(Some(std::time::Instant::now()));
                }
                let should_capture = match ready_at.get() {
                    Some(t) => t.elapsed().as_millis() >= 1200,
                    None => elapsed.as_secs() >= 9,
                };
                if should_capture {
                    if let Some(ui) = weak.upgrade() {
                        app::home::update_metrics(&ui, &snap);
                        app::processes::update(&ui, &snap);
                        app::performance::update(&ui, &snap);
                        app::cleaner::update_drives(&ui, &snap);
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
                }
            },
        );
        Some(poll_timer)
    } else {
        None
    };

    // Native system tray icon (skip during automated snapshots).
    let _tray = if !is_snapshot {
        if let Ok(tray) = VigiaTray::new() {
            let weak_show = ui.as_weak();
            let sampler_show = std::rc::Rc::clone(&sampler);
            tray.on_show_app(move || {
                if let Some(ui) = weak_show.upgrade() {
                    let _ = ui.show();
                    restore_window(&ui);
                    sampler_show.set_window_visible(true);
                }
            });

            let weak_hide = ui.as_weak();
            let sampler_hide = std::rc::Rc::clone(&sampler);
            tray.on_hide_app(move || {
                if let Some(ui) = weak_hide.upgrade() {
                    let _ = ui.hide();
                    sampler_hide.set_window_visible(false);
                }
            });

            tray.on_quit_app(|| {
                let _ = slint::quit_event_loop();
            });

            let _ = tray.show();
            Some(tray)
        } else {
            None
        }
    } else {
        None
    };

    ui.run().expect("Error en el bucle de eventos");
    sampler.shutdown();
    core::logging::log_line("INFO", "Vigía exited cleanly");
}

fn restore_window(ui: &AppWindow) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;
    if let Ok(handle) = ui.window().window_handle().window_handle()
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        let hwnd = HWND(win32.hwnd.get() as *mut _);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    ui.window().request_redraw();
    let weak_rd = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
        if let Some(ui) = weak_rd.upgrade() {
            ui.window().request_redraw();
        }
    });
}

fn is_window_minimized(ui: &AppWindow) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
    if let Ok(handle) = ui.window().window_handle().window_handle()
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        let hwnd = HWND(win32.hwnd.get() as *mut _);
        return unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() };
    }
    false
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
        "customize" => ("Personalización", false),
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
    if let Ok(handle) = ui.window().window_handle().window_handle()
        && let RawWindowHandle::Win32(win32) = handle.as_raw() {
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

fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, timeout_ms);
            let _ = CloseHandle(handle);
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
    use windows::Win32::Graphics::Gdi::{
        RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, w!("Vigía")) {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME | RDW_UPDATENOW,
            );
        }
    }
}
