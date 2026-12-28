//! Wiring for the Processes page with collapsible & custom user groups.

use crate::core::format::{format_bytes, format_percent, format_rate};
use crate::core::processes::{ProcessGroup, classify, kill_process, visible_app_pids};
use crate::core::sampler::{ProcessSample, SystemSnapshot};
use crate::core::settings::{CustomProcessGroup, Settings};
use crate::core::winutil::{open_in_explorer_select, shell_properties};
use crate::{AppWindow, Nav, ProcessRow, ProcessesState};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

thread_local! {
    static COLLAPSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub fn wire(ui: &AppWindow) {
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
        }
    });

    state.on_toggle_group_collapse(move |key| {
        COLLAPSED.with(|c| {
            let mut set = c.borrow_mut();
            if !set.remove(key.as_str()) {
                set.insert(key.to_string());
            }
        });
    });

    let weak = ui.as_weak();
    state.on_add_custom_group(move |name, pattern| {
        let n = name.trim().to_string();
        let p = pattern.trim().to_string();
        if n.is_empty() || p.is_empty() {
            return;
        }
        let mut s = Settings::load();
        s.custom_process_groups.push(CustomProcessGroup { name: n.clone(), pattern: p });
        let _ = s.save();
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
        }
    });

    let weak = ui.as_weak();
    state.on_kill_selected(move |_tree| {
        let Some(ui) = weak.upgrade() else { return };
        let pid = ui.global::<ProcessesState>().get_selected_pid();
        if pid <= 0 {
            return;
        }
        match kill_process(pid as u32) {
            Ok(()) => crate::app::show_toast(&ui, "success", "Proceso finalizado"),
            Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
        }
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
                name.replace(' ', "+")
            );
            let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
        }
    });
}

pub fn update(ui: &AppWindow, snap: &SystemSnapshot) {
    let nav = ui.global::<Nav>();
    if nav.get_current_page() != "processes" {
        return;
    }

    let state = ui.global::<ProcessesState>();
    let query = nav.get_search_query().to_string().to_lowercase();
    let grouped = state.get_group_by_type();
    let sort_col = state.get_sort_col().to_string();
    let sort_desc = state.get_sort_desc();

    let mut filtered: Vec<&ProcessSample> = snap
        .processes
        .iter()
        .filter(|p| {
            query.is_empty()
                || p.name.to_lowercase().contains(&query)
                || p.pid.to_string().contains(&query)
        })
        .collect();

    state.set_total_count(filtered.len() as i32);

    let sort_fn = |a: &&ProcessSample, b: &&ProcessSample| {
        let ord = match sort_col.as_str() {
            "name" => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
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
        let custom_groups = Settings::load().custom_process_groups;
        let mut claimed_pids: HashSet<u32> = HashSet::new();

        COLLAPSED.with(|c| {
            let collapsed = c.borrow();

            // 1) Custom user-defined groups first
            for g in &custom_groups {
                let pat = g.pattern.to_ascii_lowercase();
                let mut items: Vec<&ProcessSample> = filtered
                    .iter()
                    .copied()
                    .filter(|p| {
                        !claimed_pids.contains(&p.pid)
                            && (p.name.to_ascii_lowercase().contains(&pat)
                                || p.exe_path.to_ascii_lowercase().contains(&pat))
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

            // 2) Standard Windows groups
            let app_pids = visible_app_pids();
            let sys_root = std::env::var("SystemRoot")
                .unwrap_or_default()
                .to_ascii_lowercase();

            for (group, key) in [
                (ProcessGroup::Apps, "sys:apps"),
                (ProcessGroup::Background, "sys:bg"),
                (ProcessGroup::Windows, "sys:win"),
            ] {
                let mut items: Vec<&ProcessSample> = filtered
                    .iter()
                    .copied()
                    .filter(|p| {
                        !claimed_pids.contains(&p.pid)
                            && classify(p, &app_pids, &sys_root) == group
                    })
                    .collect();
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
    } else {
        filtered.sort_by(sort_fn);
        for p in filtered {
            rows.push(to_row(p));
        }
    }

    state.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

fn header_row(key: &str, label: &str, collapsed: bool, is_custom: bool) -> ProcessRow {
    ProcessRow {
        is_header: true,
        group_key: key.into(),
        collapsed,
        is_custom,
        pid: 0,
        name: label.into(),
        cpu_text: "".into(),
        cpu_value: 0.0,
        mem_text: "".into(),
        disk_text: "".into(),
        status: "".into(),
        exe_path: "".into(),
    }
}

fn to_row(p: &ProcessSample) -> ProcessRow {
    ProcessRow {
        is_header: false,
        group_key: "".into(),
        collapsed: false,
        is_custom: false,
        pid: p.pid as i32,
        name: p.name.clone().into(),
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
