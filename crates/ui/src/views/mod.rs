//! Everything drawn: the main window and the three overlays.

mod appearance;
mod dashboard;
mod library;
mod meter;
mod overlay;
mod settings;
pub mod widgets;

pub use overlay::{countdown, panel, panel_size, region, spot, Spot};

use crate::{
    app::{App, Message, Page, Phase},
    style::ToastKind,
};
use iced::{
    widget::{button, column, container, responsive, row, scrollable, space, stack, text},
    Alignment, Element, Length,
};
use widgets::{action, Kind};

/// Runs `halvex` at login.
pub fn set_autostart(enabled: bool) -> std::io::Result<()> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_default();
    let path = config.join("autostart/dev.halvex.Halvex.desktop");
    if !enabled {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        path,
        "[Desktop Entry]\nType=Application\nName=Halvex\nExec=halvex --background\n\
         Icon=dev.halvex.Halvex\nX-GNOME-Autostart-enabled=true\n",
    )
}

/// A `file://` address with its percent-escapes undone.
pub fn uri_to_path(uri: &str) -> Option<std::path::PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let raw = path.as_bytes();
    let mut bytes = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() + 0 {
            if let Ok(v) = u8::from_str_radix(&path[i + 1..i + 3], 16) {
                bytes.push(v);
                i += 3;
                continue;
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    Some(std::path::PathBuf::from(String::from_utf8(bytes).ok()?))
}

/// Asks the desktop's folder chooser for a folder.
pub async fn pick_folder(current: std::path::PathBuf) -> Option<std::path::PathBuf> {
    use ashpd::desktop::file_chooser::SelectedFiles;
    let _ = current;
    let response = SelectedFiles::open_file()
        .title("Choose the folder for recordings")
        .directory(true)
        .modal(false)
        .send()
        .await
        .ok()?
        .response()
        .ok()?;
    uri_to_path(response.uris().first()?.as_str())
}

/// Asks where to save a file, suggesting `name`.
pub async fn pick_save_file(title: &str, name: &str) -> Option<std::path::PathBuf> {
    use ashpd::desktop::file_chooser::SelectedFiles;
    let response = SelectedFiles::save_file().title(title).current_name(name).modal(false).send().await.ok()?.response().ok()?;
    uri_to_path(response.uris().first()?.as_str())
}

/// Asks for an existing file.
pub async fn pick_open_file(title: &str) -> Option<std::path::PathBuf> {
    use ashpd::desktop::file_chooser::SelectedFiles;
    let response = SelectedFiles::open_file().title(title).modal(false).send().await.ok()?.response().ok()?;
    uri_to_path(response.uris().first()?.as_str())
}

pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_date(time: std::time::SystemTime) -> String {
    let local: chrono::DateTime<chrono::Local> = time.into();
    local.format("%b %-d, %H:%M").to_string()
}

/// The main window: a sidebar, the current page, and whatever floats above them.
pub fn main(app: &App) -> Element<'_, Message> {
    let l = app.look;
    if let Some(p) = app.library.player.as_ref().filter(|p| p.fullscreen) {
        return library::player_view(app, p);
    }
    let frame = responsive(move |size| {
        let compact = size.width < 760.0;
        let content: Element<'_, Message> = match app.page {
            Page::Record => dashboard::view(app, compact, size.width - 217.0),
            Page::Library => library::view(app, compact),
            Page::Settings => settings::view(app, compact),
        };
        let close = container(action(&l, Some("close"), "", Kind::Ghost, Some(Message::CloseMain)))
            .align_right(Length::Fill)
            .padding(10);
        // On KDE Halvex draws a title bar with the window buttons; on niri there is only the small close button.
        let page: Element<'_, Message> = if l.titlebar { content } else { stack![content, close].into() };
        let body = row![sidebar(app, compact), container(iced::widget::space().width(1)).height(Length::Fill).style(move |_: &iced::Theme| container::Style { background: Some(iced::Background::Color(l.border)), ..Default::default() }), container(page).width(Length::Fill).height(Length::Fill)];
        if l.titlebar {
            column![widgets::title_bar(&l, "Halvex", Message::CloseMain), body.height(Length::Fill)].into()
        } else {
            body.into()
        }
    });
    let base = container(frame).style(l.window()).width(Length::Fill).height(Length::Fill);
    let base: Element<'_, Message> = if l.titlebar { widgets::resize_edges(base) } else { base.into() };
    let mut layers = vec![base];
    if let Some(toast) = &app.toast {
        let body = container(
            row![
                text(toast.text.clone()).size(l.fs(13.0)).color(l.text),
                button(l.icon("close", 14.0, l.text2)).padding(4).style(l.ghost()).on_press(Message::ToastDismiss)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([10, 16])
        .style(l.toast(toast.kind))
        .max_width(560);
        layers.push(container(body).center_x(Length::Fill).align_bottom(Length::Fill).padding(iced::Padding { bottom: 104.0, ..Default::default() }).into());
    }
    if app.monitor_menu {
        layers.push(monitor_menu(app));
    }
    if let Some(message) = &app.error {
        let card = container(
            column![
                l.heading("Something went wrong"),
                scrollable(l.secondary_text(message.clone())).height(Length::Shrink),
                container(action(&l, None, "OK", Kind::Primary, Some(Message::ErrorDismiss))).align_right(Length::Fill),
            ]
            .spacing(14),
        )
        .padding(22)
        .max_width(460)
        .style(l.raised());
        layers.push(container(card).center(Length::Fill).style(l.scrim()).into());
    }
    let _ = ToastKind::Info;
    stack(layers).into()
}

/// The monitors connected right now, to pick one from. It is read live, so it shows whatever is there.
fn monitor_menu(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let s = &app.settings;
    let chosen = s.chosen_monitor(&app.outputs).map(|o| o.name.as_str());
    let mut list = column![].spacing(8);
    for o in &app.outputs {
        let hz = o.refresh_hz.map_or_else(String::new, |hz| format!(" · {hz:.0} Hz"));
        let model = o.description.trim();
        let detail = if model.is_empty() { format!("{}×{}{hz}", o.width, o.height) } else { format!("{model} · {}×{}{hz}", o.width, o.height) };
        list = list.push(
            button(column![l.body(o.name.clone()).font(crate::style::semibold()), l.caption(detail)].spacing(2))
                .width(Length::Fill)
                .padding([10, 14])
                .style(l.tile(chosen == Some(o.name.as_str())))
                .on_press(Message::PickMonitor(o.name.clone())),
        );
    }
    if app.outputs.is_empty() {
        list = list.push(l.secondary_text("No monitor was found"));
    }
    if app.outputs.len() > 1 {
        list = list.push(
            button(column![l.body("Ask each time").font(crate::style::semibold()), l.caption("Choose in the share dialog when recording")].spacing(2))
                .width(Length::Fill)
                .padding([10, 14])
                .style(l.tile(chosen.is_none()))
                .on_press(Message::PickMonitor(String::new())),
        );
    }
    let mut card = column![l.heading("Choose a monitor"), list].spacing(14);
    if !s.monitor.is_empty() && !app.outputs.iter().any(|o| o.name == s.monitor) {
        // The saved choice is switched off or unplugged: say what is used instead.
        card = card.push(l.caption(match chosen {
            Some(name) => format!("{} is not connected; recording {name}", s.monitor),
            None => format!("{} is not connected; you will be asked which monitor to record", s.monitor),
        }));
    }
    card = card.push(container(action(&l, None, "Close", Kind::Secondary, Some(Message::MonitorMenu(false)))).align_right(Length::Fill));
    let body = container(card).padding(22).width(420).style(l.raised());
    // Clicking outside the card closes it.
    iced::widget::mouse_area(container(iced::widget::opaque(body)).center(Length::Fill).style(l.scrim()))
        .on_press(Message::MonitorMenu(false))
        .into()
}

fn sidebar(app: &App, compact: bool) -> Element<'_, Message> {
    let l = app.look;
    // The app's own logo (the same file the launcher and tray use).
    static LOGO: std::sync::OnceLock<iced::widget::svg::Handle> = std::sync::OnceLock::new();
    let logo = LOGO
        .get_or_init(|| iced::widget::svg::Handle::from_memory(include_bytes!("../../../../data/dev.halvex.Halvex.svg").as_slice()))
        .clone();
    let mark = iced::widget::svg(logo).width(36).height(36);
    let mut brand = row![mark].spacing(10).align_y(Alignment::Center);
    if !compact {
        brand = brand.push(column![l.body("Halvex").font(crate::style::bold()), l.caption("Screen recorder")]);
    }
    let item = |icon: &str, label: &str, active: bool, press: Message| -> Element<'_, Message> {
        let color = if active { l.text } else { l.text2 };
        let mut content = row![l.icon(icon, 18.0, color)].spacing(12).align_y(Alignment::Center);
        if !compact {
            content = content.push(text(label.to_string()).size(l.fs(14.0)));
        }
        button(content)
            .padding([10, if compact { 12 } else { 14 }])
            .width(Length::Fill)
            .style(l.nav(active))
            .on_press(press)
            .into()
    };
    let recording = app.phase.is_active();
    let mut nav = column![
        item("record", "Record", app.page == Page::Record, Message::Navigate(Page::Record)),
        item("library", "Recordings", app.page == Page::Library, Message::Navigate(Page::Library)),
    ]
    .spacing(4);
    nav = nav.push(space().height(8));
    nav = nav.push(item("settings", "Settings", app.page == Page::Settings, Message::Navigate(Page::Settings)));
    let mut bottom = column![].spacing(4);
    if recording && !compact {
        bottom = bottom.push(
            container(row![l.icon("record", 10.0, l.record), l.secondary_text("Recording")].spacing(8).align_y(Alignment::Center))
                .padding([6, 12]),
        );
    }
    if !compact {
        bottom = bottom.push(container(l.caption(format!("Version {}", env!("CARGO_PKG_VERSION")))).padding([4, 12]));
    }
    container(column![brand, space().height(18), nav, space().height(Length::Fill), bottom].padding(14))
        .width(if compact { 68 } else { 216 })
        .height(Length::Fill)
        .style(l.sidebar())
        .into()
}

