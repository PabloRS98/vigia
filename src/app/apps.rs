//! Wiring for the Applications (Win32 + Microsoft Store) page.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::apps::bloat::{BloatKind, SafetyLevel, classify_win32_safety};
use crate::core::apps::leftovers::{quarantine_paths, scan_leftovers};
use crate::core::apps::store::{StoreApp, list_store_apps, remove_appx_current_user};
use crate::core::apps::uninstall::{
    build_uninstall_command, extract_launcher_uri, is_launcher_uninstall,
};
use crate::core::apps::win32::{Win32App, list_win32_apps};
use crate::core::apps::winget::{WingetPkg, list_winget_packages, uninstall_winget, upgrade_winget};
use crate::core::elevation;
use crate::core::format::format_bytes;
use crate::{AppRow, AppWindow, AppsState, Nav, UninstallQueueItem};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

thread_local! {
    static WIN32: RefCell<Vec<Win32App>> = const { RefCell::new(Vec::new()) };
    static STORE: RefCell<Vec<StoreApp>> = const { RefCell::new(Vec::new()) };
    static WINGET: RefCell<Vec<WingetPkg>> = const { RefCell::new(Vec::new()) };
    static CHECKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static QUEUE_MODEL: RefCell<Option<Rc<VecModel<UninstallQueueItem>>>> = const { RefCell::new(None) };
}

fn update_queue_item(idx: usize, state: &str, detail: &str) {
    QUEUE_MODEL.with(|m| {
        if let Some(model) = m.borrow().as_ref()
            && let Some(mut item) = slint::Model::row_data(model.as_ref(), idx)
        {
            item.state = state.into();
            item.detail = detail.into();
            slint::Model::set_row_data(model.as_ref(), idx, item);
        }
    });
}

