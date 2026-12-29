//! Wiring for the Processes page with collapsible & custom user groups,
//! persistent in-place VecModel updates, and zero-allocation sorting/filtering.

use crate::core::format::{format_bytes, format_percent, format_rate};
use crate::core::processes::{
    ProcessGroup, classify, find_file_locks, kill_process, kill_process_tree, resume_process,
    set_process_priority, suspend_process, visible_app_pids,
};
use crate::core::sampler::{ProcessSample, SystemSnapshot};
use crate::core::settings::{CustomProcessGroup, Settings};
use crate::core::winutil::{open_in_explorer_select, shell_properties};
use crate::{AppWindow, Nav, ProcessRow, ProcessesState};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

thread_local! {
    static COLLAPSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static MODEL: RefCell<Option<Rc<VecModel<ProcessRow>>>> = const { RefCell::new(None) };
    static CUSTOM_GROUPS: RefCell<Vec<CustomProcessGroup>> = const { RefCell::new(Vec::new()) };
    static LAST_SNAP: RefCell<Option<Arc<SystemSnapshot>>> = const { RefCell::new(None) };
    static LAST_SEQ: Cell<u64> = const { Cell::new(0) };
    static DIRTY: Cell<bool> = const { Cell::new(true) };
}

fn system_root_lower() -> &'static str {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE.get_or_init(|| {
        std::env::var("SystemRoot")
            .unwrap_or_default()
            .to_ascii_lowercase()
    })
}

pub fn mark_dirty() {
    DIRTY.with(|d| d.set(true));
}

