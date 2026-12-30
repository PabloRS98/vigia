//! Wiring for the Performance page with 60s / 1h / 24h history and contextual hardware info.

use crate::core::alerts::{AlertMonitor, AlertThresholds};
use crate::core::format::{format_bytes, format_percent, format_rate, format_uptime};
use crate::core::hardware::ram_hardware_info;
use crate::core::performance::{cpu_arch, try_read_cpu_temp_celsius, windows_version};
use crate::core::sampler::{SystemSnapshot, sparkline_area_path, sparkline_line_path};
use crate::core::smart::{DiskHealth, query_disk_health};
use crate::{AppWindow, InfoEntry, Nav, PerfMetricCard, PerfState};
use slint::{Color, ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static ALERTS_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_alerts_enabled(enabled: bool) {
    ALERTS_ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        ALERT_MONITOR.with(|m| m.borrow_mut().reset_streaks());
    }
}

#[derive(Default)]
struct PerfAnim {
    series: Vec<f32>,
    target_last: f32,
    disp_last: f32,
    active_live: bool,
}

thread_local! {
    static PERF_ANIM: RefCell<PerfAnim> = RefCell::new(PerfAnim::default());
    static ALERT_MONITOR: RefCell<AlertMonitor> = RefCell::new(AlertMonitor::new(AlertThresholds::default()));
    static CARDS_MODEL: RefCell<Option<Rc<VecModel<PerfMetricCard>>>> = const { RefCell::new(None) };
    static INFO_MODEL: RefCell<Option<Rc<VecModel<InfoEntry>>>> = const { RefCell::new(None) };
    static LAST_SEQ: Cell<u64> = const { Cell::new(0) };
    static LAST_ALERT_SEQ: Cell<u64> = const { Cell::new(0) };
    static DIRTY: Cell<bool> = const { Cell::new(true) };
}

/// Smoothly eases the rightmost point of the live Performance chart at ~30 fps.
pub fn tick_animation(ui: &AppWindow) {
    if ui.global::<Nav>().get_current_page() != "performance" {
        return;
    }
    let updated = PERF_ANIM.with(|c| {
        let mut a = c.borrow_mut();
        if !a.active_live || a.series.len() < 2 {
            return None;
        }
        let diff = a.target_last - a.disp_last;
        if diff.abs() <= 0.08 {
            return None;
        }
        a.disp_last += diff * 0.18;
        let last_idx = a.series.len() - 1;
        a.series[last_idx] = a.disp_last;
        Some((
            sparkline_line_path(&a.series),
            sparkline_area_path(&a.series),
        ))
    });
    if let Some((line, area)) = updated {
        let st = ui.global::<PerfState>();
        st.set_main_line(line.into());
        st.set_main_area(area.into());
    }
}

struct TimedCache<T> {
    value: T,
    updated_at: Option<Instant>,
    ttl: Duration,
    generation: u64,
    in_flight: bool,
}

struct InFlightReset<'a, T>(&'a Mutex<TimedCache<T>>);

impl<T> Drop for InFlightReset<'_, T> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.lock() {
            g.in_flight = false;
        }
    }
}

fn cached_temp() -> (Option<f32>, u64) {
    static TEMP: OnceLock<Mutex<TimedCache<Option<f32>>>> = OnceLock::new();
    let m = TEMP.get_or_init(|| {
        Mutex::new(TimedCache {
            value: None,
            updated_at: None,
            ttl: Duration::from_secs(60),
            generation: 0,
            in_flight: false,
        })
    });
    let mut should_spawn = false;
    let out = if let Ok(mut g) = m.lock() {
        let stale = g.updated_at.is_none_or(|t| t.elapsed() >= g.ttl);
        if stale && !g.in_flight {
            g.in_flight = true;
            should_spawn = true;
        }
        (g.value, g.generation)
    } else {
        (None, 0)
    };
    if should_spawn {
        std::thread::spawn(|| {
            let Some(m) = TEMP.get() else { return };
            let _reset = InFlightReset(m);
            let t = try_read_cpu_temp_celsius();
            if let Ok(mut g) = m.lock() {
                // Back off aggressively (10 min) when ACPI temp is unavailable in Ring-3.
                g.ttl = if t.is_some() {
                    Duration::from_secs(60)
                } else {
                    Duration::from_secs(600)
                };
                g.value = t;
                g.generation = g.generation.saturating_add(1);
                g.updated_at = Some(Instant::now());
            }
        });
    }
    out
}

