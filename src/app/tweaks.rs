//! Wiring for Privacy, Optimize and History pages.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::antidrift::{
    export_privacy_profile, import_privacy_profile_hkcu, install_antidrift_task,
};
use crate::core::backup::list_backups;
use crate::core::elevation;
use crate::core::settings::Settings;
use crate::core::tweaks::engine::{
    TweakStatus, apply_tweaks, evaluate_status, revert_backup, tweak_requires_admin,
};
use crate::core::tweaks::load_catalog;
use crate::{
    AppWindow, BackupRow, CustomizeState, HistoryState, OptimizeState, PrivacyState, TweakRow,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;

pub fn wire(ui: &AppWindow) {
    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_toggle_tweak(move |id, enable| {
        if let Some(ui) = weak.upgrade() {
            apply_single(&ui, id.as_str(), enable);
            refresh_privacy(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_apply_recommended(move || {
        if let Some(ui) = weak.upgrade() {
            apply_recommended_privacy(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_export_profile(move || {
        if let Some(ui) = weak.upgrade() {
            match export_privacy_profile() {
                Ok((p, n)) => crate::app::show_toast(
                    &ui,
                    "success",
                    &format!("Perfil exportado ({n} ajustes) en {}", p.display()),
                ),
                Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
            }
        }
    });

    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_import_profile(move || {
        if let Some(ui) = weak.upgrade() {
            match import_privacy_profile_hkcu() {
                Ok((ok, err)) => {
                    crate::app::show_toast(
                        &ui,
                        "success",
                        &format!("Perfil reaplicado: {ok} ok, {err} omitidos"),
                    );
                    refresh_privacy(&ui);
                }
                Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
            }
        }
    });

    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_toggle_antidrift(move || {
        if let Some(ui) = weak.upgrade() {
            match install_antidrift_task() {
                Ok(()) => crate::app::show_toast(
                    &ui,
                    "success",
                    "Tarea Anti-Drift activa (Windows Update Evento 19)",
                ),
                Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
            }
        }
    });

    let weak = ui.as_weak();
    ui.global::<CustomizeState>().on_toggle_tweak(move |id, enable| {
        if let Some(ui) = weak.upgrade() {
            apply_single(&ui, id.as_str(), enable);
            refresh_customize(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<CustomizeState>().on_restart_explorer(move || {
        let _ = crate::core::winutil::run_hidden("taskkill", &["/F", "/IM", "explorer.exe"]);
        let _ = std::process::Command::new("explorer.exe").spawn();
        if let Some(ui) = weak.upgrade() {
            crate::app::show_toast(&ui, "info", "Explorador de Windows reiniciado");
        }
    });

    let weak = ui.as_weak();
    ui.global::<OptimizeState>().on_toggle_tweak(move |id, enable| {
        if let Some(ui) = weak.upgrade() {
            apply_single(&ui, id.as_str(), enable);
            refresh_optimize(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<OptimizeState>().on_add_ultimate_power(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = crate::core::winutil::run_hidden(
                "powercfg",
                &["-duplicatescheme", "e9a42b02-d5df-448d-aa00-03f14749eb61"],
            );
            crate::app::show_toast(&ui, "success", "Plan de máximo rendimiento añadido");
        }
    });

    let weak = ui.as_weak();
    ui.global::<HistoryState>().on_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            refresh_history(&ui);
        }
    });

    ui.global::<HistoryState>().on_open_restore_ui(|| {
        let _ = std::process::Command::new("rstrui.exe").spawn();
    });

    let weak = ui.as_weak();
    ui.global::<HistoryState>().on_undo_backup(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(backup) = list_backups().into_iter().find(|b| b.id == id.as_str()) else {
            return;
        };
        let (admin_actions, ok, err) = revert_backup(&backup);
        let mut msg = format!("Copia restaurada (HKCU: {ok} ok, {err} err)");
        if !admin_actions.is_empty() {
            let req = AdminRequest {
                actions: admin_actions,
            };
            match elevation::run_elevated(&req) {
                Ok(_) => msg.push_str(" · HKLM restaurado"),
                Err(e) => msg.push_str(&format!(" · Admin: {e}")),
            }
        }
        crate::app::show_toast(&ui, "success", &msg);
        refresh_privacy(&ui);
        refresh_optimize(&ui);
        refresh_history(&ui);
    });
}

fn apply_single(ui: &AppWindow, id: &str, enable: bool) {
    let catalog = load_catalog();
    let Some(t) = catalog.iter().find(|x| x.id == id) else {
        return;
    };
    let (_backup, mut admin_actions, ok, err) = apply_tweaks(&[t], &t.title, enable);
    let mut msg = if enable {
        format!("Aplicado «{}»", t.title)
    } else {
        format!("Revertido «{}»", t.title)
    };
    if err > 0 {
        msg.push_str(&format!(" ({ok} ok, {err} omitidos)"));
    }
    if !admin_actions.is_empty() {
        if enable && Settings::load().restore_point_before_changes {
            admin_actions.insert(
                0,
                AdminAction::CreateRestorePoint {
                    description: "Vigía".into(),
                },
            );
        }
        let req = AdminRequest {
            actions: admin_actions,
        };
        match elevation::run_elevated(&req) {
            Ok(resp) => {
                if let Some(last) = resp.results.last() {
                    msg = last.message.clone();
                }
            }
            Err(e) => {
                crate::app::show_toast(ui, "warning", &e.to_string());
                return;
            }
        }
    }
    crate::app::show_toast(ui, "success", &msg);
}

pub fn apply_recommended_privacy(ui: &AppWindow) {
    let catalog = load_catalog();
    let targets: Vec<_> = catalog
        .iter()
        .filter(|t| t.category == "privacy" && t.recommended)
        .collect();
    if targets.is_empty() {
        return;
    }
    let (_backup, mut admin_actions, ok, err) =
        apply_tweaks(&targets, "Privacidad recomendada", true);
    let mut summary = format!("Ajustes de usuario: {ok} aplicados ({err} errores)");
    if !admin_actions.is_empty() {
        if Settings::load().restore_point_before_changes {
            admin_actions.insert(
                0,
                AdminAction::CreateRestorePoint {
                    description: "Vigía - Privacidad".into(),
                },
            );
        }
        let req = AdminRequest {
            actions: admin_actions,
        };
        match elevation::run_elevated(&req) {
            Ok(_) => summary.push_str(" · Ajustes de sistema aplicados"),
            Err(e) => summary.push_str(&format!(" · Admin: {e}")),
        }
    }
    crate::app::show_toast(ui, "success", &summary);
    refresh_privacy(ui);
}

pub fn refresh_privacy(ui: &AppWindow) {
    let advanced = Settings::load().advanced_mode;
    let query = ui
        .global::<crate::Nav>()
        .get_search_query()
        .to_string()
        .to_lowercase();
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    for t in catalog.iter().filter(|t| {
        t.category == "privacy"
            && (advanced || t.risk == "safe")
            && (query.is_empty()
                || t.title.to_lowercase().contains(&query)
                || t.description.to_lowercase().contains(&query))
    }) {
        let st = evaluate_status(t);
        if st == TweakStatus::Applied {
            applied += 1;
        }
        rows.push(TweakRow {
            id: t.id.clone().into(),
            group: t.group.clone().into(),
            title: t.title.clone().into(),
            description: t.description.clone().into(),
            risk: t.risk.clone().into(),
            recommended: t.recommended,
            needs_admin: tweak_requires_admin(t),
            requires: t.requires.clone().into(),
            applied: st == TweakStatus::Applied,
            status_text: st.label().into(),
        });
    }
    let st = ui.global::<PrivacyState>();
    st.set_applied_count(applied);
    st.set_total_count(rows.len() as i32);
    st.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

pub fn refresh_optimize(ui: &AppWindow) {
    let advanced = Settings::load().advanced_mode;
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    for t in catalog.iter().filter(|t| {
        (t.category == "performance" || t.category == "interface")
            && (advanced || t.risk == "safe")
    }) {
        let st = evaluate_status(t);
        if st == TweakStatus::Applied {
            applied += 1;
        }
        rows.push(TweakRow {
            id: t.id.clone().into(),
            group: t.group.clone().into(),
            title: t.title.clone().into(),
            description: t.description.clone().into(),
            risk: t.risk.clone().into(),
            recommended: t.recommended,
            needs_admin: tweak_requires_admin(t),
            requires: t.requires.clone().into(),
            applied: st == TweakStatus::Applied,
            status_text: st.label().into(),
        });
    }
    let st = ui.global::<OptimizeState>();
    st.set_applied_count(applied);
    st.set_total_count(rows.len() as i32);
    st.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

pub fn refresh_customize(ui: &AppWindow) {
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    for t in catalog.iter().filter(|t| t.category == "customize") {
        let st = evaluate_status(t);
        if st == TweakStatus::Applied {
            applied += 1;
        }
        rows.push(TweakRow {
            id: t.id.clone().into(),
            group: t.group.clone().into(),
            title: t.title.clone().into(),
            description: t.description.clone().into(),
            risk: t.risk.clone().into(),
            recommended: t.recommended,
            needs_admin: tweak_requires_admin(t),
            requires: t.requires.clone().into(),
            applied: st == TweakStatus::Applied,
            status_text: st.label().into(),
        });
    }
    let st = ui.global::<CustomizeState>();
    st.set_applied_count(applied);
    st.set_total_count(rows.len() as i32);
    st.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

pub fn refresh_history(ui: &AppWindow) {
    let rows: Vec<BackupRow> = list_backups()
        .into_iter()
        .map(|b| BackupRow {
            id: b.id.into(),
            created_at: b.created_at.into(),
            label: b.label.into(),
            changes_count: b.tweak_ids.len() as i32,
        })
        .collect();
    ui.global::<HistoryState>()
        .set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}