pub fn wire(ui: &AppWindow) {
    let model = Rc::new(VecModel::default());
    ui.global::<ProcessesState>()
        .set_rows(ModelRc::from(Rc::clone(&model)));
    MODEL.with(|m| *m.borrow_mut() = Some(model));
    CUSTOM_GROUPS.with(|g| *g.borrow_mut() = Settings::load().custom_process_groups);

    let state = ui.global::<ProcessesState>();

    let weak = ui.as_weak();
    state.on_select_process(move |pid, name, path| {
        if let Some(ui) = weak.upgrade() {
            let s = ui.global::<ProcessesState>();
            s.set_selected_pid(pid);
            s.set_selected_name(name);
            s.set_selected_path(path);
        }
    });

    let weak = ui.as_weak();
    state.on_toggle_group(move |grouped| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<ProcessesState>().set_group_by_type(grouped);
            mark_dirty();
        }
    });

    state.on_toggle_group_collapse(move |key| {
        COLLAPSED.with(|c| {
            let mut set = c.borrow_mut();
            if !set.remove(key.as_str()) {
                set.insert(key.to_string());
            }
        });
        mark_dirty();
    });

    let weak = ui.as_weak();
    state.on_add_custom_group(move |name, pattern| {
        let n = name.trim().to_string();
        let p = pattern.trim().to_string();
        if n.is_empty() || p.is_empty() {
            return;
        }
        let mut s = Settings::load();
        s.custom_process_groups.push(CustomProcessGroup {
            name: n.clone(),
            pattern: p,
        });
        let _ = s.save();
        CUSTOM_GROUPS.with(|g| *g.borrow_mut() = s.custom_process_groups);
        mark_dirty();
        if let Some(ui) = weak.upgrade() {
            let st = ui.global::<ProcessesState>();
            st.set_new_group_name("".into());
            st.set_new_group_pattern("".into());
            crate::app::show_toast(&ui, "success", &format!("Grupo «{n}» añadido"));
        }
    });

    let weak = ui.as_weak();
    state.on_remove_custom_group(move |key| {
        if let Some(name) = key.as_str().strip_prefix("custom:") {
            let mut s = Settings::load();
            s.custom_process_groups.retain(|g| g.name != name);
            let _ = s.save();
            CUSTOM_GROUPS.with(|g| *g.borrow_mut() = s.custom_process_groups);
            mark_dirty();
            if let Some(ui) = weak.upgrade() {
                crate::app::show_toast(&ui, "info", &format!("Grupo «{name}» eliminado"));
            }
        }
    });

    let weak = ui.as_weak();
    state.on_sort_by(move |col| {
        if let Some(ui) = weak.upgrade() {
            let s = ui.global::<ProcessesState>();
            if s.get_sort_col() == col {
                s.set_sort_desc(!s.get_sort_desc());
            } else {
                s.set_sort_col(col);
                s.set_sort_desc(true);
            }
            mark_dirty();
        }
    });

    let weak = ui.as_weak();
    state.on_kill_selected(move |tree| {
        let Some(ui) = weak.upgrade() else { return };
        let pid = ui.global::<ProcessesState>().get_selected_pid();
        if pid <= 0 {
            return;
        }
        let name = ui.global::<ProcessesState>().get_selected_name().to_string();
        let body = if tree {
            format!("¿Finalizar «{name}» (PID {pid}) y todo su árbol de procesos?")
        } else {
            format!("¿Finalizar el proceso «{name}» (PID {pid})?")
        };
        crate::app::ask_confirm(&ui, "Finalizar proceso", &body, "Finalizar", true, move |ui| {
            let res = if tree {
                let procs = LAST_SNAP.with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|s| s.processes.clone())
                        .unwrap_or_default()
                });
                kill_process_tree(pid as u32, &procs)
            } else {
                kill_process(pid as u32)
            };
            match res {
                Ok(()) => crate::app::show_toast(ui, "success", "Proceso finalizado"),
                Err(e) => crate::app::show_toast(ui, "error", &e.to_string()),
            }
        });
    });

    let weak = ui.as_weak();
    state.on_suspend_selected(move || {
        let Some(ui) = weak.upgrade() else { return };
        let pid = ui.global::<ProcessesState>().get_selected_pid();
        if pid <= 0 {
            return;
        }
        match suspend_process(pid as u32) {
            Ok(()) => crate::app::show_toast(&ui, "info", &format!("Proceso {pid} suspendido")),
            Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
        }
    });

    let weak = ui.as_weak();
    state.on_resume_selected(move || {
        let Some(ui) = weak.upgrade() else { return };
        let pid = ui.global::<ProcessesState>().get_selected_pid();
        if pid <= 0 {
            return;
        }
        match resume_process(pid as u32) {
            Ok(()) => crate::app::show_toast(&ui, "success", &format!("Proceso {pid} reanudado")),
            Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
        }
    });

    let weak = ui.as_weak();
    state.on_set_priority(move |level| {
        let Some(ui) = weak.upgrade() else { return };
        let pid = ui.global::<ProcessesState>().get_selected_pid();
        if pid <= 0 {
            return;
        }
        match set_process_priority(pid as u32, level.as_str()) {
            Ok(()) => crate::app::show_toast(
                &ui,
                "success",
                &format!("Prioridad de PID {pid} actualizada"),
            ),
            Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
        }
    });

    let weak = ui.as_weak();
    state.on_check_file_locks(move |raw_path| {
        let Some(ui) = weak.upgrade() else { return };
        let cleaned = raw_path.trim().trim_matches('"').to_string();
        if cleaned.is_empty() {
            return;
        }
        let weak_bg = ui.as_weak();
        std::thread::spawn(move || {
            let res = find_file_locks(Path::new(&cleaned));
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_bg.upgrade() else { return };
                match res {
                    Ok(locks) if locks.is_empty() => {
                        crate::app::show_toast(
                            &ui,
                            "success",
                            "Ningún proceso está bloqueando ese archivo",
                        );
                    }
                    Ok(locks) => {
                        let summary = locks
                            .iter()
                            .take(4)
                            .map(|l| format!("{} ({})", l.app_name, l.pid))
                            .collect::<Vec<_>>()
                            .join(", ");
                        if let Some(first) = locks.first() {
                            let st = ui.global::<ProcessesState>();
                            st.set_selected_pid(first.pid as i32);
                            st.set_selected_name(first.app_name.clone().into());
                        }
                        crate::app::show_toast(
                            &ui,
                            "warning",
                            &format!("Bloqueado por: {summary}"),
                        );
                    }
                    Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
                }
            });
        });
    });

    let weak = ui.as_weak();
    state.on_open_location(move || {
        let Some(ui) = weak.upgrade() else { return };
        let path = ui.global::<ProcessesState>().get_selected_path();
        if !path.is_empty()
            && let Err(e) = open_in_explorer_select(Path::new(path.as_str()))
        {
            crate::app::show_toast(&ui, "error", &e.to_string());
        }
    });

    let weak = ui.as_weak();
    state.on_open_properties(move || {
        let Some(ui) = weak.upgrade() else { return };
        let path = ui.global::<ProcessesState>().get_selected_path();
        if !path.is_empty()
            && let Err(e) = shell_properties(Path::new(path.as_str()))
        {
            crate::app::show_toast(&ui, "error", &e.to_string());
        }
    });

    let weak = ui.as_weak();
    state.on_search_web(move || {
        let Some(ui) = weak.upgrade() else { return };
        let name = ui.global::<ProcessesState>().get_selected_name();
        if !name.is_empty() {
            let url = format!(
                "https://www.bing.com/search?q=windows+process+{}",
                encode_uri_component(name.as_str())
            );
            let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
        }
    });
}

fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn update(ui: &AppWindow, snap: &Arc<SystemSnapshot>) {
    let nav = ui.global::<Nav>();
    if nav.get_current_page() != "processes" {
        return;
    }

    let dirty = DIRTY.with(|d| d.replace(false));
    let last_seq = LAST_SEQ.with(|s| s.get());
    if !dirty && snap.seq == last_seq {
        return;
    }
    if snap.processes.is_empty() && last_seq != 0 {
        return;
    }
    LAST_SEQ.with(|s| s.set(snap.seq));
    LAST_SNAP.with(|c| *c.borrow_mut() = Some(Arc::clone(snap)));

    let state = ui.global::<ProcessesState>();
    let query = nav.get_search_query().to_string().to_ascii_lowercase();
    let grouped = state.get_group_by_type();
    let sort_col = state.get_sort_col().to_string();
    let sort_desc = state.get_sort_desc();

    let mut filtered: Vec<&ProcessSample> = snap
        .processes
        .iter()
        .filter(|p| {
            query.is_empty() || p.name_lower.contains(&query) || p.pid.to_string().contains(&query)
        })
        .collect();

    state.set_total_count(filtered.len() as i32);

    let sort_fn = |a: &&ProcessSample, b: &&ProcessSample| {
        let ord = match sort_col.as_str() {
            "name" => a.name_lower.cmp(&b.name_lower),
            "pid" => a.pid.cmp(&b.pid),
            "mem" => a.memory_bytes.cmp(&b.memory_bytes),
            "disk" => a.disk_bytes_per_sec.cmp(&b.disk_bytes_per_sec),
            _ => a
                .cpu_percent
                .partial_cmp(&b.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        if sort_desc { ord.reverse() } else { ord }
    };

    let mut rows: Vec<ProcessRow> = Vec::with_capacity(filtered.len() + 6);

    if grouped {
        let mut claimed_pids: HashSet<u32> = HashSet::new();

        CUSTOM_GROUPS.with(|cg| {
            COLLAPSED.with(|c| {
                let custom_groups = cg.borrow();
                let collapsed = c.borrow();

                // 1) Custom user-defined groups first
                for g in custom_groups.iter() {
                    let pat = g.pattern.to_ascii_lowercase();
                    let mut items: Vec<&ProcessSample> = filtered
                        .iter()
                        .copied()
                        .filter(|p| {
                            !claimed_pids.contains(&p.pid)
                                && (p.name_lower.contains(&pat) || p.exe_lower.contains(&pat))
                        })
                        .collect();
                    if items.is_empty() {
                        continue;
                    }
                    for p in &items {
                        claimed_pids.insert(p.pid);
                    }
                    let key = format!("custom:{}", g.name);
                    let is_col = collapsed.contains(&key);
                    rows.push(header_row(
                        &key,
                        &format!("{} ({})", g.name, items.len()),
                        is_col,
                        true,
                    ));
                    if !is_col {
                        items.sort_by(sort_fn);
                        for p in items {
                            rows.push(to_row(p));
                        }
                    }
                }

                // 2) Standard Windows groups (single pass classification)
                let app_pids = visible_app_pids();
                let sys_root = system_root_lower();
                let mut apps = Vec::new();
                let mut bg = Vec::new();
                let mut win = Vec::new();

                for p in &filtered {
                    if claimed_pids.contains(&p.pid) {
                        continue;
                    }
                    match classify(p, &app_pids, sys_root) {
                        ProcessGroup::Apps => apps.push(*p),
                        ProcessGroup::Background => bg.push(*p),
                        ProcessGroup::Windows => win.push(*p),
                    }
                }

                for (group, key, mut items) in [
                    (ProcessGroup::Apps, "sys:apps", apps),
                    (ProcessGroup::Background, "sys:bg", bg),
                    (ProcessGroup::Windows, "sys:win", win),
                ] {
                    if items.is_empty() {
                        continue;
                    }
                    let is_col = collapsed.contains(key);
                    rows.push(header_row(
                        key,
                        &format!("{} ({})", group.label(), items.len()),
                        is_col,
                        false,
                    ));
                    if !is_col {
                        items.sort_by(sort_fn);
                        for p in items {
                            rows.push(to_row(p));
                        }
                    }
                }
            });
        });
    } else {
        filtered.sort_by(sort_fn);
        for p in filtered {
            rows.push(to_row(p));
        }
    }

    MODEL.with(|m| {
        if let Some(model) = m.borrow().as_ref() {
            model.set_vec(rows);
        }
    });
}

fn header_row(key: &str, label: &str, collapsed: bool, is_custom: bool) -> ProcessRow {
    ProcessRow {
        is_header: true,
        group_key: key.into(),
        collapsed,
        is_custom,
        pid: 0,
        name: label.into(),
        initial: "".into(),
        has_icon: false,
        icon: slint::Image::default(),
        cpu_text: "".into(),
        cpu_value: 0.0,
        mem_text: "".into(),
        disk_text: "".into(),
        status: "".into(),
        exe_path: "".into(),
    }
}

fn to_row(p: &ProcessSample) -> ProcessRow {
    let icon_opt = crate::core::icons::get_exe_icon(&p.exe_path);
    let has_icon = icon_opt.is_some();
    let icon = icon_opt.unwrap_or_default();
    let initial = p
        .name
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "?".into());

    ProcessRow {
        is_header: false,
        group_key: "".into(),
        collapsed: false,
        is_custom: false,
        pid: p.pid as i32,
        name: p.name.clone().into(),
        initial: initial.into(),
        has_icon,
        icon,
        cpu_text: format_percent(p.cpu_percent).into(),
        cpu_value: p.cpu_percent,
        mem_text: format_bytes(p.memory_bytes).into(),
        disk_text: if p.disk_bytes_per_sec > 0 {
            format_rate(p.disk_bytes_per_sec).into()
        } else {
            "0 B/s".into()
        },
        status: match p.status.as_str() {
            "Run" | "Running" => "En ejecución".into(),
            "Sleep" | "Sleeping" => "Inactivo".into(),
            other => other.into(),
        },
        exe_path: p.exe_path.clone().into(),
    }
}