fn cached_smart() -> Arc<[DiskHealth]> {
    static SMART: OnceLock<Mutex<TimedCache<Arc<[DiskHealth]>>>> = OnceLock::new();
    let m = SMART.get_or_init(|| {
        Mutex::new(TimedCache {
            value: Arc::from([]),
            updated_at: None,
            ttl: Duration::from_secs(300),
            generation: 0,
            in_flight: false,
        })
    });
    let mut should_spawn = false;
    let val = if let Ok(mut g) = m.lock() {
        let stale = g.updated_at.is_none_or(|t| t.elapsed() >= g.ttl);
        if stale && !g.in_flight {
            g.in_flight = true;
            should_spawn = true;
        }
        Arc::clone(&g.value)
    } else {
        Arc::from([])
    };
    if should_spawn {
        std::thread::spawn(|| {
            let Some(m) = SMART.get() else { return };
            let _reset = InFlightReset(m);
            let disks: Arc<[DiskHealth]> = query_disk_health().into();
            if let Ok(mut g) = m.lock() {
                g.value = disks;
                g.generation = g.generation.saturating_add(1);
                g.updated_at = Some(Instant::now());
            }
        });
    }
    val
}

pub fn wire(ui: &AppWindow) {
    let cards_model = Rc::new(VecModel::default());
    let info_model = Rc::new(VecModel::default());
    let st = ui.global::<PerfState>();
    st.set_cards(ModelRc::from(Rc::clone(&cards_model)));
    st.set_info_rows(ModelRc::from(Rc::clone(&info_model)));
    CARDS_MODEL.with(|m| *m.borrow_mut() = Some(cards_model));
    INFO_MODEL.with(|m| *m.borrow_mut() = Some(info_model));

    let weak = ui.as_weak();
    st.on_select_metric(move |id| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<PerfState>().set_selected_id(id);
            DIRTY.with(|d| d.set(true));
        }
    });

    let weak = ui.as_weak();
    ui.global::<PerfState>().on_select_range(move |range| {
        if let Some(ui) = weak.upgrade() {
            ui.global::<PerfState>().set_time_range(range);
            DIRTY.with(|d| d.set(true));
        }
    });
}

