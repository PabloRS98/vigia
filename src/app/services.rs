//! Wiring for the Services page (async enumeration + elevated control actions).

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::elevation;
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

    let weak = ui.as_weak();
    state.on_select_service(move |name, running| {
        if let Some(ui) = weak.upgrade() {
            let st = ui.global::<ServicesState>();
            st.set_selected_name(name);
            st.set_selected_running(running);
        }
    });

    let weak = ui.as_weak();
    state.on_control_service(move |op| {
        let Some(ui) = weak.upgrade() else { return };
        let name = ui.global::<ServicesState>().get_selected_name().to_string();
        if name.is_empty() {
            return;
        }
        let req = AdminRequest {
            actions: vec![AdminAction::ServiceControl {
                name,
                op: op.to_string(),
            }],
        };
        let weak_bg = ui.as_weak();
        elevation::run_elevated_async(req, move |res| {
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_bg.upgrade() else { return };
                match res {
                    Ok(resp) => {
                        if let Some(r) = resp.results.first() {
                            crate::app::show_toast(
                                &ui,
                                if r.ok { "success" } else { "error" },
                                &r.message,
                            );
                        }
                        refresh(&ui);
                    }
                    Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
                }
            });
        });
    });

    let weak = ui.as_weak();
    state.on_set_start_type(move |start| {
        let Some(ui) = weak.upgrade() else { return };
        let name = ui.global::<ServicesState>().get_selected_name().to_string();
        if name.is_empty() {
            return;
        }
        let req = AdminRequest {
            actions: vec![AdminAction::ServiceStart {
                name,
                start: start.to_string(),
            }],
        };
        let weak_bg = ui.as_weak();
        elevation::run_elevated_async(req, move |res| {
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_bg.upgrade() else { return };
                match res {
                    Ok(resp) => {
                        if let Some(r) = resp.results.first() {
                            crate::app::show_toast(
                                &ui,
                                if r.ok { "success" } else { "error" },
                                &r.message,
                            );
                        }
                        refresh(&ui);
                    }
                    Err(e) => crate::app::show_toast(&ui, "warning", &e.to_string()),
                }
            });
        });
    });
}

pub fn refresh(ui: &AppWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let all = list_services();
        let _ = slint::invoke_from_event_loop(move || {
            SERVICES.with(|cell| *cell.borrow_mut() = all);
            if let Some(ui) = weak.upgrade() {
                apply_filter(&ui);
            }
        });
    });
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
