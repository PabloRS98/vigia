//! Wiring for the Home dashboard page.

use crate::core::cleaner::scan::scan_recommended_bytes;
use crate::core::format::{format_bytes, format_percent};
use crate::core::sampler::{SystemSnapshot, sparkline_area_path, sparkline_line_path};
use crate::core::startup::list_startup_items;
use crate::core::tweaks::engine::{TweakStatus, evaluate_status};
use crate::core::tweaks::load_catalog;
use crate::{AppWindow, HomeState, Nav};
use slint::ComponentHandle;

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
        }
    });
}

pub fn refresh_summary(ui: &AppWindow) {
    // Privacy & startup counts (fast registry reads)
    let catalog = load_catalog();
    let priv_items: Vec<_> = catalog.iter().filter(|t| t.category == "privacy").collect();
    let priv_applied = priv_items
        .iter()
        .filter(|t| evaluate_status(t) == TweakStatus::Applied)
        .count();

    let startup = list_startup_items();
    let enabled = startup.iter().filter(|s| s.enabled).count();

    let st = ui.global::<HomeState>();
    st.set_privacy_text(format!("{priv_applied} / {}", priv_items.len()).into());
    st.set_startup_text(format!("{enabled} habilitados").into());

    // Async quick scan of reclaimable space
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let bytes = scan_recommended_bytes();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<HomeState>()
                    .set_reclaimable_text(format_bytes(bytes).into());
            }
        });
    });
}

pub fn update_metrics(ui: &AppWindow, snap: &SystemSnapshot) {
    if ui.global::<Nav>().get_current_page() != "home" {
        return;
    }
    let st = ui.global::<HomeState>();
    st.set_cpu_text(format_percent(snap.cpu_global).into());
    st.set_cpu_sub(format!("{} núcleos · {} MHz", snap.logical_cores, snap.cpu_freq_mhz).into());
    st.set_cpu_line(sparkline_line_path(&snap.cpu_history).into());
    st.set_cpu_area(sparkline_area_path(&snap.cpu_history).into());

    st.set_mem_text(format_percent(snap.mem_percent).into());
    st.set_mem_sub(
        format!(
            "{} / {}",
            format_bytes(snap.mem_used),
            format_bytes(snap.mem_total)
        )
        .into(),
    );
    st.set_mem_line(sparkline_line_path(&snap.mem_history).into());
    st.set_mem_area(sparkline_area_path(&snap.mem_history).into());

    if let Some(d) = snap
        .disks
        .iter()
        .find(|d| d.mount.to_ascii_uppercase().starts_with('C'))
        .or_else(|| snap.disks.first())
    {
        let used = d.total_bytes.saturating_sub(d.available_bytes);
        let pct = if d.total_bytes > 0 {
            used as f32 / d.total_bytes as f32 * 100.0
        } else {
            0.0
        };
        st.set_disk_text(format_percent(pct).into());
        st.set_disk_sub(
            format!(
                "{} · {} libres",
                d.mount.trim_end_matches('\\'),
                format_bytes(d.available_bytes)
            )
            .into(),
        );
        st.set_disk_line(sparkline_line_path(&d.history).into());
        st.set_disk_area(sparkline_area_path(&d.history).into());
    }
}
