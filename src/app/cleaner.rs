//! Wiring for the Cleaner, Drives and Large Files page.

use crate::core::admin_task::{AdminAction, AdminRequest};
use crate::core::cleaner::clean::clean_categories;
use crate::core::cleaner::duplicates::{default_min_bytes, find_duplicates_with_progress};
use crate::core::cleaner::large_files::scan_large_files_with_progress;
use crate::core::cleaner::rules::{find_rule, rules};
use crate::core::cleaner::scan::{ScanEntry, scan_all};
use crate::core::elevation;
use crate::core::format::format_bytes;
use crate::core::sampler::SystemSnapshot;
use crate::core::winutil::{open_in_explorer_select, recycle};
use crate::{AppWindow, CleanerRow, CleanerState, DriveRow, LargeFileRow, Nav};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    static SCAN: RefCell<Vec<ScanEntry>> = const { RefCell::new(Vec::new()) };
    static CHECKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static LARGE_CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    static DUP_CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    static LARGE_ROOTS: RefCell<Vec<(String, PathBuf)>> = const { RefCell::new(Vec::new()) };
    static DRIVES_MODEL: RefCell<Option<Rc<VecModel<DriveRow>>>> = const { RefCell::new(None) };
    static LARGE_MODEL: RefCell<Option<Rc<VecModel<LargeFileRow>>>> = const { RefCell::new(None) };
    static LAST_DRIVES_SEQ: Cell<u64> = const { Cell::new(0) };
}

