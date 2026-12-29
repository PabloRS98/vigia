//! UI-to-core wiring helpers.

pub mod apps;
pub mod cleaner;
pub mod home;
pub mod performance;
pub mod processes;
pub mod services;
pub mod settings;
pub mod startup;
pub mod tweaks;

use crate::{AppWindow, Confirm, Toast};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::time::Duration;

type ConfirmAction = Box<dyn FnOnce(&AppWindow)>;

thread_local! {
    static TOAST_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static PENDING_CONFIRM: RefCell<Option<ConfirmAction>> = const { RefCell::new(None) };
}

pub fn show_toast(ui: &AppWindow, kind: &str, message: &str) {
    let t = ui.global::<Toast>();
    t.set_kind(kind.into());
    t.set_message(message.into());
    t.set_visible(true);

    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_secs(4),
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Toast>().set_visible(false);
            }
        },
    );
    TOAST_TIMER.with(|cell| *cell.borrow_mut() = Some(timer));
}

pub fn wire_confirm(ui: &AppWindow) {
    let confirm = ui.global::<Confirm>();
    let weak = ui.as_weak();
    confirm.on_accepted(move || {
        let action = PENDING_CONFIRM.with(|c| c.borrow_mut().take());
        if let Some(ui) = weak.upgrade() {
            ui.global::<Confirm>().set_open(false);
            if let Some(f) = action {
                f(&ui);
            }
        }
    });
    let weak = ui.as_weak();
    confirm.on_cancelled(move || {
        PENDING_CONFIRM.with(|c| *c.borrow_mut() = None);
        if let Some(ui) = weak.upgrade() {
            ui.global::<Confirm>().set_open(false);
        }
    });
}

pub fn ask_confirm<F>(
    ui: &AppWindow,
    title: &str,
    body: &str,
    confirm_label: &str,
    danger: bool,
    on_accept: F,
) where
    F: FnOnce(&AppWindow) + 'static,
{
    PENDING_CONFIRM.with(|c| *c.borrow_mut() = Some(Box::new(on_accept)));
    let c = ui.global::<Confirm>();
    c.set_title(title.into());
    c.set_body(body.into());
    c.set_confirm_label(confirm_label.into());
    c.set_danger(danger);
    c.set_open(true);
}
