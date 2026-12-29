//! Wiring for the Home dashboard page with smooth animated donut gauges.

use crate::core::cleaner::scan::scan_recommended_bytes;
use crate::core::format::{format_bytes, format_percent};
use crate::core::gauge::donut_arc_path;
use crate::core::sampler::SystemSnapshot;
use crate::core::startup::list_startup_items;
use crate::core::tweaks::engine::{TweakStatus, evaluate_status};
use crate::core::tweaks::load_catalog;
use crate::{AppWindow, HomeState, Nav};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

static SCAN_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct GaugeAnim {
    target_cpu: f32,
    disp_cpu: f32,
    painted_cpu: f32,
    target_mem: f32,
    disp_mem: f32,
    painted_mem: f32,
    target_disk: f32,
    disp_disk: f32,
    painted_disk: f32,
}

thread_local! {
    static ANIM: RefCell<GaugeAnim> = RefCell::new(GaugeAnim::default());
    static LAST_SEQ: Cell<u64> = const { Cell::new(0) };
}

pub fn wire(ui: &AppWindow) {
    let weak = ui.as_weak();
    ui.global::<HomeState>().on_go_to(move |page| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Nav>().invoke_navigate(page);
        }
    });

    let weak = ui.as_weak();
    ui.global::<HomeState>().on_one_click_optimize(move || {
        if let Some(ui) = weak.upgrade() {
            crate::app::tweaks::apply_recommended_privacy(&ui);
            let user_ids: Vec<String> = crate::core::cleaner::rules::rules()
                .iter()
                .filter(|r| r.recommended && !r.admin)
                .map(|r| r.id.to_string())
                .collect();
            if !user_ids.is_empty() {
                let weak_bg = ui.as_weak();
                std::thread::spawn(move || {
                    let s = crate::core::cleaner::clean::clean_categories(&user_ids);
                    let freed = format_bytes(s.bytes_freed);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak_bg.upgrade() {
                            crate::app::show_toast(
                                &ui,
                                "success",
                                &format!("Limpieza rápida completada: {freed} liberados"),
                            );
                            refresh_summary(&ui);
                        }
                    });
                });
            }
        }
    });
}

pub fn refresh_summary(ui: &AppWindow) {
    if SCAN_RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let catalog = load_catalog();
        let priv_items: Vec<_> = catalog.iter().filter(|t| t.category == "privacy").collect();
        let priv_applied = priv_items
            .iter()
            .filter(|t| evaluate_status(t) == TweakStatus::Applied)
            .count();
        let priv_total = priv_items.len();

        let startup = list_startup_items();
        let enabled = startup.iter().filter(|s| s.enabled).count();

        let bytes = scan_recommended_bytes();
        SCAN_RUNNING.store(false, Ordering::Release);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                let st = ui.global::<HomeState>();
                st.set_privacy_text(format!("{priv_applied} / {priv_total}").into());
                st.set_startup_text(format!("{enabled} habilitados").into());
                st.set_reclaimable_text(format_bytes(bytes).into());
            }
        });
    });
}

pub fn update_metrics(ui: &AppWindow, snap: &SystemSnapshot) {
    if ui.global::<Nav>().get_current_page() != "home" {
        return;
    }
    if snap.seq == LAST_SEQ.with(|s| s.get()) {
        return;
    }
    LAST_SEQ.with(|s| s.set(snap.seq));
    let disk_pct = snap
        .disks
        .iter()
        .find(|d| d.mount.to_ascii_uppercase().starts_with('C'))
        .or_else(|| snap.disks.first())
        .map(|d| {
            let used = d.total_bytes.saturating_sub(d.available_bytes);
            if d.total_bytes > 0 {
                used as f32 / d.total_bytes as f32 * 100.0
            } else {
                0.0
            }
        })
        .unwrap_or(0.0);

    ANIM.with(|c| {
        let mut a = c.borrow_mut();
        a.target_cpu = snap.cpu_global;
        a.target_mem = snap.mem_percent;
        a.target_disk = disk_pct;
        // First snap jumps immediately so snapshots/first paint aren't stuck at 0%.
        if a.disp_cpu == 0.0 && a.disp_mem == 0.0 && a.disp_disk == 0.0 {
            a.disp_cpu = a.target_cpu;
            a.disp_mem = a.target_mem;
            a.disp_disk = a.target_disk;
        }
    });

    let st = ui.global::<HomeState>();
    st.set_cpu_sub(format!("{} núcleos · {} MHz", snap.logical_cores, snap.cpu_freq_mhz).into());
    st.set_mem_sub(
        format!(
            "{} / {}",
            format_bytes(snap.mem_used),
            format_bytes(snap.mem_total)
        )
        .into(),
    );
    if let Some(d) = snap
        .disks
        .iter()
        .find(|d| d.mount.to_ascii_uppercase().starts_with('C'))
        .or_else(|| snap.disks.first())
    {
        st.set_disk_sub(
            format!(
                "{} · {} libres",
                d.mount.trim_end_matches('\\'),
                format_bytes(d.available_bytes)
            )
            .into(),
        );
    }

    push_gauges(ui);
}

/// Called on the 33ms animation timer; only updates UI while values are still easing.
pub fn tick_animation(ui: &AppWindow) {
    if ui.global::<Nav>().get_current_page() != "home" {
        return;
    }
    let changed = ANIM.with(|c| {
        let mut a = c.borrow_mut();
        let (tc, tm, td) = (a.target_cpu, a.target_mem, a.target_disk);
        let c1 = ease(&mut a.disp_cpu, tc);
        let c2 = ease(&mut a.disp_mem, tm);
        let c3 = ease(&mut a.disp_disk, td);
        c1 || c2 || c3
    });
    if changed {
        push_gauges(ui);
    }
}

fn ease(disp: &mut f32, target: f32) -> bool {
    let diff = target - *disp;
    if diff.abs() > 0.08 {
        *disp += diff * 0.16;
        true
    } else if (*disp - target).abs() > f32::EPSILON {
        *disp = target;
        true
    } else {
        false
    }
}

fn push_gauges(ui: &AppWindow) {
    let (u_cpu, cpu, u_mem, mem, u_disk, disk) = ANIM.with(|c| {
        let mut a = c.borrow_mut();
        let uc = (a.disp_cpu - a.painted_cpu).abs() >= 0.1 || a.painted_cpu == 0.0;
        let um = (a.disp_mem - a.painted_mem).abs() >= 0.1 || a.painted_mem == 0.0;
        let ud = (a.disp_disk - a.painted_disk).abs() >= 0.1 || a.painted_disk == 0.0;
        if uc {
            a.painted_cpu = a.disp_cpu;
        }
        if um {
            a.painted_mem = a.disp_mem;
        }
        if ud {
            a.painted_disk = a.disp_disk;
        }
        (uc, a.disp_cpu, um, a.disp_mem, ud, a.disp_disk)
    });
    let st = ui.global::<HomeState>();
    if u_cpu {
        st.set_cpu_text(format_percent(cpu).into());
        st.set_cpu_arc(donut_arc_path(cpu).into());
    }
    if u_mem {
        st.set_mem_text(format_percent(mem).into());
        st.set_mem_arc(donut_arc_path(mem).into());
    }
    if u_disk {
        st.set_disk_text(format_percent(disk).into());
        st.set_disk_arc(donut_arc_path(disk).into());
    }
}
