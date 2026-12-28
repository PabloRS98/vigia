//! Wiring for the Services page.

use crate::core::services::{ServiceInfo, list_services};
use crate::{AppWindow, Nav, ServiceRow, ServicesState};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static SERVICES: RefCell<Vec<ServiceInfo>> = const { RefCell::new(Vec::new()) };
}

pub fn wire(ui: &AppWindow) {
    let state = ui.global::<ServicesState>();

    let weak = ui.as_weak();
    state.on_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            refresh(&ui);
        }
    });

    let weak = ui.as_weak();
    state.on_toggle_hide_windows(move |hide| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<ServicesState>().set_hide_windows(hide);
            apply_filter(&ui);
        }
    });
}

pub fn refresh(ui: &AppWindow) {
    let all = list_services();
    SERVICES.with(|cell| *cell.borrow_mut() = all);
    apply_filter(ui);
}

pub fn apply_filter(ui: &AppWindow) {
    let query = ui.global::<Nav>().get_search_query().to_string().to_lowercase();
    let hide_win = ui.global::<ServicesState>().get_hide_windows();

    let rows: Vec<ServiceRow> = SERVICES.with(|cell| {
        cell.borrow()
            .iter()
            .filter(|s| {
                if hide_win && s.is_windows {
                    return false;
                }
                query.is_empty()
                    || s.name.to_lowercase().contains(&query)
                    || s.display_name.to_lowercase().contains(&query)
            })
            .map(|s| ServiceRow {
                name: s.name.clone().into(),
                display_name: s.display_name.clone().into(),
                state: s.state.clone().into(),
                start_type: s.start_type.clone().into(),
                is_running: s.is_running,
            })
            .collect()
    });

    let state = ui.global::<ServicesState>();
    state.set_count(rows.len() as i32);
    state.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}
