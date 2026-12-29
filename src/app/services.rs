//! Wiring for the Services page (async enumeration, descriptions, safety guidance + elevated controls).

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::apps::bloat::SafetyLevel;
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
            st.set_selected_name(name.clone());
            st.set_selected_running(running);
            SERVICES.with(|cell| {
                if let Some(info) = cell.borrow().iter().find(|s| s.name == name.as_str()) {
                    st.set_selected_display_name(info.display_name.clone().into());
                    st.set_selected_description(info.description.clone().into());
                    st.set_selected_safety_label(info.safety.label().into());
                    st.set_selected_safety_kind(info.safety.kind().into());
                    st.set_selected_safety_note(info.safety_note.clone().into());
                }
            });
        }
    });

    let weak = ui.as_weak();
    state.on_control_service(move |op| {
        let Some(ui) = weak.upgrade() else { return };
        let name = ui.global::<ServicesState>().get_selected_name().to_string();
        if name.is_empty() {
            return;
        }
        let op_str = op.to_string();
        if op_str == "stop" {
            let (safety, note) = selected_safety(&name);
            if safety != SafetyLevel::Safe {
                let name_c = name.clone();
                crate::app::ask_confirm(
                    &ui,
                    &format!("¿Detener el servicio «{name}»?"),
                    &note,
                    "Detener",
                    safety == SafetyLevel::Critical,
                    move |ui| run_service_control(ui, name_c, op_str),
                );
                return;
            }
        }
        run_service_control(&ui, name, op_str);
    });

    let weak = ui.as_weak();
    state.on_set_start_type(move |start| {
        let Some(ui) = weak.upgrade() else { return };
        let name = ui.global::<ServicesState>().get_selected_name().to_string();
        if name.is_empty() {
            return;
        }
        let start_str = start.to_string();
        if start_str == "disabled" {
            let (safety, note) = selected_safety(&name);
            if safety != SafetyLevel::Safe {
                let name_c = name.clone();
                crate::app::ask_confirm(
                    &ui,
                    &format!("¿Deshabilitar el servicio «{name}»?"),
                    &note,
                    "Deshabilitar",
                    safety == SafetyLevel::Critical,
                    move |ui| run_service_start_type(ui, name_c, start_str),
                );
                return;
            }
        }
        run_service_start_type(&ui, name, start_str);
    });
}

fn selected_safety(name: &str) -> (SafetyLevel, String) {
    SERVICES.with(|cell| {
        cell.borrow()
            .iter()
            .find(|s| s.name == name)
            .map(|s| (s.safety, s.safety_note.clone()))
            .unwrap_or((SafetyLevel::Caution, String::new()))
    })
}

fn run_service_control(ui: &AppWindow, name: String, op: String) {
    let req = AdminRequest {
        actions: vec![AdminAction::ServiceControl { name, op }],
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
}

fn run_service_start_type(ui: &AppWindow, name: String, start: String) {
    let req = AdminRequest {
        actions: vec![AdminAction::ServiceStart { name, start }],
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
