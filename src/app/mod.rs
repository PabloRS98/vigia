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

use crate::{AppWindow, Toast};
use slint::ComponentHandle;

pub fn show_toast(ui: &AppWindow, kind: &str, message: &str) {
    let t = ui.global::<Toast>();
    t.set_kind(kind.into());
    t.set_message(message.into());
    t.set_visible(true);
}
