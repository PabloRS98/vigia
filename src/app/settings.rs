//! Wiring for the Settings page.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::elevation;
use crate::core::integration::{is_autostart_enabled, is_installed_exe, set_autostart};
use crate::core::settings::{Settings, ThemeMode};
use crate::{AppWindow, SettingsState, Theme};
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, settings: &Settings) {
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
    st.set_replace_taskmgr(settings.replace_taskmgr);
    st.set_start_with_windows(is_autostart_enabled());
    st.set_can_replace_taskmgr(is_installed_exe());
    st.set_version(env!("CARGO_PKG_VERSION").into());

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
        }
    });

    let weak = ui.as_weak();
    st.on_refresh_changed(move |idx| {
        let mut s = Settings::load();
        s.refresh_ms = match idx {
            0 => 500,
            2 => 2000,
            _ => 1000,
        };
        let _ = s.save();
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsState>().set_refresh_index(idx);
            crate::app::show_toast(
                &ui,
                "info",
                "Frecuencia guardada (se aplicará completamente al reiniciar)",
            );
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
        match elevation::run_elevated(&req) {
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
}
