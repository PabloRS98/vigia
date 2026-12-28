//! Wiring for the Performance page.

use crate::core::format::{format_bytes, format_percent, format_rate, format_uptime};
use crate::core::performance::windows_version;
use crate::core::sampler::{SystemSnapshot, sparkline_area_path, sparkline_line_path};
use crate::{AppWindow, Nav, PerfMetricCard, PerfState};
use slint::{Color, ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;

pub fn wire(ui: &AppWindow) {
    let state = ui.global::<PerfState>();
    state.set_windows_version(windows_version().into());

    let weak = ui.as_weak();
    state.on_select_metric(move |id| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<PerfState>().set_selected_id(id);
        }
    });
}

pub fn update(ui: &AppWindow, snap: &SystemSnapshot) {
    if ui.global::<Nav>().get_current_page() != "performance" {
        return;
    }

    let state = ui.global::<PerfState>();
    let selected = state.get_selected_id().to_string();

    let cpu_color = Color::from_rgb_u8(59, 130, 246);
    let cpu_fill = Color::from_argb_u8(48, 59, 130, 246);
    let mem_color = Color::from_rgb_u8(139, 92, 246);
    let mem_fill = Color::from_argb_u8(48, 139, 92, 246);
    let disk_color = Color::from_rgb_u8(34, 197, 94);
    let disk_fill = Color::from_argb_u8(48, 34, 197, 94);
    let net_color = Color::from_rgb_u8(245, 158, 11);
    let net_fill = Color::from_argb_u8(48, 245, 158, 11);

    let cpu_line = sparkline_line_path(&snap.cpu_history);
    let cpu_area = sparkline_area_path(&snap.cpu_history);
    let mem_line = sparkline_line_path(&snap.mem_history);
    let mem_area = sparkline_area_path(&snap.mem_history);
    let net_line = sparkline_line_path(&snap.net.history);
    let net_area = sparkline_area_path(&snap.net.history);

    let mut cards = vec![
        PerfMetricCard {
            id: "cpu".into(),
            title: "CPU".into(),
            subtitle: format!("{} núcleos", snap.logical_cores).into(),
            value_text: format_percent(snap.cpu_global).into(),
            line_path: cpu_line.clone().into(),
            area_path: cpu_area.clone().into(),
            color: cpu_color,
            fill: cpu_fill,
        },
        PerfMetricCard {
            id: "mem".into(),
            title: "Memoria".into(),
            subtitle: format!(
                "{} / {}",
                format_bytes(snap.mem_used),
                format_bytes(snap.mem_total)
            )
            .into(),
            value_text: format_percent(snap.mem_percent).into(),
            line_path: mem_line.clone().into(),
            area_path: mem_area.clone().into(),
            color: mem_color,
            fill: mem_fill,
        },
    ];

    for (i, d) in snap.disks.iter().enumerate() {
        let used = d.total_bytes.saturating_sub(d.available_bytes);
        let pct = if d.total_bytes > 0 {
            used as f32 / d.total_bytes as f32 * 100.0
        } else {
            0.0
        };
        let id = format!("disk-{i}");
        let line = sparkline_line_path(&d.history);
        let area = sparkline_area_path(&d.history);
        cards.push(PerfMetricCard {
            id: id.into(),
            title: format!("Disco {}", d.mount.trim_end_matches('\\')).into(),
            subtitle: format!("L: {} · E: {}", format_rate(d.read_bps), format_rate(d.write_bps))
                .into(),
            value_text: format_percent(pct).into(),
            line_path: line.into(),
            area_path: area.into(),
            color: disk_color,
            fill: disk_fill,
        });
    }

    cards.push(PerfMetricCard {
        id: "net".into(),
        title: "Red".into(),
        subtitle: format!(
            "↓ {} · ↑ {}",
            format_rate(snap.net.rx_bps),
            format_rate(snap.net.tx_bps)
        )
        .into(),
        value_text: format_rate(snap.net.rx_bps.saturating_add(snap.net.tx_bps)).into(),
        line_path: net_line.clone().into(),
        area_path: net_area.clone().into(),
        color: net_color,
        fill: net_fill,
    });

    if let Some(active) = cards.iter().find(|c| c.id.as_str() == selected) {
        state.set_main_title(active.title.clone());
        state.set_main_subtitle(active.subtitle.clone());
        state.set_main_value(active.value_text.clone());
        state.set_main_line(active.line_path.clone());
        state.set_main_area(active.area_path.clone());
        state.set_main_color(active.color);
        state.set_main_fill(active.fill);
    }

    state.set_cards(ModelRc::from(Rc::new(VecModel::from(cards))));
    state.set_cpu_brand(snap.cpu_brand.clone().into());
    state.set_cpu_cores(snap.logical_cores.to_string().into());
    state.set_cpu_freq(format!("{} MHz", snap.cpu_freq_mhz).into());
    state.set_mem_summary(
        format!(
            "{} en uso de {} ({})",
            format_bytes(snap.mem_used),
            format_bytes(snap.mem_total),
            format_percent(snap.mem_percent)
        )
        .into(),
    );
    state.set_uptime_text(format_uptime(snap.uptime_secs).into());
}