pub fn wire(ui: &AppWindow) {
    let drives_model = Rc::new(VecModel::default());
    ui.global::<CleanerState>()
        .set_drives(ModelRc::from(Rc::clone(&drives_model)));
    DRIVES_MODEL.with(|m| *m.borrow_mut() = Some(drives_model));

    let large_model = Rc::new(VecModel::default());
    ui.global::<CleanerState>()
        .set_large_files(ModelRc::from(Rc::clone(&large_model)));
    LARGE_MODEL.with(|m| *m.borrow_mut() = Some(large_model));

    // Seed initial rows from rules (before scanning).
    CHECKED.with(|c| {
        let mut set = c.borrow_mut();
        for r in rules() {
            if r.recommended {
                set.insert(r.id.to_string());
            }
        }
    });
    let initial: Vec<ScanEntry> = rules()
        .iter()
        .map(|r| ScanEntry {
            id: r.id.into(),
            name: r.name.into(),
            description: r.description.into(),
            admin: r.admin,
            recommended: r.recommended,
            bytes: 0,
            file_count: 0,
            size_unknown: true,
            skipped_browser_open: false,
        })
        .collect();
    SCAN.with(|s| *s.borrow_mut() = initial);
    push_rows(ui);

    // Populate drive selector options for Large Files.
    let mut roots: Vec<(String, PathBuf)> = Vec::new();
    let user_profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\"));
    roots.push(("Carpeta de usuario".into(), user_profile));
    for letter in b'C'..=b'Z' {
        let drive = format!("{}:\\", letter as char);
        let p = PathBuf::from(&drive);
        if p.exists() {
            roots.push((format!("Unidad {}:", letter as char), p));
        }
    }
    let labels: Vec<slint::SharedString> = roots.iter().map(|(l, _)| l.clone().into()).collect();
    LARGE_ROOTS.with(|r| *r.borrow_mut() = roots);
    ui.global::<CleanerState>()
        .set_large_roots(ModelRc::from(Rc::new(VecModel::from(labels))));

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_select_large_root(move |idx| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<CleanerState>().set_selected_root_index(idx);
        }
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_switch_tab(move |tab| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<CleanerState>().set_active_tab(tab);
        }
    });

    ui.global::<CleanerState>().on_open_cleanmgr(|| {
        let _ = std::process::Command::new("cleanmgr.exe").spawn();
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_toggle_row(move |id, checked| {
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
    ui.global::<CleanerState>().on_analyze(move || {
        let Some(ui) = weak.upgrade() else { return };
        let st = ui.global::<CleanerState>();
        st.set_scanning(true);
        st.set_status_text("Analizando archivos temporales y cachés…".into());

        let weak_bg = ui.as_weak();
        std::thread::spawn(move || {
            let entries = scan_all();
            let total: u64 = entries.iter().map(|e| e.bytes).sum();
            let files: u64 = entries.iter().map(|e| e.file_count).sum();
            let _ = slint::invoke_from_event_loop(move || {
                SCAN.with(|s| *s.borrow_mut() = entries);
                if let Some(ui) = weak_bg.upgrade() {
                    let st = ui.global::<CleanerState>();
                    st.set_scanning(false);
                    st.set_status_text(
                        format!(
                            "Análisis completado: {} en {} elementos",
                            format_bytes(total),
                            files
                        )
                        .into(),
                    );
                    push_rows(&ui);
                }
            });
        });
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_clean_selected(move || {
        let Some(ui) = weak.upgrade() else { return };
        let selected: Vec<String> = CHECKED.with(|c| c.borrow().iter().cloned().collect());
        if selected.is_empty() {
            crate::app::show_toast(&ui, "info", "No hay categorías seleccionadas");
            return;
        }
        let count = selected.len();
        crate::app::ask_confirm(
            &ui,
            "Confirmar limpieza",
            &format!("¿Deseas limpiar las {count} categorías seleccionadas?"),
            "Limpiar",
            true,
            move |ui| {
                let user_ids: Vec<String> = selected
                    .iter()
                    .filter(|id| find_rule(id).map(|r| !r.admin).unwrap_or(false))
                    .cloned()
                    .collect();
                let admin_ids: Vec<String> = selected
                    .iter()
                    .filter(|id| find_rule(id).map(|r| r.admin).unwrap_or(false))
                    .cloned()
                    .collect();

                ui.global::<CleanerState>().set_cleaning(true);
                ui.global::<CleanerState>()
                    .set_status_text("Limpiando categorías seleccionadas…".into());

                let weak_bg = ui.as_weak();
                std::thread::spawn(move || {
                    let mut freed = 0u64;
                    let mut skipped = 0u64;
                    let mut msg_extra = String::new();

                    if !user_ids.is_empty() {
                        let s = clean_categories(&user_ids);
                        freed = freed.saturating_add(s.bytes_freed);
                        skipped = skipped.saturating_add(s.skipped);
                    }
                    if !admin_ids.is_empty() {
                        let req = AdminRequest {
                            actions: vec![AdminAction::Clean {
                                category_ids: admin_ids,
                            }],
                        };
                        match elevation::run_elevated(&req) {
                            Ok(resp) => {
                                if let Some(r) = resp.results.first() {
                                    msg_extra = format!(" · {}", r.message);
                                }
                            }
                            Err(e) => {
                                msg_extra = format!(" · Admin: {e}");
                            }
                        }
                    }

                    let entries = scan_all();
                    let _ = slint::invoke_from_event_loop(move || {
                        SCAN.with(|s| *s.borrow_mut() = entries);
                        if let Some(ui) = weak_bg.upgrade() {
                            let msg = format!(
                                "Liberados {} · {} omitidos{msg_extra}",
                                format_bytes(freed),
                                skipped
                            );
                            let st = ui.global::<CleanerState>();
                            st.set_cleaning(false);
                            st.set_status_text(msg.clone().into());
                            crate::app::show_toast(&ui, "success", &msg);
                            push_rows(&ui);
                        }
                    });
                });
            },
        );
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_cancel_large(move || {
        LARGE_CANCEL.with(|c| {
            if let Some(flag) = c.borrow().as_ref() {
                flag.store(true, Ordering::Relaxed);
            }
        });
        if let Some(ui) = weak.upgrade() {
            ui.global::<CleanerState>()
                .set_large_progress_text("Cancelando búsqueda…".into());
        }
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_scan_large(move || {
        let Some(ui) = weak.upgrade() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        LARGE_CANCEL.with(|c| {
            if let Some(prev) = c.borrow_mut().replace(Arc::clone(&cancel)) {
                prev.store(true, Ordering::Relaxed);
            }
        });

        let st = ui.global::<CleanerState>();
        st.set_scanning_large(true);
        let idx = st.get_selected_root_index() as usize;
        let (label, root) = LARGE_ROOTS.with(|r| {
            r.borrow()
                .get(idx)
                .cloned()
                .unwrap_or_else(|| ("C:\\".into(), PathBuf::from("C:\\")))
        });
        st.set_large_progress_text(
            format!("Iniciando búsqueda (> 100 MB) en {label} ({})…", root.display()).into(),
        );

        let weak_bg = ui.as_weak();
        let weak_prog = ui.as_weak();
        std::thread::spawn(move || {
            let (files, total_scanned, cancelled) =
                scan_large_files_with_progress(&root, cancel, move |p| {
                    let msg = format!(
                        "{} archivos analizados · {} encontrados · {:.1} s · {}",
                        p.files_scanned, p.matches_found, p.elapsed_secs, p.current_dir
                    );
                    let w = weak_prog.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<CleanerState>()
                                .set_large_progress_text(msg.into());
                        }
                    });
                });
            let _ = slint::invoke_from_event_loop(move || {
                LARGE_CANCEL.with(|c| *c.borrow_mut() = None);
                if let Some(ui) = weak_bg.upgrade() {
                    let count = files.len();
                    let rows: Vec<LargeFileRow> = files
                        .into_iter()
                        .map(|f| LargeFileRow {
                            name: f.name.into(),
                            path: f.path.into(),
                            size_text: format_bytes(f.bytes).into(),
                        })
                        .collect();
                    let st = ui.global::<CleanerState>();
                    st.set_scanning_large(false);
                    st.set_large_progress_text(
                        if cancelled {
                            format!("Búsqueda cancelada ({total_scanned} analizados, {count} mostrados)")
                        } else {
                            format!("Completado: {total_scanned} archivos analizados · {count} mayores de 100 MB")
                        }
                        .into(),
                    );
                    LARGE_MODEL.with(|m| {
                        if let Some(model) = m.borrow().as_ref() {
                            model.set_vec(rows);
                        }
                    });
                }
            });
        });
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_cancel_dups(move || {
        DUP_CANCEL.with(|c| {
            if let Some(flag) = c.borrow().as_ref() {
                flag.store(true, Ordering::Relaxed);
            }
        });
        if let Some(ui) = weak.upgrade() {
            ui.global::<CleanerState>()
                .set_dups_progress_text("Cancelando búsqueda de duplicados…".into());
        }
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_scan_dups(move || {
        let Some(ui) = weak.upgrade() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        DUP_CANCEL.with(|c| {
            if let Some(prev) = c.borrow_mut().replace(Arc::clone(&cancel)) {
                prev.store(true, Ordering::Relaxed);
            }
        });

        let st = ui.global::<CleanerState>();
        st.set_scanning_dups(true);
        let idx = st.get_selected_root_index() as usize;
        let (label, root) = LARGE_ROOTS.with(|r| {
            r.borrow()
                .get(idx)
                .cloned()
                .unwrap_or_else(|| ("C:\\".into(), PathBuf::from("C:\\")))
        });
        st.set_dups_progress_text(
            format!("Buscando duplicados (≥ 1 MB) en {label} ({})…", root.display()).into(),
        );

        let weak_bg = ui.as_weak();
        let weak_prog = ui.as_weak();
        std::thread::spawn(move || {
            let (groups, scanned, cancelled) = find_duplicates_with_progress(
                &root,
                default_min_bytes(),
                cancel,
                move |p| {
                    let msg = format!(
                        "{} archivos analizados · {} grupos duplicados · {:.1} s",
                        p.files_scanned, p.groups_found, p.elapsed_secs
                    );
                    let w = weak_prog.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<CleanerState>()
                                .set_dups_progress_text(msg.into());
                        }
                    });
                },
            );
            let _ = slint::invoke_from_event_loop(move || {
                DUP_CANCEL.with(|c| *c.borrow_mut() = None);
                if let Some(ui) = weak_bg.upgrade() {
                    let group_count = groups.len();
                    let mut rows = Vec::new();
                    for (gi, g) in groups.into_iter().take(100).enumerate() {
                        for p in g.paths {
                            let fname = p
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_string();
                            rows.push(LargeFileRow {
                                name: format!("[Grupo {}] {fname}", gi + 1).into(),
                                path: p.to_string_lossy().to_string().into(),
                                size_text: format_bytes(g.bytes_each).into(),
                            });
                        }
                    }
                    let st = ui.global::<CleanerState>();
                    st.set_scanning_dups(false);
                    st.set_dups_progress_text(
                        if cancelled {
                            format!("Cancelado ({scanned} archivos, {group_count} grupos)")
                        } else {
                            format!("Completado: {scanned} archivos analizados · {group_count} grupos duplicados")
                        }
                        .into(),
                    );
                    st.set_dup_files(ModelRc::from(Rc::new(VecModel::from(rows))));
                }
            });
        });
    });

    let weak = ui.as_weak();
    ui.global::<CleanerState>()
        .on_open_large_location(move |path| {
            if let Some(ui) = weak.upgrade()
                && let Err(e) = open_in_explorer_select(Path::new(path.as_str())) {
                    crate::app::show_toast(&ui, "error", &e.to_string());
                }
        });

    let weak = ui.as_weak();
    ui.global::<CleanerState>().on_recycle_large(move |path| {
        if let Some(ui) = weak.upgrade() {
            match recycle(&[path.to_string()]) {
                Ok(()) => {
                    LARGE_MODEL.with(|m| {
                        if let Some(model) = m.borrow().as_ref() {
                            let mut idx = 0;
                            while idx < model.row_count() {
                                if let Some(row) = model.row_data(idx)
                                    && row.path == path
                                {
                                    model.remove(idx);
                                } else {
                                    idx += 1;
                                }
                            }
                        }
                    });
                    crate::app::show_toast(&ui, "success", "Archivo enviado a la Papelera");
                }
                Err(e) => crate::app::show_toast(&ui, "error", &e.to_string()),
            }
        }
    });
}

pub fn update_drives(ui: &AppWindow, snap: &SystemSnapshot) {
    if ui.global::<Nav>().get_current_page() != "cleaner" {
        return;
    }
    if snap.seq == LAST_DRIVES_SEQ.with(|s| s.get()) {
        return;
    }
    LAST_DRIVES_SEQ.with(|s| s.set(snap.seq));
    let rows: Vec<DriveRow> = snap
        .disks
        .iter()
        .map(|d| {
            let used = d.total_bytes.saturating_sub(d.available_bytes);
            let pct = if d.total_bytes > 0 {
                used as f32 / d.total_bytes as f32 * 100.0
            } else {
                0.0
            };
            DriveRow {
                name: d.name.clone().into(),
                mount: d.mount.clone().into(),
                used_text: format_bytes(used).into(),
                free_text: format_bytes(d.available_bytes).into(),
                total_text: format_bytes(d.total_bytes).into(),
                percent: pct,
            }
        })
        .collect();
    DRIVES_MODEL.with(|m| {
        if let Some(model) = m.borrow().as_ref() {
            model.set_vec(rows);
        }
    });
}

fn push_rows(ui: &AppWindow) {
    let (rows, selected_bytes) = SCAN.with(|s| {
        CHECKED.with(|c| {
            let checked = c.borrow();
            let mut sel = 0u64;
            let list: Vec<CleanerRow> = s
                .borrow()
                .iter()
                .map(|e| {
                    let is_chk = checked.contains(&e.id) && !e.skipped_browser_open;
                    if is_chk {
                        sel = sel.saturating_add(e.bytes);
                    }
                    CleanerRow {
                        id: e.id.clone().into(),
                        name: e.name.clone().into(),
                        description: e.description.clone().into(),
                        size_text: if e.skipped_browser_open {
                            "Omitido".into()
                        } else if e.size_unknown {
                            "—".into()
                        } else {
                            format_bytes(e.bytes).into()
                        },
                        count_text: if e.skipped_browser_open || e.size_unknown {
                            "".into()
                        } else {
                            format!("{} elementos", e.file_count).into()
                        },
                        admin: e.admin,
                        checked: is_chk,
                        browser_open: e.skipped_browser_open,
                    }
                })
                .collect();
            (list, sel)
        })
    });
    let st = ui.global::<CleanerState>();
    st.set_total_selected_text(format_bytes(selected_bytes).into());
    st.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}
