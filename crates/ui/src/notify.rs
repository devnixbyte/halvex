//! Desktop notifications.

use std::path::{Path, PathBuf};

/// Shows a notification without blocking. With a `file`, it offers "Show in folder".
pub fn send(title: &str, body: &str, file: Option<&Path>) {
    let (title, body, file) = (title.to_string(), body.to_string(), file.map(PathBuf::from));
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname("Halvex").summary(&title).body(&body).icon(halvex_core::niri::APP_ID);
        if file.is_some() {
            n.action("reveal", "Show in folder");
        }
        match n.show() {
            Ok(handle) => {
                if let Some(path) = file {
                    handle.wait_for_action(|action| {
                        if action == "reveal" {
                            if let Some(dir) = path.parent() {
                                open(dir);
                            }
                        }
                    });
                }
            }
            Err(e) => tracing::warn!("notification failed: {e}"),
        }
    });
}

/// Opens a file or folder with the desktop's default program.
pub fn open(path: &Path) {
    if let Err(e) = std::process::Command::new("xdg-open").arg(path).spawn() {
        tracing::warn!("could not open {}: {e}", path.display());
    }
}

/// Opens a web address in the default browser.
pub fn open_url(url: &str) {
    // Only web addresses: whatever the server said, this never starts anything else.
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    if let Err(e) = std::process::Command::new("xdg-open").arg(url).spawn() {
        tracing::warn!("could not open {url}: {e}");
    }
}
