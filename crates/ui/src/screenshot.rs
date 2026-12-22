//! Where screenshots live and how a single window is captured. Areas and monitors go through
//! the editor in `snip`.

use anyhow::{bail, Context, Result};
use halvex_core::{
    config::Settings,
    desktop::{self, Desktop},
    niri,
};
use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// The user's pictures folder, from `user-dirs.dirs` when set.
pub fn pictures() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from);
    std::fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.trim().strip_prefix("XDG_PICTURES_DIR="))
                .map(|v| v.trim_matches('"').replace("$HOME", &home().display().to_string()))
        })
        .map_or_else(|| home().join("Pictures"), PathBuf::from)
}

pub fn directory() -> PathBuf {
    pictures().join("Screenshots")
}

/// A fresh file name in the screenshots folder, which is created if needed.
pub fn next_path(settings: &Settings) -> Result<PathBuf> {
    let dir = directory();
    std::fs::create_dir_all(&dir)?;
    let mut settings = settings.clone();
    settings.output_dir = dir;
    settings.filename_template = "Screenshot {date} {time}".into();
    Ok(settings.new_file_path("screen", "png"))
}

/// A screenshot of one window. Blocks; run off the UI thread. On niri the user clicks the window; on KDE
/// it is the window that was active when the command was given (Halvex's own windows are out of the way
/// by then), taken by spectacle.
pub fn window(settings: &Settings) -> Result<PathBuf> {
    let path = next_path(settings)?;
    match desktop::current() {
        Desktop::Niri => {}
        Desktop::Kde => return window_kde(path),
        Desktop::Other => bail!("window screenshots are not available on this desktop"),
    }
    let id = niri::pick_window()?.context("no window was picked")?;
    niri::screenshot_window(id, &path)?;
    // niri writes the file after replying.
    for _ in 0..40 {
        if path.metadata().is_ok_and(|m| m.len() > 0) {
            return Ok(path);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    bail!("niri did not write the screenshot");
}

fn window_kde(path: PathBuf) -> Result<PathBuf> {
    let out = std::process::Command::new("spectacle")
        .args(["--background", "--nonotify", "--activewindow", "--output"])
        .arg(&path)
        .output()
        .context("window screenshots on KDE need the 'spectacle' package")?;
    if path.metadata().is_ok_and(|m| m.len() > 0) {
        return Ok(path);
    }
    bail!("spectacle did not take a picture: {}", String::from_utf8_lossy(&out.stderr).trim());
}
