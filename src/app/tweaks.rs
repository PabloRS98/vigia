//! Wiring for Privacy, Optimize and History pages.

use crate::core::backup::list_backups;
use crate::core::tweaks::engine::{TweakStatus, evaluate_status, tweak_requires_admin};
use crate::core::tweaks::load_catalog;
use crate::{AppWindow, BackupRow, HistoryState, OptimizeState, PrivacyState, TweakRow};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;

pub fn wire(ui: &AppWindow) {
    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_toggle_tweak(move |id, _enable| {
        if let Some(ui) = weak.upgrade() {
            crate::app::show_toast(
                &ui,
                "info",
                &format!("Ajuste «{id}» preparado (aplicación con punto de restauración)"),
            );
        }
    });

    let weak = ui.as_weak();
    ui.global::<PrivacyState>().on_apply_recommended(move || {
        if let Some(ui) = weak.upgrade() {
            crate::app::show_toast(
                &ui,
                "info",
                "Usa el panel con permisos de administrador para aplicar recomendados",
            );
        }
    });

    let weak = ui.as_weak();
    ui.global::<OptimizeState>().on_toggle_tweak(move |id, _enable| {
        if let Some(ui) = weak.upgrade() {
            crate::app::show_toast(&ui, "info", &format!("Optimización «{id}» lista para aplicar"));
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
        if let Some(ui) = weak.upgrade() {
            crate::app::show_toast(&ui, "info", &format!("Restaurar copia {id}"));
        }
    });
}

pub fn refresh_privacy(ui: &AppWindow) {
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    for t in catalog.iter().filter(|t| t.category == "privacy") {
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
    let catalog = load_catalog();
    let mut rows = Vec::new();
    let mut applied = 0;
    for t in catalog
        .iter()
        .filter(|t| t.category == "performance" || t.category == "interface")
    {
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
