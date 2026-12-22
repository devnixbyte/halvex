//! Settings, as pages inside the main window.

use super::{
    appearance,
    widgets::{action, choose, group, section, segmented, setting, switch, Choice, Kind},
};
use crate::{
    app::{App, Change, Message, SettingsPage},
    cli::Command,
};
use iced::{
    widget::{button, column, container, row, scrollable, slider, text, text_input, Column},
    Alignment, Element, Length,
};
use halvex_core::{
    config::{Container, Corner, PanelMode, Quality, Source, SHORTCUT_ACTIONS},
    encoder, niri, storage,
};

const CORNERS: [(Corner, &str); 4] = [
    (Corner::TopLeft, "Top left"),
    (Corner::TopRight, "Top right"),
    (Corner::BottomLeft, "Bottom left"),
    (Corner::BottomRight, "Bottom right"),
];

fn corners() -> Vec<Choice<Corner>> {
    CORNERS.iter().map(|(c, n)| Choice::new(*c, *n)).collect()
}

fn info<'a>(app: &App, label: &str, value: String) -> Element<'a, Message> {
    setting(&app.look, label, "", app.look.secondary_text(value))
}

pub fn view(app: &App, compact: bool) -> Element<'_, Message> {
    let l = app.look;
    let _ = compact;
    let tabs = scrollable(
        row(SettingsPage::ALL.iter().map(|p| {
            let active = *p == app.settings_page;
            button(text(p.label()).size(13).center())
                .padding([7, 14])
                .style(l.segment(active))
                .on_press(Message::SettingsPage(*p))
                .into()
        }))
        .spacing(2),
    )
    .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0)))
    .width(Length::Shrink);
    let body: Element<'_, Message> = match app.settings_page {
        SettingsPage::General => general(app),
        SettingsPage::Recording => recording(app),
        SettingsPage::Video => video(app),
        SettingsPage::Audio => audio(app),
        SettingsPage::Shortcuts => shortcuts(app),
        SettingsPage::Storage => storage_page(app),
        SettingsPage::Appearance => appearance::view(app),
        SettingsPage::Niri => niri_page(app),
        SettingsPage::About => about(app),
    };
    let page = column![l.title("Settings"), container(tabs).padding(3).style(l.card()), body].spacing(20).padding([28, 32]);
    scrollable(container(page).max_width(820).center_x(Length::Fill)).height(Length::Fill).into()
}

fn general(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let countdowns = vec![Choice::new(0, "Off"), Choice::new(3, "3 seconds"), Choice::new(5, "5 seconds"), Choice::new(10, "10 seconds")];
    section(
        &l,
        "Behaviour",
        group(
            &l,
            vec![
                setting(&l, "Notifications", "Tell me when recordings start and finish", switch(&l, s.notifications, |v| Message::Change(Change::Notifications(v)))),
                setting(&l, "Tray icon", "Show a status icon with quick actions", switch(&l, s.tray, |v| Message::Change(Change::Tray(v)))),
                setting(&l, "Start with the session", "Run in the background after login", switch(&l, s.autostart, |v| Message::Change(Change::Autostart(v)))),
                setting(&l, "Hide this window while recording", "So it never gets in the way", switch(&l, s.minimize_on_record, |v| Message::Change(Change::Minimize(v)))),
                setting(&l, "Countdown", "Time to get ready before recording starts", choose(&l, countdowns, &s.countdown, |v| Message::Change(Change::Countdown(v)))),
            ],
        ),
    )
}

fn recording(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let sources = vec![
        Choice::new(Source::Display, "Entire display"),
        Choice::new(Source::Monitor, "Monitor"),
        Choice::new(Source::Window, "Window"),
        Choice::new(Source::Region, "Region"),
    ];
    let modes = vec![
        Choice::new(PanelMode::Full, "Full controls"),
        Choice::new(PanelMode::Minimal, "Small indicator"),
        Choice::new(PanelMode::Hidden, "Nothing on screen"),
    ];
    column![
        section(
            &l,
            "Source",
            group(
                &l,
                vec![
                    setting(&l, "Default source", "What the record button captures", choose(&l, sources, &s.source, |v| Message::Change(Change::Source(v)))),
                    setting(&l, "Show the mouse cursor", "", switch(&l, s.show_cursor, |v| Message::Change(Change::Cursor(v)))),
                ]
            )
        ),
        section(
            &l,
            "Recording controls",
            group(
                &l,
                vec![
                    setting(&l, "While recording show", "Shown only where the video cannot contain it", choose(&l, modes, &s.panel, |v| Message::Change(Change::Panel(v)))),
                    setting(&l, "Position", "", choose(&l, corners(), &s.panel_corner, |v| Message::Change(Change::PanelCorner(v)))),
                ]
            )
        ),
        section(
            &l,
            "Camera overlay",
            group(&l, vec![setting(&l, "Camera position", "", choose(&l, corners(), &s.camera_corner, |v| Message::Change(Change::CameraCorner(v))))])
        ),
    ]
    .spacing(24)
    .into()
}

