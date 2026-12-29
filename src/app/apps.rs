//! Wiring for the Applications (Win32 + Microsoft Store) page.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::apps::bloat::BloatKind;
use crate::core::apps::store::{StoreApp, list_store_apps, remove_appx_current_user};
use crate::core::apps::uninstall::build_uninstall_command;
use crate::core::apps::win32::{Win32App, list_win32_apps};
use crate::core::elevation;
use crate::core::format::format_bytes;
use crate::{AppRow, AppWindow, AppsState, Nav};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

thread_local! {
    static WIN32: RefCell<Vec<Win32App>> = const { RefCell::new(Vec::new()) };
    static STORE: RefCell<Vec<StoreApp>> = const { RefCell::new(Vec::new()) };
    static CHECKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub fn wire(ui: &AppWindow) {
    let weak = ui.as_weak();
    ui.global::<AppsState>().on_switch_tab(move |tab| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<AppsState>().set_active_tab(tab);
            CHECKED.with(|c| c.borrow_mut().clear());
            push_rows(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_sort_by(move |col| {
        if let Some(ui) = weak.upgrade() {
            let st = ui.global::<AppsState>();
            if st.get_sort_col() == col {
                st.set_sort_desc(!st.get_sort_desc());
            } else {
                let desc = col == "size" || col == "used";
                st.set_sort_col(col);
                st.set_sort_desc(desc);
            }
            push_rows(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_refresh(move || {
        if let Some(ui) = weak.upgrade() {
            refresh(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_toggle_silent(move |val| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<AppsState>().set_silent_mode(val);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_select_app(move |id, name, loc, reg| {
        if let Some(ui) = weak.upgrade() {
            let st = ui.global::<AppsState>();
            st.set_selected_id(id);
            st.set_selected_name(name);
            st.set_selected_location(loc);
            st.set_selected_reg_key(reg);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_open_folder(move || {
        let Some(ui) = weak.upgrade() else { return };
        let loc = ui.global::<AppsState>().get_selected_location().to_string();
        if !loc.is_empty() {
            let _ = std::process::Command::new("explorer.exe").arg(loc).spawn();
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_open_reg_key(move || {
        let Some(ui) = weak.upgrade() else { return };
        let reg = ui.global::<AppsState>().get_selected_reg_key().to_string();
        if !reg.is_empty() {
            let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
            if let Ok((k, _)) = hkcu.create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Applets\\Regedit") {
                let _ = k.set_value("LastKey", &reg);
            }
            let _ = std::process::Command::new("regedit.exe").arg("/m").spawn();
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_toggle_row(move |id, checked| {
        CHECKED.with(|c| {
            let mut set = c.borrow_mut();
            if checked {
                set.insert(id.to_string());
            } else {
                set.remove(id.as_str());
            }
        });
        if let Some(ui) = weak.upgrade() {
            push_rows(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_select_bloatware(move || {
        STORE.with(|s| {
            CHECKED.with(|c| {
                let mut set = c.borrow_mut();
                for app in s.borrow().iter() {
                    if app.bloat == BloatKind::Recommended {
                        set.insert(app.full_name.clone());
                    }
                }
            });
        });
        if let Some(ui) = weak.upgrade() {
            push_rows(&ui);
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_uninstall_selected(move || {
        let Some(ui) = weak.upgrade() else { return };
        let tab = ui.global::<AppsState>().get_active_tab();
        let silent = ui.global::<AppsState>().get_silent_mode();
        let selected: HashSet<String> = CHECKED.with(|c| c.borrow().clone());
        if selected.is_empty() {
            return;
        }

        if tab == 1 {
            let all_users = ui.global::<AppsState>().get_remove_all_users();
            let names: Vec<String> = selected.into_iter().collect();
            let weak_bg = ui.as_weak();
            std::thread::spawn(move || {
                let msg = if all_users {
                    let req = AdminRequest {
                        actions: vec![AdminAction::RemoveAppx {
                            full_names: names,
                            all_users: true,
                            deprovision: true,
                        }],
                    };
                    match elevation::run_elevated(&req) {
                        Ok(r) => r
                            .results
                            .first()
                            .map(|x| x.message.clone())
                            .unwrap_or_else(|| "Apps eliminadas".into()),
                        Err(e) => e.to_string(),
                    }
                } else {
                    match remove_appx_current_user(&names) {
                        Ok(()) => format!("Eliminadas {} apps de Store", names.len()),
                        Err(e) => e.to_string(),
                    }
                };
                let _ = slint::invoke_from_event_loop(move || {
                    CHECKED.with(|c| c.borrow_mut().clear());
                    if let Some(ui) = weak_bg.upgrade() {
                        crate::app::show_toast(&ui, "success", &msg);
                        refresh(&ui);
                    }
                });
            });
        } else {
            let cmds: Vec<String> = WIN32.with(|w| {
                w.borrow()
                    .iter()
                    .filter(|a| selected.contains(&a.id))
                    .map(|a| {
                        build_uninstall_command(
                            &a.uninstall_string,
                            &a.quiet_uninstall_string,
                            a.is_inno,
                            silent,
                        )
                    })
                    .collect()
            });
            let weak_bg = ui.as_weak();
            std::thread::spawn(move || {
                let req = AdminRequest {
                    actions: vec![AdminAction::UninstallWin32 { cmds }],
                };
                let msg = match elevation::run_elevated(&req) {
                    Ok(r) => r
                        .results
                        .first()
                        .map(|x| x.message.clone())
                        .unwrap_or_else(|| "Desinstalación completada".into()),
                    Err(e) => e.to_string(),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    CHECKED.with(|c| c.borrow_mut().clear());
                    if let Some(ui) = weak_bg.upgrade() {
                        crate::app::show_toast(&ui, "info", &msg);
                        refresh(&ui);
                    }
                });
            });
        }
    });
}

pub fn refresh(ui: &AppWindow) {
    ui.global::<AppsState>().set_loading(true);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let win32 = list_win32_apps();
        let store = list_store_apps();
        let _ = slint::invoke_from_event_loop(move || {
            WIN32.with(|w| *w.borrow_mut() = win32);
            STORE.with(|s| *s.borrow_mut() = store);
            if let Some(ui) = weak.upgrade() {
                ui.global::<AppsState>().set_loading(false);
                push_rows(&ui);
            }
        });
    });
}

pub fn push_rows(ui: &AppWindow) {
    let tab = ui.global::<AppsState>().get_active_tab();
    let query = ui.global::<Nav>().get_search_query().to_string().to_lowercase();

    let (rows, count) = CHECKED.with(|c| {
        let checked = c.borrow();
        let mut list = Vec::new();
        let mut sel = 0i32;

        if tab == 0 {
            let sort_col = ui.global::<AppsState>().get_sort_col().to_string();
            let sort_desc = ui.global::<AppsState>().get_sort_desc();
            WIN32.with(|w| {
                let mut items: Vec<_> = w
                    .borrow()
                    .iter()
                    .filter(|a| {
                        query.is_empty()
                            || a.display_name.to_lowercase().contains(&query)
                            || a.publisher.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .collect();
                items.sort_by(|a, b| {
                    let ord = match sort_col.as_str() {
                        "publisher" => a.publisher.to_lowercase().cmp(&b.publisher.to_lowercase()),
                        "used" => a.days_since_use.unwrap_or(-1).cmp(&b.days_since_use.unwrap_or(-1)),
                        "size" => a.estimated_size_bytes.cmp(&b.estimated_size_bytes),
                        _ => a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()),
                    };
                    if sort_desc { ord.reverse() } else { ord }
                });
                for a in items {
                    let is_chk = checked.contains(&a.id);
                    if is_chk {
                        sel += 1;
                    }
                    let (badge_text, badge_kind) = if a.is_orphan {
                        ("Huérfana", "orphan")
                    } else if a.scope == "Sistema" {
                        ("Admin", "admin")
                    } else {
                        (a.installer_type.as_str(), "none")
                    };
                    list.push(AppRow {
                        id: a.id.clone().into(),
                        name: a.display_name.clone().into(),
                        publisher: a.publisher.clone().into(),
                        version: a.version.clone().into(),
                        last_used: a.last_used_label.clone().into(),
                        size_text: if a.estimated_size_bytes > 0 {
                            format_bytes(a.estimated_size_bytes).into()
                        } else {
                            "—".into()
                        },
                        installer_type: a.installer_type.clone().into(),
                        install_location: a.install_location.clone().into(),
                        reg_key_path: a.reg_key_path.clone().into(),
                        is_orphan: a.is_orphan,
                        badge_text: badge_text.into(),
                        badge_kind: badge_kind.into(),
                        checked: is_chk,
                    });
                }
            });
        } else {
            STORE.with(|s| {
                for a in s.borrow().iter() {
                    if !query.is_empty()
                        && !a.display_name.to_lowercase().contains(&query)
                        && !a.name.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    let is_chk = checked.contains(&a.full_name);
                    if is_chk {
                        sel += 1;
                    }
                    let (badge_text, badge_kind) = match a.bloat {
                        BloatKind::Recommended => ("Bloatware", "bloat"),
                        BloatKind::Optional => ("Opcional", "optional"),
                        _ => ("", "none"),
                    };
                    list.push(AppRow {
                        id: a.full_name.clone().into(),
                        name: a.display_name.clone().into(),
                        publisher: a.publisher.clone().into(),
                        version: a.version.clone().into(),
                        last_used: "—".into(),
                        size_text: "Store".into(),
                        installer_type: "Store".into(),
                        install_location: "".into(),
                        reg_key_path: "".into(),
                        is_orphan: false,
                        badge_text: badge_text.into(),
                        badge_kind: badge_kind.into(),
                        checked: is_chk,
                    });
                }
            });
        }
        (list, sel)
    });

    let st = ui.global::<AppsState>();
    st.set_selected_count(count);
    st.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}
