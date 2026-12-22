//! niri integration: IPC queries and the optional configuration snippet.

mod integration;
mod ipc;

pub use integration::{config_snippet, install, is_installed, APP_ID};
pub use ipc::{focused_window_id, outputs, pick_window, screenshot_window, version, windows, Output, Window};
