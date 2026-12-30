//! Wiring for the Settings page.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::elevation;
use crate::core::integration::{
    is_autostart_enabled, is_installed_exe, is_taskmgr_replaced, set_autostart,
};
use crate::core::sampler::SharedSampler;
use crate::core::settings::{Settings, ThemeMode};
use crate::core::updater::{
    UpdateInfo, check_for_update, download_and_install, has_previous_version,
    is_externally_managed, rollback_to_previous,
};
use crate::{AppWindow, SettingsState, Theme};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static PENDING_UPDATE: RefCell<Option<UpdateInfo>> = const { RefCell::new(None) };
}

pub fn wire(ui: &AppWindow, settings: &Settings, sampler: Rc<SharedSampler>) {
    let st = ui.global::<SettingsState>();
    st.set_theme_index(match settings.theme {
        ThemeMode::System => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Light => 2,
    });
    st.set_refresh_index(match settings.refresh_ms {
        500 => 0,
        2000 => 2,
        _ => 1,
    });
    st.set_restore_point_before_changes(settings.restore_point_before_changes);
    st.set_replace_taskmgr(is_taskmgr_replaced());
    st.set_start_with_windows(is_autostart_enabled());
    st.set_background_tracking(settings.background_tracking);
    st.set_alerts_enabled(settings.alerts_enabled);
    crate::app::performance::set_alerts_enabled(settings.alerts_enabled);
    st.set_advanced_mode(settings.advanced_mode);
    st.set_can_replace_taskmgr(is_installed_exe());
    st.set_version(env!("CARGO_PKG_VERSION").into());
    st.set_check_updates_on_start(settings.check_updates_on_start);
    let managed = is_externally_managed();
    st.set_externally_managed(managed);
    st.set_has_previous_version(has_previous_version());
    if managed {
        st.set_update_status(
            "Actualización automática desactivada (compilación de desarrollo o Winget/Scoop/Store)."
                .into(),
        );
    }

    let weak = ui.as_weak();
    st.on_theme_changed(move |idx| {
        let mut s = Settings::load();
        s.theme = match idx {
            1 => ThemeMode::Dark,
            2 => ThemeMode::Light,
            _ => ThemeMode::System,
        };
        let _ = s.save();
        if let Some(ui) = weak.upgrade() {
            ui.global::<Theme>().set_scheme_override(idx);
            ui.global::<SettingsState>().set_theme_index(idx);
            let dark = ui.global::<Theme>().get_is_dark();
            crate::apply_dwm_dark_titlebar(&ui, dark);
        }
    });

    let weak = ui.as_weak();
    let sampler_freq = Rc::clone(&sampler);
    st.on_refresh_changed(move |idx| {
        let mut s = Settings::load();
        s.refresh_ms = match idx {
            0 => 500,
            2 => 2000,
            _ => 1000,
        };
        let _ = s.save();
        sampler_freq.set_interval_ms(s.refresh_ms);
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>().set_refresh_index(idx);
            crate::app::show_toast(&ui, "success", "Frecuencia aplicada");
        }
    });

    let weak = ui.as_weak();
    st.on_toggle_restore_point(move |val| {
        let mut s = Settings::load();
        s.restore_point_before_changes = val;
        let _ = s.save();
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>()
                .set_restore_point_before_changes(val);
        }
    });

    let weak = ui.as_weak();
    st.on_toggle_start_with_windows(move |val| {
        if let Some(ui) = weak.upgrade() {
            match set_autostart(val) {
                Ok(()) => {
                    ui.global::<SettingsState>().set_start_with_windows(val);
                    crate::app::show_toast(
                        &ui,
                        "success",
                        if val {
                            "Inicio con Windows activado"
                        } else {
                            "Inicio con Windows desactivado"
                        },
                    );
                }
                Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
            }
        }
    });

    let weak = ui.as_weak();
    st.on_toggle_advanced_mode(move |val| {
        let mut s = Settings::load();
        s.advanced_mode = val;
        let _ = s.save();
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>().set_advanced_mode(val);
            crate::app::tweaks::refresh_privacy(&ui);
            crate::app::tweaks::refresh_optimize(&ui);
            crate::app::show_toast(
                &ui,
                if val { "warning" } else { "info" },
                if val {
                    "Modo avanzado activado: revisa los cambios antes de aplicarlos"
                } else {
                    "Modo simple activado"
                },
            );
        }
    });

    let weak = ui.as_weak();
    let sampler_bg = Rc::clone(&sampler);
    st.on_toggle_background_tracking(move |val| {
        let mut s = Settings::load();
        s.background_tracking = val;
        let _ = s.save();
        sampler_bg.set_background_tracking(val);
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>().set_background_tracking(val);
            crate::app::show_toast(
                &ui,
                "info",
                if val {
                    "Seguimiento en segundo plano activado"
                } else {
                    "Seguimiento en segundo plano desactivado"
                },
            );
        }
    });

    let weak = ui.as_weak();
    st.on_toggle_alerts(move |val| {
        let mut s = Settings::load();
        s.alerts_enabled = val;
        let _ = s.save();
        crate::app::performance::set_alerts_enabled(val);
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>().set_alerts_enabled(val);
            crate::app::show_toast(
                &ui,
                "info",
                if val {
                    "Alertas del sistema activadas (enfriamiento de 15 min)"
                } else {
                    "Alertas del sistema desactivadas"
                },
            );
        }
    });

    let weak = ui.as_weak();
    st.on_toggle_check_updates(move |val| {
        let mut s = Settings::load();
        s.check_updates_on_start = val;
        let _ = s.save();
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>().set_check_updates_on_start(val);
        }
    });

    st.on_open_releases(|| {
        let _ = std::process::Command::new("explorer.exe")
            .arg("https://github.com/PabloRS98/vigia/releases")
            .spawn();
    });

    st.on_open_support(|| {
        let _ = std::process::Command::new("explorer.exe")
            .arg("https://buymeacoffee.com/pablors")
            .spawn();
    });

    let weak = ui.as_weak();
    st.on_check_updates(move || {
        if let Some(ui) = weak.upgrade() {
            start_update_check(&ui, false);
        }
    });

    let weak = ui.as_weak();
    st.on_install_update(move || {
        if let Some(ui) = weak.upgrade() {
            install_pending_update(&ui);
        }
    });

    let weak = ui.as_weak();
    st.on_rollback_update(move || {
        let Some(ui) = weak.upgrade() else { return };
        crate::app::ask_confirm(
            &ui,
            "Volver a la versión anterior",
            "¿Quieres restaurar la versión anterior de Vigía y reiniciar? Tus ajustes no se perderán.",
            "Restaurar",
            false,
            |ui| match rollback_to_previous() {
                Ok(true) => {
                    let _ = slint::quit_event_loop();
                }
                Ok(false) => {}
                Err(e) => crate::app::show_toast(ui, "warning", &e.to_string()),
            },
        );
    });

    let weak = ui.as_weak();
    st.on_toggle_replace_taskmgr(move |val| {
        let Some(ui) = weak.upgrade() else { return };
        if !is_installed_exe() {
            crate::app::show_toast(
                &ui,
                "warning",
                "Instala Vigía primero con scripts/install.ps1",
            );
            return;
        }
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let req = AdminRequest {
            actions: vec![AdminAction::TaskMgrReplace { enable: val, exe }],
        };
        let weak_bg = ui.as_weak();
        elevation::run_elevated_async(req, move |res| {
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_bg.upgrade() else { return };
                match res {
                    Ok(resp) => {
                        let ok = resp.results.first().map(|r| r.ok).unwrap_or(false);
                        let msg = resp
                            .results
                            .first()
                            .map(|r| r.message.clone())
                            .unwrap_or_default();
                        if ok {
                            let mut s = Settings::load();
                            s.replace_taskmgr = val;
                            let _ = s.save();
                            ui.global::<SettingsState>().set_replace_taskmgr(val);
                            crate::app::show_toast(&ui, "success", &msg);
                        } else {
                            crate::app::show_toast(&ui, "error", &msg);
                        }
                    }
                    Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
                }
            });
        });
    });
}

