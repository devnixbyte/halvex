//! A problem report: what is needed to work out why something failed, in one text file the user can read
//! before sending it anywhere. Nothing is sent by Halvex. Home folder, user name and device addresses are
//! replaced by placeholders.

use crate::{config::Settings, desktop};
use std::{path::PathBuf, process::Command};

/// Replaces what identifies the person: the home folder, the user name and Bluetooth/MAC addresses.
pub fn redact(text: &str, home: &str, user: &str) -> String {
    let mut out = text.to_string();
    if !home.is_empty() && home != "/" {
        out = out.replace(home, "~");
    }
    if user.len() > 2 {
        out = out.replace(user, "<user>");
    }
    // 60:55:56:76:2B:DD or 60_55_56_76_2B_DD, as they appear in device names.
    let bytes: Vec<char> = out.chars().collect();
    let is_hex = |c: char| c.is_ascii_hexdigit();
    let mut result = String::with_capacity(out.len());
    let mut i = 0;
    while i < bytes.len() {
        let mac = i + 17 <= bytes.len()
            && (0..6).all(|k| {
                let at = i + k * 3;
                is_hex(bytes[at]) && is_hex(bytes[at + 1]) && (k == 5 || matches!(bytes[at + 2], ':' | '_'))
            });
        if mac {
            result.push_str("xx:xx:xx:xx:xx:xx");
            i += 17;
        } else {
            result.push(bytes[i]);
            i += 1;
        }
    }
    result
}

fn run(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn first_line(text: String) -> String {
    text.lines().next().unwrap_or("unavailable").trim().to_string()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn graphics() -> String {
    let mut lines = Vec::new();
    if let Ok(dir) = std::fs::read_dir("/sys/class/drm") {
        let mut cards: Vec<_> = dir.flatten().filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("card") && !n.contains('-')
        }).collect();
        cards.sort_by_key(|e| e.file_name());
        for card in cards {
            let device = card.path().join("device");
            let id = |f: &str| std::fs::read_to_string(device.join(f)).unwrap_or_default().trim().to_string();
            let driver = std::fs::read_link(device.join("driver")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
            lines.push(format!("  {}: vendor {} device {} driver {}", card.file_name().to_string_lossy(), id("vendor"), id("device"), driver));
        }
    }
    if lines.is_empty() { "  none found".into() } else { lines.join("\n") }
}

/// The text of the report.
pub fn collect(settings: &Settings) -> String {
    let mut text = String::new();
    let mut add = |title: &str, body: String| {
        text.push_str(&format!("== {title} ==\n{}\n\n", body.trim_end()));
    };
    add(
        "Halvex",
        format!(
            "version {}\nbuild {}\ndesktop {} ({})\nsession type {}\nXDG_CURRENT_DESKTOP {}\ntime {}",
            env!("CARGO_PKG_VERSION"),
            if cfg!(debug_assertions) { "debug" } else { "release" },
            desktop::current().name(),
            if std::env::var_os("NIRI_SOCKET").is_some() { "niri socket present" } else { "no niri socket" },
            std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        ),
    );
    add(
        "System",
        format!(
            "kernel {}\ncpu {}\n{}\ngraphics:\n{}",
            first_line(read("/proc/version")),
            read("/proc/cpuinfo").lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).unwrap_or("unknown").trim(),
            read("/proc/meminfo").lines().next().unwrap_or(""),
            graphics(),
        ),
    );
    let portals: Vec<String> = std::fs::read_dir("/usr/share/xdg-desktop-portal/portals")
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    add(
        "Tools",
        format!(
            "ffmpeg: {}\nffprobe: {}\npipewire: {}\nwireplumber: {}\ngstreamer: {}\nportals installed: {}",
            first_line(run("ffmpeg", &["-version"])),
            first_line(run("ffprobe", &["-version"])),
            first_line(run("pw-cli", &["--version"])).replace('\n', " "),
            first_line(run("wpctl", &["--version"])),
            gst::version_string(),
            portals.join(", "),
        ),
    );
    add(
        "Encoders",
        crate::encoder::available().iter().map(|e| format!("  {} ({})", e.id, e.label)).collect::<Vec<_>>().join("\n"),
    );
    let mut shared = settings.clone();
    shared.restore_tokens.clear();
    add("Settings", toml::to_string_pretty(&shared).unwrap_or_default());
    let journal = run("journalctl", &["--user", "-b", "--no-pager", "-n", "1500"]);
    let relevant: Vec<&str> = journal.lines().filter(|l| l.to_lowercase().contains("halvex")).collect();
    let tail = &relevant[relevant.len().saturating_sub(250)..];
    add("Recent log (Halvex only)", if tail.is_empty() { "nothing found".into() } else { tail.join("\n") });
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_default();
    redact(&text, &home, &user)
}

/// Writes the report into the documents folder (or the home folder) and returns where it went.
pub fn save(settings: &Settings) -> std::io::Result<PathBuf> {
    let dir = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("Halvex problem report {}.txt", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")));
    std::fs::write(&path, collect(settings))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_person_is_taken_out_of_the_text() {
        let text = "path /home/deven/Videos/x.mp4 by deven, mic bluez_input.60:55:56:76:2B:DD and bluez_card.60_55_56_76_2B_DD";
        let out = redact(text, "/home/deven", "deven");
        assert!(!out.contains("deven"), "{out}");
        assert!(!out.contains("2B:DD") && !out.contains("2B_DD"), "{out}");
        assert!(out.contains("~/Videos/x.mp4"));
        assert!(out.contains("xx:xx:xx:xx:xx:xx"));
    }

    #[test]
    fn ordinary_text_is_left_alone() {
        let text = "version 1.2.3 at 12:30:45 and abcdef";
        assert_eq!(redact(text, "/", "ab"), text);
    }

    #[test]
    fn the_report_has_its_sections_and_no_tokens_or_home_folder() {
        let mut settings = Settings::default();
        settings.restore_tokens.insert("key".into(), "SECRET-TOKEN".into());
        let report = collect(&settings);
        for title in ["== Halvex ==", "== System ==", "== Tools ==", "== Encoders ==", "== Settings ==", "== Recent log"] {
            assert!(report.contains(title), "missing {title}");
        }
        assert!(!report.contains("SECRET-TOKEN"));
        if let Some(home) = dirs::home_dir() {
            assert!(!report.contains(&home.to_string_lossy().into_owned()));
        }
    }
}
