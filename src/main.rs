#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_update;
mod archives;
mod history;
mod launcher;
mod monitor;
#[cfg(not(feature = "legacy-js"))]
mod native_plugins;
mod organizer;
mod pictures;
#[cfg(feature = "legacy-js")]
mod plugins;
#[cfg(not(feature = "legacy-js"))]
use native_plugins as plugins;
mod productivity;
mod snippets;
mod style;
mod task;
mod toolkit;

fn main() -> iced::Result {
    #[cfg(feature = "legacy-js")]
    if rtools_plugins::run_worker_if_requested() {
        return Ok(());
    }
    #[cfg(feature = "legacy-js")]
    if plugins::webview::run_if_requested() {
        return Ok(());
    }
    launcher::run()
}
