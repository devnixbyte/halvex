//! Where other programs, such as a shell bar widget, can read what the app is doing:
//! `$XDG_RUNTIME_DIR/halvex/status.json`, written on every change and removed on exit.

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    Some(crate::cli::runtime_dir()?.join("status.json"))
}

/// Writes `{"pid", "phase", "elapsed_ms", "at_ms"}`. While `phase` is "recording" the
/// elapsed time grows from `at_ms`.
pub fn publish(phase: &str, elapsed_ms: u128) {
    let Some(path) = path() else { return };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let text = format!(
        "{{\"pid\":{},\"phase\":\"{phase}\",\"elapsed_ms\":{elapsed_ms},\"at_ms\":{now}}}\n",
        std::process::id()
    );
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, text)?;
            std::fs::rename(&tmp, &path)
        });
    if let Err(e) = result {
        tracing::debug!("could not write the status file: {e}");
    }
}

pub fn clear() {
    if let Some(path) = path() {
        let _ = std::fs::remove_file(path);
    }
}
