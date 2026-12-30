//! Halvex: a screen recorder for the niri compositor, with an iced interface.

mod app;
mod cli;
mod ext;
mod icons;
mod keys;
mod player;
mod video;
mod library;
mod notify;
mod palette;
mod region;
mod screenshot;
mod snip;
mod status;
mod style;
mod tray;
mod views;

use iced_layershell::{
    build_pattern::daemon,
    settings::{LayerShellSettings, Settings, StartMode},
};
use std::process::ExitCode;

/// Opening a window creates a graphics device, so this runs every time an overlay appears. Picking the
/// integrated GPU (instead of waking a discrete one) and skipping the OpenGL probe when a Vulkan
/// driver is installed roughly halves that. Settings the user already made are left alone.
/// Must run before any thread starts.
fn tune_graphics() {
    if std::env::var_os("WGPU_POWER_PREF").is_none() {
        std::env::set_var("WGPU_POWER_PREF", "low");
    }
    if std::env::var_os("WGPU_BACKEND").is_none() && vulkan_installed() {
        std::env::set_var("WGPU_BACKEND", "vulkan");
    }
}

/// Where Vulkan drivers are described: the data folders the desktop standards name (`XDG_DATA_DIRS`, which defaults to
/// `/usr/local/share:/usr/share`, and the user's own `XDG_DATA_HOME`), plus `/etc`.
fn vulkan_dirs(data_dirs: Option<&str>, data_home: Option<&str>, home: Option<&str>) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let system = data_dirs.filter(|d| !d.is_empty()).unwrap_or("/usr/local/share:/usr/share");
    let mut dirs: Vec<PathBuf> = system.split(':').filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("vulkan/icd.d")).collect();
    dirs.push(PathBuf::from("/etc/vulkan/icd.d"));
    match (data_home.filter(|d| !d.is_empty()), home) {
        (Some(data_home), _) => dirs.push(PathBuf::from(data_home).join("vulkan/icd.d")),
        (None, Some(home)) => dirs.push(PathBuf::from(home).join(".local/share/vulkan/icd.d")),
        (None, None) => {}
    }
    dirs
}

fn vulkan_installed() -> bool {
    let var = |k: &str| std::env::var(k).ok();
    let dirs = vulkan_dirs(var("XDG_DATA_DIRS").as_deref(), var("XDG_DATA_HOME").as_deref(), var("HOME").as_deref());
    dirs.iter().any(|d| {
        std::fs::read_dir(d).is_ok_and(|mut e| e.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|x| x == "json"))))
    })
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("HALVEX_LOG")
                .unwrap_or_else(|_| "info,ashpd=warn,zbus=warn,wgpu=warn,iced_wgpu=warn,naga=warn,cosmic_text=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    // SVT-AV1 prints a banner per encoder unless told otherwise. No threads yet.
    std::env::set_var("SVT_LOG", "1");
    tune_graphics();

    let parsed = match cli::parse(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    if cli::forward(&parsed) {
        return ExitCode::SUCCESS;
    }
    // A screenshot-only launch never records, so it skips loading GStreamer's plugins.
    let one_shot = parsed.command == Some(cli::Command::Screenshot) && !parsed.background;
    if !one_shot {
        if let Err(e) = gst::init() {
            eprintln!("GStreamer could not start: {e}");
            return ExitCode::FAILURE;
        }
    }
    let _ = app::CLI.set(parsed);
    ext::init();
    // The compositor matches window rules and finds the icon through the app id.
    let _ = layershellev::XDG_APP_ID.set(halvex_core::niri::APP_ID.to_string());
    let _ = layershellev::XDG_WINDOW_TITLE.set("Halvex".to_string());

    let result = daemon(app::boot, app::namespace, app::update, app::view)
        .subscription(app::subscription)
        .theme(app::theme)
        .title(app::title)
        .scale_factor(app::scale_factor)
        .default_font(style::family())
        .style(|app, _| iced::theme::Style { background_color: iced::Color::TRANSPARENT, text_color: app.look.text })
        .settings(Settings {
            id: Some(halvex_core::niri::APP_ID.into()),
            // Smooth edges on lines, arrows and curves (the canvas draws them as geometry, which is jagged without it).
            antialiasing: true,
            layer_settings: LayerShellSettings { start_mode: StartMode::Background, ..Default::default() },
            ..Default::default()
        })
        .run();
    cli::stop_serving();
    status::clear();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the interface stopped: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn vulkan_drivers_are_looked_for_in_the_standard_data_folders() {
        let dirs = vulkan_dirs(Some("/opt/x:/usr/share"), Some("/data"), Some("/home/a"));
        assert_eq!(
            dirs,
            [PathBuf::from("/opt/x/vulkan/icd.d"), PathBuf::from("/usr/share/vulkan/icd.d"), PathBuf::from("/etc/vulkan/icd.d"), PathBuf::from("/data/vulkan/icd.d")]
        );
        // Unset: the standard defaults, and the user's own folder under their home.
        let dirs = vulkan_dirs(None, None, Some("/home/a"));
        assert!(dirs.contains(&PathBuf::from("/usr/local/share/vulkan/icd.d")) && dirs.contains(&PathBuf::from("/usr/share/vulkan/icd.d")));
        assert!(dirs.contains(&PathBuf::from("/home/a/.local/share/vulkan/icd.d")));
        assert!(!vulkan_dirs(Some(""), Some(""), None).is_empty());
    }
}
