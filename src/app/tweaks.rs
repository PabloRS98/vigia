//! Wiring for Privacy, Optimize and History pages.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::antidrift::{
    export_privacy_profile, import_privacy_profile_hkcu, install_antidrift_task,
};
use crate::core::backup::list_backups;
use crate::core::elevation;
use crate::core::settings::Settings;
use crate::core::tweaks::engine::{
    TweakStatus, apply_hkcu_ops, commit_hkcu_and_backup, evaluate_status, plan_tweaks,
    revert_backup, tweak_requires_admin,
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
    ui.global::<PrivacyState>().on_set_status_filter(move |f| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<PrivacyState>().set_status_filter(f);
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
    ui.global::<OptimizeState>().on_set_status_filter(move |f| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<OptimizeState>().set_status_filter(f);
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
        let label = backup.label.clone();
        crate::app::ask_confirm(
            &ui,
            "Restaurar copia de seguridad",
            &format!("¿Deseas restaurar los valores anteriores de «{label}»?"),
            "Restaurar",
            false,
            move |ui| {
                let (hkcu_ops, admin_actions) = revert_backup(&backup);
                if admin_actions.is_empty() {
                    let (ok, err) = apply_hkcu_ops(&hkcu_ops);
                    crate::app::show_toast(
                        ui,
                        "success",
                        &format!("Copia restaurada (HKCU: {ok} ok, {err} err)"),
                    );
                    refresh_privacy(ui);
                    refresh_optimize(ui);
                    refresh_customize(ui);
                    refresh_history(ui);
                } else {
                    let req = AdminRequest {
                        actions: admin_actions,
                    };
                    let weak_bg = ui.as_weak();
                    elevation::run_elevated_async(req, move |res| {
                        let _ = slint::invoke_from_event_loop(move || {
                            let Some(ui) = weak_bg.upgrade() else { return };
                            match res {
                                Ok(_) => {
                                    let (ok, err) = apply_hkcu_ops(&hkcu_ops);
                                    crate::app::show_toast(
                                        &ui,
                                        "success",
                                        &format!(
                                            "Copia restaurada (HKCU: {ok} ok, {err} err) · HKLM restaurado"
                                        ),
                                    );
                                    refresh_privacy(&ui);
                                    refresh_optimize(&ui);
                                    refresh_customize(&ui);
                                    refresh_history(&ui);
                                }
                                Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
                            }
                        });
                    });
                }
            },
        );
    });
}

fn apply_single(ui: &AppWindow, id: &str, enable: bool) {
    let catalog = load_catalog();
    let Some(t) = catalog.iter().find(|x| x.id == id) else {
        return;
    };
    let plan = plan_tweaks(&[t], &t.title, enable);
    let title = t.title.clone();
    if plan.admin_actions.is_empty() {
        let (_backup, ok, err) = commit_hkcu_and_backup(&plan);
        let mut msg = if enable {
            format!("Aplicado «{title}»")
        } else {
            format!("Revertido «{title}»")
        };
        if err > 0 {
            msg.push_str(&format!(" ({ok} ok, {err} omitidos)"));
        }
        crate::app::show_toast(ui, "success", &msg);
        return;
    }

    let mut admin_actions = plan.admin_actions.clone();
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
    let weak_bg = ui.as_weak();
    elevation::run_elevated_async(req, move |res| {
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak_bg.upgrade() else { return };
            match res {
                Ok(resp) => {
                    let _ = commit_hkcu_and_backup(&plan);
                    let msg = resp
                        .results
                        .last()
                        .map(|r| r.message.clone())
                        .unwrap_or_else(|| format!("Aplicado «{title}»"));
                    crate::app::show_toast(&ui, "success", &msg);
                    refresh_privacy(&ui);
                    refresh_optimize(&ui);
                    refresh_customize(&ui);
                    refresh_history(&ui);
                }
                Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
            }
        });
    });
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
    let plan = plan_tweaks(&targets, "Privacidad recomendada", true);
    if plan.admin_actions.is_empty() {
        let (_backup, ok, err) = commit_hkcu_and_backup(&plan);
        crate::app::show_toast(
            ui,
            "success",
            &format!("Ajustes de usuario: {ok} aplicados ({err} errores)"),
        );
        refresh_privacy(ui);
        return;
    }
    let mut admin_actions = plan.admin_actions.clone();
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
    let weak_bg = ui.as_weak();
    elevation::run_elevated_async(req, move |res| {
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak_bg.upgrade() else { return };
            match res {
                Ok(_) => {
                    let (_backup, ok, err) = commit_hkcu_and_backup(&plan);
                    crate::app::show_toast(
                        &ui,
                        "success",
                        &format!(
                            "Ajustes de usuario: {ok} aplicados ({err} errores) · Ajustes de sistema aplicados"
                        ),
                    );
                    refresh_privacy(&ui);
                    refresh_history(&ui);
                }
                Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
            }
        });
    });
}

pub fn refresh_privacy(ui: &AppWindow) {
    let advanced = Settings::load().advanced_mode;
    let query = ui
        .global::<crate::Nav>()
        .get_search_query()
        .to_string()
        .to_lowercase();
    let filter = ui.global::<PrivacyState>().get_status_filter().to_string();
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    let mut total = 0;
    for t in catalog.iter().filter(|t| {
        t.category == "privacy"
            && (advanced || t.risk == "safe")
            && (query.is_empty()
                || t.title.to_lowercase().contains(&query)
                || t.description.to_lowercase().contains(&query))
    }) {
        let st = evaluate_status(t);
        total += 1;
        if st == TweakStatus::Applied {
            applied += 1;
        }
        let show = match filter.as_str() {
            "applied" => st == TweakStatus::Applied,
            "not_applied" => st == TweakStatus::NotApplied,
            "partial" => st == TweakStatus::Partial,
            _ => true,
        };
        if !show {
            continue;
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
    st.set_total_count(total);
    st.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

pub fn refresh_optimize(ui: &AppWindow) {
    let advanced = Settings::load().advanced_mode;
    let filter = ui.global::<OptimizeState>().get_status_filter().to_string();
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    let mut total = 0;
    for t in catalog.iter().filter(|t| {
        (t.category == "performance" || t.category == "interface")
            && (advanced || t.risk == "safe")
    }) {
        let st = evaluate_status(t);
        total += 1;
        if st == TweakStatus::Applied {
            applied += 1;
        }
        let show = match filter.as_str() {
            "applied" => st == TweakStatus::Applied,
            "not_applied" => st == TweakStatus::NotApplied,
            "partial" => st == TweakStatus::Partial,
            _ => true,
        };
        if !show {
            continue;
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
    st.set_total_count(total);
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
