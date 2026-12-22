//! Which desktop Halvex is running on, and the few things that differ between them: the list of
//! monitors, and (in the UI crate) how the screen is frozen for a screenshot and which keys exist.
//!
//! Recording itself goes through the XDG ScreenCast portal and PipeWire, which every supported desktop
//! provides, so it does not depend on the desktop at all.

use crate::niri;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{process::Command, sync::OnceLock};

pub use crate::niri::Output;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Niri,
    /// KDE Plasma on Wayland.
    Kde,
    /// Something else; recording still works, but monitor lists and screenshots may not.
    Other,
}

impl Desktop {
    pub fn name(self) -> &'static str {
        match self {
            Desktop::Niri => "niri",
            Desktop::Kde => "KDE Plasma",
            Desktop::Other => "this desktop",
        }
    }
}

/// Decides from the environment. `get` looks a variable up, so tests need not touch the real one.
pub fn detect_with(get: impl Fn(&str) -> Option<String>) -> Desktop {
    // niri sets this for every program it starts; nothing else does.
    if get("NIRI_SOCKET").is_some_and(|v| !v.is_empty()) {
        return Desktop::Niri;
    }
    // A colon-separated list such as "KDE" or "niri:GNOME"; the session name is a second opinion.
    let names = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .iter()
        .filter_map(|k| get(k))
        .flat_map(|v| v.split(':').map(|p| p.trim().to_lowercase()).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    if names.iter().any(|n| n == "niri") {
        Desktop::Niri
    } else if names.iter().any(|n| n == "kde" || n.starts_with("plasma")) {
        Desktop::Kde
    } else {
        Desktop::Other
    }
}

/// The desktop this process runs on, worked out once.
pub fn current() -> Desktop {
    static CURRENT: OnceLock<Desktop> = OnceLock::new();
    *CURRENT.get_or_init(|| detect_with(|k| std::env::var(k).ok()))
}

/// Enabled monitors, left to right.
pub fn outputs() -> Result<Vec<Output>> {
    match current() {
        Desktop::Niri => niri::outputs(),
        Desktop::Kde | Desktop::Other => kde_outputs(),
    }
}

fn kde_outputs() -> Result<Vec<Output>> {
    let out = Command::new("kscreen-doctor")
        .arg("-j")
        .output()
        .context("listing monitors needs `kscreen-doctor` (the libkscreen package on KDE)")?;
    if !out.status.success() {
        bail!("kscreen-doctor failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let reply: Value = serde_json::from_slice(&out.stdout).context("kscreen-doctor gave unreadable output")?;
    Ok(parse_kscreen(&reply))
}

/// Monitors from `kscreen-doctor -j`. Sizes there are in device pixels, so they are divided by the
/// scale to get the logical size the rest of the app works in; a monitor turned on its side swaps them.
pub fn parse_kscreen(reply: &Value) -> Vec<Output> {
    let Some(list) = reply["outputs"].as_array() else { return Vec::new() };
    let mut outputs: Vec<Output> = list
        .iter()
        .filter(|o| o["enabled"].as_bool().unwrap_or(false))
        .filter_map(|o| {
            let scale = o["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
            let (mut w, mut h) = (o["size"]["width"].as_f64()?, o["size"]["height"].as_f64()?);
            // KScreen rotations: 1 normal, 2 left, 4 upside down, 8 right.
            if matches!(o["rotation"].as_u64(), Some(2 | 8)) {
                std::mem::swap(&mut w, &mut h);
            }
            let mode = o["modes"]
                .as_array()
                .and_then(|m| m.iter().find(|m| m["id"] == o["currentModeId"]))
                .and_then(|m| m["refreshRate"].as_f64());
            let text = |key: &str| o[key].as_str().unwrap_or_default().to_string();
            let description = format!("{} {}", text("vendor"), text("model")).trim().to_string();
            Some(Output {
                name: o["name"].as_str()?.to_string(),
                description,
                x: i32::try_from(o["pos"]["x"].as_i64().unwrap_or(0)).ok()?,
                y: i32::try_from(o["pos"]["y"].as_i64().unwrap_or(0)).ok()?,
                width: (w / scale).round() as u32,
                height: (h / scale).round() as u32,
                scale,
                refresh_hz: mode,
            })
        })
        .collect();
    outputs.sort_by_key(|o| (o.x, o.y));
    outputs
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn niri_is_known_by_its_socket_even_when_the_names_disagree() {
        assert_eq!(detect_with(env(&[("NIRI_SOCKET", "/run/user/1000/niri.sock"), ("XDG_CURRENT_DESKTOP", "KDE")])), Desktop::Niri);
    }

    #[test]
    fn kde_is_known_by_its_names() {
        assert_eq!(detect_with(env(&[("XDG_CURRENT_DESKTOP", "KDE")])), Desktop::Kde);
        assert_eq!(detect_with(env(&[("XDG_SESSION_DESKTOP", "KDE")])), Desktop::Kde);
        assert_eq!(detect_with(env(&[("DESKTOP_SESSION", "plasmawayland")])), Desktop::Kde);
        assert_eq!(detect_with(env(&[("XDG_CURRENT_DESKTOP", "Plasma")])), Desktop::Kde);
    }

    #[test]
    fn a_list_of_names_and_other_desktops_are_read_sensibly() {
        assert_eq!(detect_with(env(&[("XDG_CURRENT_DESKTOP", "niri:GNOME")])), Desktop::Niri);
        assert_eq!(detect_with(env(&[("XDG_CURRENT_DESKTOP", "GNOME")])), Desktop::Other);
        assert_eq!(detect_with(env(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")])), Desktop::Other);
        assert_eq!(detect_with(env(&[])), Desktop::Other);
        assert_eq!(detect_with(env(&[("NIRI_SOCKET", "")])), Desktop::Other);
    }

    #[test]
    fn kscreen_monitors_become_logical_outputs() {
        let reply = json!({"outputs": [
            {"name":"HDMI-A-1","enabled":true,"scale":2.0,"pos":{"x":1920,"y":0},"size":{"width":3840,"height":2160},
             "rotation":1,"currentModeId":"7","modes":[{"id":"7","refreshRate":59.94}],"vendor":"Dell","model":"U2723"},
            {"name":"eDP-1","enabled":true,"scale":1.0,"pos":{"x":0,"y":0},"size":{"width":1920,"height":1080},
             "rotation":1,"currentModeId":"1","modes":[{"id":"1","refreshRate":144.0}]},
            {"name":"DP-2","enabled":false,"scale":1.0,"pos":{"x":0,"y":0},"size":{"width":800,"height":600}},
        ]});
        let outputs = parse_kscreen(&reply);
        let names: Vec<&str> = outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["eDP-1", "HDMI-A-1"]);
        assert_eq!((outputs[0].width, outputs[0].height, outputs[0].refresh_hz), (1920, 1080, Some(144.0)));
        // 4K at scale 2 is 1920×1080 logical pixels.
        assert_eq!((outputs[1].x, outputs[1].width, outputs[1].height, outputs[1].scale), (1920, 1920, 1080, 2.0));
        assert_eq!(outputs[1].description, "Dell U2723");
    }

    #[test]
    fn a_monitor_on_its_side_swaps_its_size() {
        let reply = json!({"outputs": [{"name":"DP-1","enabled":true,"scale":1.0,"pos":{"x":0,"y":0},
            "size":{"width":1920,"height":1080},"rotation":8,"currentModeId":"1","modes":[]}]});
        let o = &parse_kscreen(&reply)[0];
        assert_eq!((o.width, o.height), (1080, 1920));
    }
}