pub fn update(ui: &AppWindow, snap: &SystemSnapshot) {
    // Evaluate opt-in zero-fatigue alerts even when Performance page is not focused.
    if ALERTS_ENABLED.load(Ordering::Relaxed) && snap.seq != LAST_ALERT_SEQ.with(|s| s.get()) {
        LAST_ALERT_SEQ.with(|s| s.set(snap.seq));
        let (temp, temp_gen) = cached_temp();
        let smart = cached_smart();
        let events = ALERT_MONITOR.with(|m| {
            m.borrow_mut().evaluate(
                Instant::now(),
                snap.cpu_global,
                snap.mem_percent,
                temp,
                temp_gen,
                &smart,
            )
        });
        if !events.is_empty() {
            for ev in &events {
                crate::core::logging::log_line("ALERT", &format!("[{}] {}", ev.kind.as_str(), ev.message));
            }
            let combined = events
                .iter()
                .map(|e| e.message.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            crate::app::show_toast(ui, "warning", &combined);
        }
    }

    if ui.global::<Nav>().get_current_page() != "performance" {
        return;
    }

    let dirty = DIRTY.with(|d| d.replace(false));
    if !dirty && snap.seq == LAST_SEQ.with(|s| s.get()) {
        return;
    }
    LAST_SEQ.with(|s| s.set(snap.seq));

    let state = ui.global::<PerfState>();
    let selected = state.get_selected_id().to_string();
    let range = state.get_time_range().to_string();

    let cpu_color = Color::from_rgb_u8(59, 130, 246);
    let cpu_fill = Color::from_argb_u8(48, 59, 130, 246);
    let mem_color = Color::from_rgb_u8(139, 92, 246);
    let mem_fill = Color::from_argb_u8(48, 139, 92, 246);
    let disk_color = Color::from_rgb_u8(34, 197, 94);
    let disk_fill = Color::from_argb_u8(48, 34, 197, 94);
    let net_color = Color::from_rgb_u8(245, 158, 11);
    let net_fill = Color::from_argb_u8(48, 245, 158, 11);

    let mut cards = vec![
        PerfMetricCard {
            id: "cpu".into(),
            title: "CPU".into(),
            subtitle: format!("{} núcleos", snap.logical_cores).into(),
            value_text: format_percent(snap.cpu_global).into(),
            line_path: sparkline_line_path(&snap.cpu_history).into(),
            area_path: sparkline_area_path(&snap.cpu_history).into(),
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
            line_path: sparkline_line_path(&snap.mem_history).into(),
            area_path: sparkline_area_path(&snap.mem_history).into(),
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
        cards.push(PerfMetricCard {
            id: format!("disk-{i}").into(),
            title: format!("Disco {}", d.mount.trim_end_matches('\\')).into(),
            subtitle: format!("L: {} · E: {}", format_rate(d.read_bps), format_rate(d.write_bps))
                .into(),
            value_text: format_percent(pct).into(),
            line_path: sparkline_line_path(&d.history).into(),
            area_path: sparkline_area_path(&d.history).into(),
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
        line_path: sparkline_line_path(&snap.net.history).into(),
        area_path: sparkline_area_path(&snap.net.history).into(),
        color: net_color,
        fill: net_fill,
    });

    if let Some(ref g) = snap.gpu {
        let gpu_color = Color::from_rgb_u8(236, 72, 153);
        let gpu_fill = Color::from_argb_u8(48, 236, 72, 153);
        let temp_txt = g
            .temp_celsius
            .map(|t| format!("{t} °C"))
            .unwrap_or_else(|| "—".into());
        cards.push(PerfMetricCard {
            id: "gpu".into(),
            title: "GPU".into(),
            subtitle: format!("{} · {}", temp_txt, format_bytes(g.mem_used_bytes)).into(),
            value_text: format_percent(g.utilization_pct).into(),
            line_path: sparkline_line_path(&snap.gpu_history).into(),
            area_path: sparkline_area_path(&snap.gpu_history).into(),
            color: gpu_color,
            fill: gpu_fill,
        });
    }

    if let Some(active) = cards.iter().find(|c| c.id.as_str() == selected) {
        state.set_main_title(active.title.clone());
        state.set_main_subtitle(active.subtitle.clone());
        state.set_main_value(active.value_text.clone());
        state.set_main_color(active.color);
        state.set_main_fill(active.fill);

        let series: Option<&[f32]> = match (selected.as_str(), range.as_str()) {
            ("cpu", "hour") => Some(&snap.hour_cpu),
            ("cpu", "day") => Some(&snap.day_cpu),
            ("mem", "hour") => Some(&snap.hour_mem),
            ("mem", "day") => Some(&snap.day_mem),
            ("net", "hour") => Some(&snap.hour_net),
            ("net", "day") => Some(&snap.day_net),
            _ => None,
        };
        if let Some(s) = series
            && s.len() >= 2
        {
            PERF_ANIM.with(|c| c.borrow_mut().active_live = false);
            state.set_main_line(sparkline_line_path(s).into());
            state.set_main_area(sparkline_area_path(s).into());
        } else {
            let raw_series: &[f32] = match selected.as_str() {
                "cpu" => &snap.cpu_history,
                "mem" => &snap.mem_history,
                "net" => &snap.net.history,
                "gpu" => &snap.gpu_history,
                other => other
                    .strip_prefix("disk-")
                    .and_then(|idx| idx.parse::<usize>().ok())
                    .and_then(|i| snap.disks.get(i))
                    .map(|d| d.history.as_slice())
                    .unwrap_or(&[]),
            };
            if raw_series.len() >= 2 {
                PERF_ANIM.with(|c| {
                    let mut a = c.borrow_mut();
                    let target = *raw_series.last().unwrap_or(&0.0);
                    if a.disp_last == 0.0 && a.target_last == 0.0 {
                        a.disp_last = target;
                    }
                    a.target_last = target;
                    a.series = raw_series.to_vec();
                    let last_idx = a.series.len() - 1;
                    a.series[last_idx] = a.disp_last;
                    a.active_live = true;
                });
            }
            state.set_main_line(active.line_path.clone());
            state.set_main_area(active.area_path.clone());
        }
    }

    // Contextual info panel based on selected metric
    let (info_title, info_rows) = build_info(&selected, snap);
    state.set_info_title(info_title.into());
    INFO_MODEL.with(|m| {
        if let Some(model) = m.borrow().as_ref() {
            model.set_vec(info_rows);
        }
    });
    CARDS_MODEL.with(|m| {
        if let Some(model) = m.borrow().as_ref() {
            model.set_vec(cards);
        }
    });
}

fn entry(label: &str, value: String) -> InfoEntry {
    InfoEntry {
        label: label.into(),
        value: value.into(),
    }
}

fn build_info(selected: &str, snap: &SystemSnapshot) -> (&'static str, Vec<InfoEntry>) {
    if selected == "gpu"
        && let Some(ref g) = snap.gpu
    {
        return (
            "Detalles de GPU (NVML Ring-3)",
            vec![
                entry("Modelo", g.name.clone()),
                entry("Uso GPU", format_percent(g.utilization_pct)),
                entry(
                    "VRAM",
                    format!(
                        "{} / {}",
                        format_bytes(g.mem_used_bytes),
                        format_bytes(g.mem_total_bytes)
                    ),
                ),
                entry(
                    "Temperatura",
                    g.temp_celsius
                        .map(|t| format!("{t} °C"))
                        .unwrap_or_else(|| "—".into()),
                ),
                entry(
                    "Potencia",
                    g.power_watts
                        .map(|w| format!("{w:.1} W").replace('.', ","))
                        .unwrap_or_else(|| "—".into()),
                ),
                entry(
                    "Ventilador",
                    g.fan_pct
                        .map(|f| format!("{f} %"))
                        .unwrap_or_else(|| "—".into()),
                ),
            ],
        );
    }

    if selected == "mem" {
        let ram = ram_hardware_info();
        let mut rows = vec![
            entry("En uso", format_bytes(snap.mem_used)),
            entry("Disponible", format_bytes(snap.mem_available)),
            entry("Total instalada", format_bytes(snap.mem_total)),
            entry("Porcentaje de uso", format_percent(snap.mem_percent)),
        ];
        if !ram.memory_type.is_empty() {
            rows.push(entry("Tipo (SMBIOS)", ram.memory_type.clone()));
        }
        if let Some(sp) = ram.speed_mts {
            rows.push(entry("Velocidad", format!("{sp} MT/s")));
        }
        if ram.total_slots > 0 {
            rows.push(entry(
                "Ranuras usadas",
                format!("{} / {}", ram.populated_slots, ram.total_slots),
            ));
        }
        if !ram.manufacturer.is_empty() {
            rows.push(entry("Fabricante", ram.manufacturer.clone()));
        }
        rows.push(entry(
            "Archivo de paginación",
            format!(
                "{} / {}",
                format_bytes(snap.swap_used),
                format_bytes(snap.swap_total)
            ),
        ));
        return ("Detalles de Memoria", rows);
    }

    if selected == "net" {
        return (
            "Detalles de Red",
            vec![
                entry("Descarga actual", format_rate(snap.net.rx_bps)),
                entry("Subida actual", format_rate(snap.net.tx_bps)),
                entry(
                    "Tráfico combinado",
                    format_rate(snap.net.rx_bps.saturating_add(snap.net.tx_bps)),
                ),
                entry(
                    "Muestras guardadas",
                    format!("{} (1 h) · {} (24 h)", snap.hour_net.len(), snap.day_net.len()),
                ),
            ],
        );
    }

    if let Some(idx_str) = selected.strip_prefix("disk-")
        && let Ok(i) = idx_str.parse::<usize>()
        && let Some(d) = snap.disks.get(i)
    {
        let used = d.total_bytes.saturating_sub(d.available_bytes);
        let pct = if d.total_bytes > 0 {
            used as f32 / d.total_bytes as f32 * 100.0
        } else {
            0.0
        };
        let mut rows = vec![
            entry("Volumen", d.name.clone()),
            entry("Punto de montaje", d.mount.clone()),
            entry("Espacio usado", format!("{} ({})", format_bytes(used), format_percent(pct))),
            entry("Espacio libre", format_bytes(d.available_bytes)),
            entry("Capacidad total", format_bytes(d.total_bytes)),
            entry(
                "Actividad actual",
                format!("Lectura {} · Escritura {}", format_rate(d.read_bps), format_rate(d.write_bps)),
            ),
        ];
        let drive_letter = d
            .mount
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_default();
        let smart = cached_smart();
        if let Some(h) = smart.iter().find(|h| {
            h.drive_letters
                .iter()
                .any(|l| l.eq_ignore_ascii_case(&drive_letter))
        }) {
            rows.push(entry("Salud SMART", format!("{} ({})", h.health_status, h.friendly_name)));
            if let Some(t) = h.temperature_c {
                rows.push(entry("Temperatura SMART", format!("{t} °C")));
            }
            if let Some(w) = h.wear_pct {
                rows.push(entry("Desgaste SSD", format!("{w} %")));
            }
        }
        return ("Detalles del Disco", rows);
    }

    let (temp_opt, _) = cached_temp();
    let temp_str = temp_opt
        .map(|t| format!("{t:.1} °C").replace('.', ","))
        .unwrap_or_else(|| "No disponible sin permisos/sensor ACPI".into());

    (
        "Detalles de CPU",
        vec![
            entry("Procesador", snap.cpu_brand.clone()),
            entry("Arquitectura", cpu_arch().into()),
            entry("Núcleos lógicos", snap.logical_cores.to_string()),
            entry("Frecuencia base", format!("{} MHz", snap.cpu_freq_mhz)),
            entry("Temperatura (ACPI)", temp_str),
            entry("Tiempo activo", format_uptime(snap.uptime_secs)),
            entry("Sistema operativo", windows_version().into()),
        ],
    )
}