/// The status text, record button and shortcut at the bottom of the record page.
pub fn record_bar<'a>(app: &'a App) -> Element<'a, Message> {
    let l = app.look;
    let recording = matches!(app.phase, Phase::Recording | Phase::Paused);
    let busy = matches!(app.phase, Phase::Finishing);
    let status = match app.phase {
        Phase::Idle => "Ready to record".to_string(),
        Phase::Selecting => "Select an area…".to_string(),
        Phase::Preparing | Phase::Starting => "Getting ready…".to_string(),
        Phase::Countdown(n) => format!("Starting in {n}"),
        Phase::Recording => format!("Recording  {}", app.recorder.as_ref().map_or_else(String::new, |r| format_duration(r.elapsed().as_secs_f64()))),
        Phase::Paused => "Paused".to_string(),
        Phase::Finishing => "Saving…".to_string(),
    };
    let icon = if app.phase == Phase::Idle { "record" } else { "stop" };
    let button = button(container(l.icon(icon, 22.0, if recording || app.phase.pending_like() { iced::Color::WHITE } else { l.accent_fg })).padding(18))
        .padding(0)
        .style(l.record(recording || app.phase.pending_like()))
        .on_press_maybe((!busy).then_some(Message::Command(crate::cli::Command::Toggle)));
    let shortcut = app.settings.shortcuts.get("toggle").cloned().unwrap_or_else(|| "Mod+Alt+R".into());
    container(
        row![
            container(l.secondary_text(status)).width(Length::Fill),
            button,
            container(container(text(shortcut).size(l.fs(12.0)).font(crate::style::mono()).color(l.text2)).padding([4, 10]).style(l.chip())).width(Length::Fill).align_right(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .padding([8, 24]),
    )
    .width(Length::Fill)
    .into()
}

#[cfg(test)]
mod uri_tests {
    use super::uri_to_path;
    use std::path::PathBuf;

    #[test]
    fn addresses_become_paths() {
        assert_eq!(uri_to_path("file:///home/a/My%20file%20%281%29.toml"), Some(PathBuf::from("/home/a/My file (1).toml")));
        assert_eq!(uri_to_path("file:///x/%C3%A9"), Some(PathBuf::from("/x/é")));
        assert_eq!(uri_to_path("https://example.org/x"), None);
    }
}