fn video(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let heights = vec![
        Choice::new(0, "Same as source"),
        Choice::new(2160, "2160p (4K)"),
        Choice::new(1440, "1440p"),
        Choice::new(1080, "1080p"),
        Choice::new(720, "720p"),
        Choice::new(480, "480p"),
    ];
    let fps = [(24, "24 fps"), (30, "30 fps"), (60, "60 fps"), (144, "144 fps")];
    let containers = [(Container::Mp4, "MP4"), (Container::Mkv, "MKV"), (Container::Webm, "WebM")];
    let qualities = vec![
        Choice::new(Quality::Low, "Low (small files)"),
        Choice::new(Quality::Balanced, "Balanced"),
        Choice::new(Quality::High, "High"),
        Choice::new(Quality::Lossless, "Lossless (very large)"),
    ];
    let mut encoders = vec![Choice::new("auto".to_string(), "Automatic")];
    encoders.extend(encoder::available().iter().filter(|e| e.codec.fits(s.container)).map(|e| Choice::new(e.id.to_string(), e.label)));
    let mut found = Vec::new();
    for e in encoder::available() {
        found.push(info(app, e.label, if e.hardware { "Hardware accelerated".into() } else { "Software".into() }));
    }
    column![
        section(
            &l,
            "Picture",
            group(
                &l,
                vec![
                    setting(&l, "Resolution", "Scale down only, never up", choose(&l, heights, &s.height, |v| Message::Change(Change::Height(v)))),
                    setting(&l, "Frame rate", "Above 60 fps the software or NVIDIA encoder is preferred", segmented(&l, &fps, &s.fps, |v| Message::Change(Change::Fps(v)))),
                    setting(&l, "Format", "", segmented(&l, &containers, &s.container, |v| Message::Change(Change::Container(v)))),
                    setting(&l, "Quality", "", choose(&l, qualities, &s.quality, |v| Message::Change(Change::Quality(v)))),
                    setting(&l, "Encoder", "Automatic picks the fastest that fits", choose(&l, encoders, &s.encoder, |v| Message::Change(Change::Encoder(v)))),
                ]
            )
        ),
        section(&l, "Encoders found on this computer", group(&l, found)),
    ]
    .spacing(24)
    .into()
}