fn install_pending_update(ui: &AppWindow) {
    let info = PENDING_UPDATE.with(|c| c.borrow().clone());
    let Some(info) = info else { return };

    let st = ui.global::<SettingsState>();
    st.set_updating(true);
    st.set_update_status(format!("Descargando Vigía v{}…", info.version).into());

    let weak_bg = ui.as_weak();
    std::thread::spawn(move || {
        let res = download_and_install(&info);
        let _ = slint::invoke_from_event_loop(move || match res {
            Ok(true) => {
                let _ = slint::quit_event_loop();
            }
            Ok(false) => {
                if let Some(ui) = weak_bg.upgrade() {
                    ui.global::<SettingsState>().set_updating(false);
                }
            }
            Err(e) => {
                if let Some(ui) = weak_bg.upgrade() {
                    let st = ui.global::<SettingsState>();
                    st.set_updating(false);
                    st.set_update_status(e.to_string().into());
                    crate::app::show_toast(&ui, "warning", &e.to_string());
                }
            }
        });
    });
}

/// Runs a non-blocking GitHub Releases check.
/// When `silent` is true (startup check), asks the user with a confirmation dialog if an update exists.
pub fn start_update_check(ui: &AppWindow, silent: bool) {
    let st = ui.global::<SettingsState>();
    if !silent {
        st.set_checking_updates(true);
        st.set_update_status("Buscando actualizaciones en GitHub…".into());
    }
    let current = env!("CARGO_PKG_VERSION").to_string();
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let res = check_for_update(&current);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else { return };
            let st = ui.global::<SettingsState>();
            st.set_checking_updates(false);
            match res {
                Ok(Some(info)) => {
                    let tag = info.tag.clone();
                    let msg = format!("Nueva versión disponible: {tag}");
                    let managed = is_externally_managed();
                    PENDING_UPDATE.with(|c| *c.borrow_mut() = Some(info));
                    st.set_externally_managed(managed);
                    st.set_update_available(!managed);
                    st.set_update_status(
                        if managed {
                            format!("{msg} (actualízala desde Winget/Scoop/Store o GitHub).")
                        } else {
                            msg.clone()
                        }
                        .into(),
                    );
                    if silent && !managed {
                        crate::app::ask_confirm(
                            &ui,
                            "Nueva versión disponible",
                            &format!(
                                "Hay una nueva versión de Vigía ({tag}). Tus ajustes se conservarán y si la nueva no abre se restaurará la anterior. ¿Quieres actualizar ahora?"
                            ),
                            "Actualizar ahora",
                            false,
                            install_pending_update,
                        );
                    } else {
                        crate::app::show_toast(&ui, "info", &msg);
                    }
                }
                Ok(None) => {
                    st.set_update_available(false);
                    if !silent {
                        st.set_update_status(format!("Vigía está actualizado (v{current}).").into());
                        crate::app::show_toast(&ui, "success", "Ya tienes la última versión");
                    }
                }
                Err(e) => {
                    if !silent {
                        st.set_update_status(format!("No se pudo comprobar: {e}").into());
                        crate::app::show_toast(&ui, "warning", &e.to_string());
                    }
                }
            }
        });
    });
}