pub fn wire(ui: &AppWindow) {
    let q_model = Rc::new(VecModel::default());
    ui.global::<AppsState>()
        .set_queue(ModelRc::from(Rc::clone(&q_model)));
    QUEUE_MODEL.with(|m| *m.borrow_mut() = Some(q_model));

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_toggle_queue(move || {
        if let Some(ui) = weak.upgrade() {
            let st = ui.global::<AppsState>();
            st.set_queue_open(!st.get_queue_open());
        }
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_clear_queue(move || {
        QUEUE_MODEL.with(|m| {
            if let Some(model) = m.borrow().as_ref() {
                model.set_vec(Vec::new());
            }
        });
        if let Some(ui) = weak.upgrade() {
            ui.global::<AppsState>().set_queue_open(false);
        }
    });

    ui.global::<AppsState>().on_open_log(|| {
        let log = crate::core::logging::log_path();
        if log.exists() {
            let _ = std::process::Command::new("explorer.exe").arg(log).spawn();
        }
    });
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
            let (kind, note) = WIN32.with(|w| {
                w.borrow()
                    .iter()
                    .find(|a| a.id == id.as_str())
                    .map(|a| {
                        let (lvl, n) =
                            classify_win32_safety(&a.display_name, &a.publisher, &a.install_location);
                        (lvl.kind(), n)
                    })
                    .unwrap_or(("safe", ""))
            });
            st.set_selected_id(id);
            st.set_selected_name(name);
            st.set_selected_location(loc);
            st.set_selected_reg_key(reg);
            st.set_selected_safety_kind(kind.into());
            st.set_selected_safety_note(note.into());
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
    ui.global::<AppsState>().on_scan_leftovers(move || {
        let Some(ui) = weak.upgrade() else { return };
        let name = ui.global::<AppsState>().get_selected_name().to_string();
        if name.is_empty() {
            return;
        }
        let publisher = WIN32.with(|w| {
            w.borrow()
                .iter()
                .find(|a| a.display_name == name)
                .map(|a| a.publisher.clone())
                .unwrap_or_default()
        });
        let weak_bg = ui.as_weak();
        std::thread::spawn(move || {
            let items = scan_leftovers(&name, &publisher);
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_bg.upgrade() else { return };
                if items.is_empty() {
                    crate::app::show_toast(&ui, "info", "No se encontraron carpetas residuales");
                    return;
                }
                let total_bytes: u64 = items.iter().map(|i| i.bytes).sum();
                let count = items.len();
                let paths: Vec<_> = items.into_iter().map(|i| i.path).collect();
                let label = name.clone();
                crate::app::ask_confirm(
                    &ui,
                    "Mover residuos a cuarentena (14 días)",
                    &format!(
                        "Se encontraron {count} carpetas residuales de «{label}» ({}). ¿Moverlas a cuarentena reversible?",
                        format_bytes(total_bytes)
                    ),
                    "Mover a cuarentena",
                    true,
                    move |ui| match quarantine_paths(&paths, &label) {
                        Ok(entry) => crate::app::show_toast(
                            ui,
                            "success",
                            &format!(
                                "{} elementos en cuarentena hasta {}",
                                entry.items.len(),
                                entry.expires_at
                            ),
                        ),
                        Err(e) => crate::app::show_toast(ui, "error", &e.to_string()),
                    },
                );
            });
        });
    });

    let weak = ui.as_weak();
    ui.global::<AppsState>().on_upgrade_winget(move || {
        let Some(ui) = weak.upgrade() else { return };
        let ids: Vec<String> = CHECKED.with(|c| c.borrow().iter().cloned().collect());
        if ids.is_empty() {
            return;
        }
        ui.global::<AppsState>().set_loading(true);
        let weak_bg = ui.as_weak();
        std::thread::spawn(move || {
            let mut ok = 0usize;
            for id in &ids {
                if upgrade_winget(id).is_ok() {
                    ok += 1;
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                CHECKED.with(|c| c.borrow_mut().clear());
                if let Some(ui) = weak_bg.upgrade() {
                    ui.global::<AppsState>().set_loading(false);
                    crate::app::show_toast(
                        &ui,
                        "success",
                        &format!("winget: {ok}/{} paquetes actualizados", ids.len()),
                    );
                    refresh(&ui);
                }
            });
        });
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

        if tab == 2 {
            let ids: Vec<String> = selected.into_iter().collect();
            let total = ids.len();
            ui.global::<AppsState>()
                .set_status_text(format!("Desinstalando 0 / {total} paquetes winget…").into());
            let weak_bg = ui.as_weak();
            std::thread::spawn(move || {
                let mut ok = 0usize;
                for (i, id) in ids.iter().enumerate() {
                    let msg = format!("Desinstalando {} / {total}: {id}…", i + 1);
                    let w = weak_bg.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<AppsState>().set_status_text(msg.into());
                        }
                    });
                    if uninstall_winget(id).is_ok() {
                        ok += 1;
                    }
                }
                let _ = slint::invoke_from_event_loop(move || {
                    CHECKED.with(|c| c.borrow_mut().clear());
                    if let Some(ui) = weak_bg.upgrade() {
                        ui.global::<AppsState>().set_status_text("".into());
                        crate::app::show_toast(
                            &ui,
                            "info",
                            &format!("winget: {ok}/{total} desinstalados"),
                        );
                        refresh(&ui);
                    }
                });
            });
        } else if tab == 1 {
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
            let (queue, risky_names, has_critical) = WIN32.with(|w| {
                let mut q = Vec::new();
                let mut risky = Vec::new();
                let mut crit = false;
                for a in w.borrow().iter().filter(|a| selected.contains(&a.id)) {
                    let (lvl, _) =
                        classify_win32_safety(&a.display_name, &a.publisher, &a.install_location);
                    if lvl == SafetyLevel::Critical {
                        crit = true;
                        risky.push(format!("{} (Crítica)", a.display_name));
                    } else if lvl == SafetyLevel::Caution {
                        risky.push(format!("{} (Precaución)", a.display_name));
                    }
                    q.push((
                        a.id.clone(),
                        a.display_name.clone(),
                        build_uninstall_command(
                            &a.uninstall_string,
                            &a.quiet_uninstall_string,
                            a.is_inno,
                            silent,
                        ),
                    ));
                }
                (q, risky, crit)
            });
            let total = queue.len();
            let launcher_count = queue
                .iter()
                .filter(|(_, _, cmd)| is_launcher_uninstall(cmd))
                .count();
            let title = if has_critical {
                "⚠ Riesgo al desinstalar componentes críticos"
            } else if !risky_names.is_empty() {
                "Confirmar desinstalación con precaución"
            } else {
                "Confirmar desinstalación"
            };
            let mut body = if !risky_names.is_empty() {
                format!(
                    "Se desinstalarán {total} programas.\n\nAtención: incluyen elementos que pueden afectar a Windows u otras apps:\n• {}",
                    risky_names.join("\n• ")
                )
            } else {
                format!("¿Desinstalar los {total} programas seleccionados? Parecen seguros de eliminar.")
            };
            if launcher_count > 1 {
                body.push_str(
                    "\n\nNota: Has seleccionado varios juegos de lanzador (Steam/Epic/etc.). Para evitar que el cliente se bloquee, solo se abrirá uno a la vez y el resto seguirá marcado.",
                );
            }
            crate::app::ask_confirm(
                &ui,
                title,
                &body,
                "Desinstalar",
                has_critical,
                move |ui| {
                    let initial_items: Vec<UninstallQueueItem> = queue
                        .iter()
                        .map(|(id, name, _)| UninstallQueueItem {
                            id: id.clone().into(),
                            name: name.clone().into(),
                            state: "pending".into(),
                            detail: "En espera…".into(),
                        })
                        .collect();
                    QUEUE_MODEL.with(|m| {
                        if let Some(model) = m.borrow().as_ref() {
                            model.set_vec(initial_items);
                        }
                    });
                    let st = ui.global::<AppsState>();
                    st.set_queue_open(true);
                    st.set_queue_running(true);
                    st.set_status_text(format!("Cola iniciada: {total} programas…").into());
                    let weak_bg = ui.as_weak();
                    std::thread::spawn(move || {
                        let mut ok = 0usize;
                        let mut errs = 0usize;
                        let mut launcher_launched = false;
                        let mut deferred_ids: Vec<String> = Vec::new();
                        let mut cleared_ids: Vec<String> = Vec::new();

                        for (i, (id, name, cmd)) in queue.into_iter().enumerate() {
                            if is_launcher_uninstall(&cmd) {
                                if launcher_launched {
                                    deferred_ids.push(id);
                                    let _ = slint::invoke_from_event_loop(move || {
                                        update_queue_item(
                                            i,
                                            "pending",
                                            "Pospuesto: abre el lanzador de uno en uno para evitar bloqueos",
                                        );
                                    });
                                    continue;
                                }
                                launcher_launched = true;
                                cleared_ids.push(id);
                                let _ = slint::invoke_from_event_loop(move || {
                                    update_queue_item(i, "running", "Abriendo cliente del juego…");
                                });

                                // Always launch protocol URIs (steam://, etc.) via explorer.exe
                                // so Windows routes them through the Medium-Integrity desktop shell.
                                let res = if let Some(uri) = extract_launcher_uri(&cmd) {
                                    crate::core::logging::log_line(
                                        "INFO",
                                        &format!("Launching URI uninstall for {name}: {uri}"),
                                    );
                                    std::process::Command::new("explorer.exe")
                                        .arg(uri)
                                        .spawn()
                                        .map(|_| format!("Abierto en lanzador ({uri})"))
                                        .map_err(|e| format!("Error abriendo URI {uri}: {e}"))
                                } else {
                                    let parts = crate::core::admin_task::split_command_line(&cmd);
                                    if let Some(exe) = parts.first() {
                                        let args: Vec<&str> =
                                            parts[1..].iter().map(|s| s.as_str()).collect();
                                        let mut command = std::process::Command::new(exe);
                                        command.args(&args);
                                        if let Some(dir) = std::path::Path::new(exe).parent() {
                                            command.current_dir(dir);
                                        }
                                        command
                                            .spawn()
                                            .map(|_| "Abierto en su lanzador".to_string())
                                            .map_err(|e| format!("No se pudo abrir {exe}: {e}"))
                                    } else {
                                        Err("Comando de lanzador vacío".into())
                                    }
                                };
                                match res {
                                    Ok(detail) => {
                                        ok += 1;
                                        let _ = slint::invoke_from_event_loop(move || {
                                            update_queue_item(i, "launcher", &detail);
                                        });
                                    }
                                    Err(detail) => {
                                        errs += 1;
                                        crate::core::logging::log_line("ERROR", &detail);
                                        let _ = slint::invoke_from_event_loop(move || {
                                            update_queue_item(i, "error", &detail);
                                        });
                                    }
                                }
                                continue;
                            }

                            cleared_ids.push(id);
                            let status_msg = format!("Desinstalando {} / {total}: {name}…", i + 1);
                            let w = weak_bg.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                update_queue_item(i, "running", "Ejecutando desinstalador…");
                                if let Some(ui) = w.upgrade() {
                                    ui.global::<AppsState>().set_status_text(status_msg.into());
                                }
                            });
                            crate::core::logging::log_line(
                                "INFO",
                                &format!("UninstallWin32 start ({name}): {cmd}"),
                            );
                            let req = AdminRequest {
                                actions: vec![AdminAction::UninstallWin32 { cmds: vec![cmd] }],
                            };
                            match elevation::run_elevated(&req) {
                                Ok(r) => {
                                    if let Some(first) = r.results.first() {
                                        if first.ok {
                                            ok += 1;
                                            let detail = first.message.clone();
                                            let _ = slint::invoke_from_event_loop(move || {
                                                update_queue_item(i, "done", &detail);
                                            });
                                        } else {
                                            errs += 1;
                                            let detail = first
                                                .details
                                                .clone()
                                                .unwrap_or_else(|| first.message.clone());
                                            crate::core::logging::log_line(
                                                "ERROR",
                                                &format!("UninstallWin32 error ({name}): {detail}"),
                                            );
                                            let _ = slint::invoke_from_event_loop(move || {
                                                update_queue_item(i, "error", &detail);
                                            });
                                        }
                                    } else {
                                        errs += 1;
                                        let _ = slint::invoke_from_event_loop(move || {
                                            update_queue_item(
                                                i,
                                                "error",
                                                "Sin respuesta del proceso elevado",
                                            );
                                        });
                                    }
                                }
                                Err(e) => {
                                    errs += 1;
                                    let detail = e.to_string();
                                    crate::core::logging::log_line(
                                        "ERROR",
                                        &format!("Elevation failed ({name}): {detail}"),
                                    );
                                    let _ = slint::invoke_from_event_loop(move || {
                                        update_queue_item(i, "error", &detail);
                                    });
                                }
                            }
                            if i + 1 < total {
                                std::thread::sleep(std::time::Duration::from_millis(1200));
                            }
                        }

                        let deferred_count = deferred_ids.len();
                        let _ = slint::invoke_from_event_loop(move || {
                            CHECKED.with(|c| {
                                let mut set = c.borrow_mut();
                                for id in &cleared_ids {
                                    set.remove(id);
                                }
                                for id in deferred_ids {
                                    set.insert(id);
                                }
                            });
                            if let Some(ui) = weak_bg.upgrade() {
                                let st = ui.global::<AppsState>();
                                st.set_queue_running(false);
                                st.set_status_text("".into());
                                let (kind, summary) = if errs > 0 {
                                    (
                                        "warning",
                                        format!(
                                            "Cola finalizada: {ok} ok, {errs} error(es). Revisa el panel de cola."
                                        ),
                                    )
                                } else if deferred_count > 0 {
                                    (
                                        "info",
                                        format!(
                                            "Iniciadas {ok}/{total} · {deferred_count} juego(s) de lanzador pospuestos"
                                        ),
                                    )
                                } else {
                                    (
                                        "success",
                                        format!("Cola finalizada: {ok} / {total} completados"),
                                    )
                                };
                                crate::app::show_toast(&ui, kind, &summary);
                                refresh(&ui);
                            }
                        });
                    });
                },
            );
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

    // Load winget packages independently so Win32/Store apps appear immediately.
    let weak_wg = ui.as_weak();
    std::thread::spawn(move || {
        let winget = list_winget_packages().unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            WINGET.with(|g| *g.borrow_mut() = winget);
            if let Some(ui) = weak_wg.upgrade()
                && ui.global::<AppsState>().get_active_tab() == 2
            {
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
                    let (safety, safety_note) =
                        classify_win32_safety(&a.display_name, &a.publisher, &a.install_location);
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
                        safety_label: safety.label().into(),
                        safety_kind: safety.kind().into(),
                        safety_note: safety_note.into(),
                        badge_text: badge_text.into(),
                        badge_kind: badge_kind.into(),
                        checked: is_chk,
                    });
                }
            });
        } else if tab == 2 {
            WINGET.with(|g| {
                for p in g.borrow().iter() {
                    if !query.is_empty()
                        && !p.name.to_lowercase().contains(&query)
                        && !p.id.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    let is_chk = checked.contains(&p.id);
                    if is_chk {
                        sel += 1;
                    }
                    let has_upd = !p.available.is_empty();
                    list.push(AppRow {
                        id: p.id.clone().into(),
                        name: p.name.clone().into(),
                        publisher: p.id.clone().into(),
                        version: p.version.clone().into(),
                        last_used: if has_upd {
                            format!("→ {}", p.available).into()
                        } else {
                            "Al día".into()
                        },
                        size_text: "winget".into(),
                        installer_type: "winget".into(),
                        install_location: "".into(),
                        reg_key_path: "".into(),
                        is_orphan: false,
                        safety_label: "Segura".into(),
                        safety_kind: "safe".into(),
                        safety_note: "Paquete gestionado por winget.".into(),
                        badge_text: if has_upd {
                            "Actualización".into()
                        } else {
                            "".into()
                        },
                        badge_kind: if has_upd { "optional".into() } else { "none".into() },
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
                    let (safety, safety_note) = match a.bloat {
                        BloatKind::Protected => (
                            SafetyLevel::Critical,
                            "Paquete protegido de Windows: desinstalarlo puede romper la Tienda o el sistema.",
                        ),
                        BloatKind::Optional => (
                            SafetyLevel::Caution,
                            "Componente opcional de Windows: revisa si usas Xbox/juegos antes de quitarlo.",
                        ),
                        _ => (
                            SafetyLevel::Safe,
                            "Aplicación de Store segura de desinstalar si no la necesitas.",
                        ),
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
                        safety_label: safety.label().into(),
                        safety_kind: safety.kind().into(),
                        safety_note: safety_note.into(),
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
