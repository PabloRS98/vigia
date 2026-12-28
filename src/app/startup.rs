//! Wiring for the Startup page.

use crate::core::admin_task::{AdminAction, AdminRequest, StartupToggleTarget};
use crate::core::elevation;
use crate::core::startup::{StartupItem, StartupSource, list_startup_items, toggle_hkcu};
use crate::{AppWindow, Nav, StartupRow, StartupState};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static ITEMS: RefCell<Vec<StartupItem>> = const { RefCell::new(Vec::new()) };
}

pub fn wire(ui: &AppWindow) {
    let state = ui.global::<StartupState>();

    let weak = ui.as_weak();
    state.on_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            refresh(&ui);
        }
    });

    let weak = ui.as_weak();
    state.on_toggle_item(move |idx, enabled| {
        let Some(ui) = weak.upgrade() else { return };
        let item = ITEMS.with(|cell| cell.borrow().get(idx as usize).cloned());
        let Some(item) = item else { return };

        let res = if !item.source.requires_admin() {
            toggle_hkcu(item.source, &item.name, enabled).map(|()| "Estado actualizado".to_string())
        } else {
            let source = match item.source {
                StartupSource::HklmRun => "hklm_run",
                StartupSource::HklmRun32 => "hklm_run32",
                StartupSource::CommonFolder => "common_folder",
                _ => "hklm_run",
            };
            let req = AdminRequest {
                actions: vec![AdminAction::StartupToggle {
                    item: StartupToggleTarget {
                        source: source.into(),
                        name: item.name.clone(),
                    },
                    enabled,
                }],
            };
            elevation::run_elevated(&req).map(|r| {
                r.results
                    .first()
                    .map(|x| x.message.clone())
                    .unwrap_or_else(|| "Listo".into())
            })
        };

        match res {
            Ok(msg) => {
                crate::app::show_toast(&ui, "success", &msg);
                refresh(&ui);
            }
            Err(e) => {
                crate::app::show_toast(&ui, "error", &e.to_string());
                refresh(&ui);
            }
        }
    });
}

pub fn refresh(ui: &AppWindow) {
    let query = ui.global::<Nav>().get_search_query().to_string().to_lowercase();
    let all = list_startup_items();
    ITEMS.with(|cell| *cell.borrow_mut() = all.clone());

    let mut rows = Vec::new();
    let mut enabled_count = 0;
    for (i, item) in all.iter().enumerate() {
        if item.enabled {
            enabled_count += 1;
        }
        if !query.is_empty()
            && !item.name.to_lowercase().contains(&query)
            && !item.command.to_lowercase().contains(&query)
        {
            continue;
        }
        rows.push(StartupRow {
            index: i as i32,
            name: item.name.clone().into(),
            command: item.command.clone().into(),
            source: item.source.label().into(),
            enabled: item.enabled,
            needs_admin: item.source.requires_admin(),
        });
    }

    let state = ui.global::<StartupState>();
    state.set_count(all.len() as i32);
    state.set_enabled_count(enabled_count);
    state.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}