fn audio(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let mut mics = vec![Choice::new(String::new(), "Default")];
    mics.extend(app.devices.microphones.iter().map(|d| Choice::new(d.name.clone(), d.description.clone())));
    let mut outs = vec![Choice::new(String::new(), "Default")];
    outs.extend(app.devices.outputs.iter().map(|d| Choice::new(d.name.clone(), d.description.clone())));
    let offset = row![
        slider(-500..=500, s.audio_offset_ms, |v| Message::Change(Change::AudioOffset(v))).step(5).width(200),
        container(text(format!("{} ms", s.audio_offset_ms)).size(13).color(l.text2)).width(64).align_right(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    column![
        section(
            &l,
            "Microphone",
            group(
                &l,
                vec![
                    setting(&l, "Record microphone", "", switch(&l, s.record_mic, |v| Message::Change(Change::Mic(v)))),
                    setting(&l, "Device", "", choose(&l, mics, &s.mic_device, |v| Message::Change(Change::MicDevice(v)))),
                ]
            )
        ),
        section(
            &l,
            "System audio",
            group(
                &l,
                vec![
                    setting(&l, "Record system audio", "Captures what the chosen output plays", switch(&l, s.record_system, |v| Message::Change(Change::System(v)))),
                    setting(&l, "Output", "", choose(&l, outs, &s.system_device, |v| Message::Change(Change::SystemDevice(v)))),
                ]
            )
        ),
        section(&l, "Synchronisation", group(&l, vec![setting(&l, "Audio offset", "Positive moves sound earlier. Use if lips and sound drift apart.", offset)])),
        section(
            &l,
            "Notes",
            group(
                &l,
                vec![
                    setting(&l, "Bluetooth headsets", "Using a headset's microphone switches it to a low-quality call profile while recording.", column![]),
                    setting(&l, "Missing devices", "If a chosen device is unplugged, recording refuses to start instead of saving a file without audio.", column![]),
                ]
            )
        ),
    ]
    .spacing(24)
    .into()
}

fn shortcuts(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let rows: Vec<_> = SHORTCUT_ACTIONS
        .iter()
        .map(|(id, label, default)| {
            let value = s.shortcuts.get(*id).cloned().unwrap_or_else(|| (*default).to_string());
            let id = (*id).to_string();
            setting(
                &l,
                label,
                "",
                text_input("Mod+Alt+R", &value).on_input(move |t| Message::Change(Change::Shortcut(id.clone(), t))).padding([6, 10]).size(13).width(180),
            )
        })
        .collect();
    column![
        section(&l, "Keys (niri syntax, for example Mod+Alt+R)", group(&l, rows)),
        section(
            &l,
            "How shortcuts work",
            group(
                &l,
                vec![
                    setting(&l, "Global keys come from niri", "Wayland apps cannot grab keys globally. Install the keybinds on the Niri page; each runs a `halvex` command.", column![]),
                    setting(&l, "While selecting a region", "Enter confirms, Escape cancels.", column![]),
                ]
            )
        ),
    ]
    .spacing(24)
    .into()
}

fn storage_page(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let free = storage::free_bytes(&s.output_dir).map_or_else(|| "unknown".to_string(), super::format_size);
    section(
        &l,
        "Where recordings go",
        group(
            &l,
            vec![
                setting(&l, "Folder", &s.output_dir.display().to_string(), action(&l, Some("folder"), "Change", Kind::Secondary, Some(Message::PickFolder))),
                info(app, "Free space", free),
            ],
        ),
    )
}

fn niri_page(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let version = niri::version().unwrap_or_else(|_| "not detected".into());
    let monitors = if app.outputs.is_empty() {
        "none found".to_string()
    } else {
        app.outputs.iter().map(|o| format!("{} {}×{}", o.name, o.width, o.height)).collect::<Vec<_>>().join(", ")
    };
    let snippet = niri::config_snippet(s);
    let install = action(
        &l,
        None,
        if app.niri_installed { "Update" } else { "Install" },
        Kind::Primary,
        Some(Message::InstallNiri),
    );
    column![
        section(&l, "Compositor", group(&l, vec![info(app, "Version", version), info(app, "Monitors", monitors), setting(&l, "Configuration", if app.niri_installed { "Included from config.kdl" } else { "Not installed" }, install)])),
        section(
            &l,
            "Window rules and keybinds",
            column![
                container(text(snippet.clone()).size(12).font(crate::style::mono()).color(l.text2)).padding(14).width(Length::Fill).style(l.card()),
                container(action(&l, None, "Copy", Kind::Secondary, Some(Message::Copy(snippet)))).align_right(Length::Fill),
            ]
            .spacing(8)
        ),
        section(
            &l,
            "About the control panel",
            group(&l, vec![setting(&l, "Kept out of recordings", "niri cannot hide an overlay from a screencast, it can only paint a black box over it. So the panel is shown only where the video cannot contain it: outside the area of a region recording, or while recording a window. A whole-monitor recording shows no panel; use the keybinds, the tray icon or the bar widget.", column![])])
        ),
    ]
    .spacing(24)
    .into()
}

fn about(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let rows = vec![
        info(app, "Version", env!("CARGO_PKG_VERSION").to_string()),
        info(app, "License", "GPL-3.0-or-later".into()),
        info(app, "GStreamer", gst::version_string().to_string()),
        info(app, "Capture", "xdg-desktop-portal ScreenCast → PipeWire".into()),
        info(app, "Interface", "iced".into()),
    ];
    let _ = (Command::Open, Column::<Message>::new);
    section(&l, "Halvex", group(&l, rows))
}
