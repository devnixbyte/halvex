//! Settings, as pages inside the main window.

use super::{
    appearance,
    widgets::{action, choose, format_buttons, group, rate_buttons, section, setting, switch, Choice, Kind},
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
    desktop::{self, Desktop},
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
            button(text(p.label()).size(l.fs(13.0)).center())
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
        SettingsPage::Niri => match desktop::current() {
            Desktop::Kde => kde_page(app),
            _ => niri_page(app),
        },
        SettingsPage::About => about(app),
    };
    let page = column![l.title("Settings"), container(tabs).padding(3).style(l.card()), body].spacing(20).padding([28, 32]);
    scrollable(super::dashboard::centred(page, 900.0)).height(Length::Fill).into()
}

fn general(app: &App) -> Element<'_, Message> {
    let (l, s) = (app.look, &app.settings);
    let countdowns = vec![Choice::new(0, "Off"), Choice::new(3, "3 seconds"), Choice::new(5, "5 seconds"), Choice::new(10, "10 seconds")];
    let backup = group(
        &l,
        vec![
            setting(&l, "Save the settings to a file", "To keep a copy or move them to another computer", action(&l, Some("download"), "Export…", Kind::Secondary, Some(Message::ExportSettings))),
            setting(&l, "Load settings from a file", "Replaces the current settings; screen-share permissions stay as they are", action(&l, Some("folder"), "Import…", Kind::Secondary, Some(Message::ImportSettings))),
        ],
    );
    column![section(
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
    ), section(&l, "Backup", backup)]
    .spacing(24)
    .into()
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
                    setting(&l, "Position", "On a second monitor, they go there while you record the other one", choose(&l, corners(), &s.panel_corner, |v| Message::Change(Change::PanelCorner(v)))),
                    setting(&l, "Show them in the video if there is no other place", "Otherwise nothing is shown when the controls would be recorded", switch(&l, s.panel_in_video, |v| Message::Change(Change::PanelInVideo(v)))),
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

/// The "Test" row, and below it the live picture while the test runs. Nothing is recorded or saved.
fn audio_test_rows(app: &App, system: bool) -> Vec<Element<'_, Message>> {
    let l = app.look;
    let what = if system { "system audio" } else { "microphone" };
    let running = app.audio_test.as_ref().filter(|t| t.system == system);
    let (label, kind) = if running.is_some() { ("Stop test", Kind::Secondary) } else { ("Start test", Kind::Primary) };
    let idle = app.phase == crate::app::Phase::Idle;
    let reading = running.map(|t| t.meter.reading());
    let (message, alert) = match &reading {
        Some(r) => super::meter::verdict(r, if system { "system audio" } else { "microphone" }),
        None if !idle => ("Not while recording.".to_string(), false),
        None => ("Listen to the input and watch it move. Nothing is recorded.".to_string(), false),
    };
    let color = if alert { l.warning } else { l.muted };
    let button = action(&l, None, label, kind, idle.then_some(Message::AudioTest(system)));
    let mut rows = vec![setting(&l, &format!("Test the {what}"), "", button)];
    let hold = running.map_or(halvex_core::audio::meter::FLOOR_DB, |t| t.hold_db);
    let picture = super::meter::view(&l, reading.and_then(Result::ok), hold);
    rows.push(column![picture, text(message).size(l.fs(12.0)).color(color)].spacing(8).into());
    rows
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
                    setting(&l, "Frame rate", &s.rate_hint(&app.outputs), rate_buttons(&l, s, &app.outputs)),
                    setting(&l, "Format", container_hint(s.container), format_buttons(&l, s)),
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
        container(text(format!("{} ms", s.audio_offset_ms)).size(l.fs(13.0)).color(l.text2)).width(64).align_right(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let mut mic_rows = vec![
        setting(&l, "Record microphone", "", switch(&l, s.record_mic, |v| Message::Change(Change::Mic(v)))),
        setting(&l, "Device", "", choose(&l, mics, &s.mic_device, |v| Message::Change(Change::MicDevice(v)))),
    ];
    mic_rows.extend(audio_test_rows(app, false));
    let mut system_rows = vec![
        setting(&l, "Record system audio", "Captures what the chosen output plays", switch(&l, s.record_system, |v| Message::Change(Change::System(v)))),
        setting(&l, "Output", "", choose(&l, outs, &s.system_device, |v| Message::Change(Change::SystemDevice(v)))),
    ];
    system_rows.extend(audio_test_rows(app, true));
    column![
        section(&l, "Microphone", group(&l, mic_rows)),
        section(&l, "System audio", group(&l, system_rows)),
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
                text_input("Mod+Alt+R", &value).on_input(move |t| Message::Change(Change::Shortcut(id.clone(), t))).padding([6, 10]).size(l.fs(13.0)).width(180),
            )
        })
        .collect();
    let kde = desktop::current() == Desktop::Kde;
    let (heading, how) = if kde {
        (
            "Keys Halvex asks KDE for (change them in System Settings → Shortcuts)",
            "Wayland apps cannot grab keys on their own. Halvex registers these actions with KDE at start-up; once KDE has them, its settings are the ones that count.",
        )
    } else {
        (
            "Keys (niri syntax, for example Mod+Alt+R)",
            "Wayland apps cannot grab keys globally. Install the keybinds on the Niri page; each runs a `halvex` command.",
        )
    };
    column![
        section(&l, heading, group(&l, rows)),
        section(
            &l,
            "How shortcuts work",
            group(
                &l,
                vec![
                    setting(&l, if kde { "Global keys come from KDE" } else { "Global keys come from niri" }, how, column![]),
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
    let r = &s.retention;
    let days: Vec<Choice<u32>> = [(0u32, "Never"), (30, "30 days"), (60, "60 days"), (90, "90 days"), (180, "6 months"), (365, "1 year")]
        .iter()
        .map(|(v, n)| Choice::new(*v, *n))
        .collect();
    let sizes: Vec<Choice<u32>> = [(0u32, "No limit"), (10, "10 GB"), (25, "25 GB"), (50, "50 GB"), (100, "100 GB"), (250, "250 GB"), (500, "500 GB")]
        .iter()
        .map(|(v, n)| Choice::new(*v, *n))
        .collect();
    let tidy = group(
        &l,
        vec![
            setting(&l, "Remove old recordings by themselves", "Moves them to the trash when Halvex starts, never deletes them for good", switch(&l, r.auto, |v| Message::Change(Change::RetentionAuto(v)))),
            setting(&l, "Older than", "Recordings from the last day are never touched", choose(&l, days, &r.max_age_days, |v| Message::Change(Change::RetentionDays(v)))),
            setting(&l, "Keep the library under", "Removes the oldest first until it fits", choose(&l, sizes, &r.max_total_gb, |v| Message::Change(Change::RetentionGb(v)))),
            setting(&l, "Always keep favourites", "", switch(&l, r.keep_favorites, |v| Message::Change(Change::RetentionFavs(v)))),
            setting(&l, "See what these rules would remove", "Nothing is moved until you confirm", action(&l, None, "Review…", Kind::Secondary, Some(Message::CleanupReview))),
        ],
    );
    let mut page = column![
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
        ),
        section(&l, "Keep the library tidy", tidy),
    ]
    .spacing(24);
    if let Some(plan) = &app.cleanup {
        let total: u64 = plan.iter().map(|c| c.size).sum();
        let mut list = Column::new().spacing(6);
        for c in plan.iter().take(8) {
            let why = match c.reason {
                halvex_core::tidy::Reason::TooOld => "older than the limit",
                halvex_core::tidy::Reason::OverLimit => "over the size limit",
            };
            let name = c.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            list = list.push(row![l.body(name).width(Length::Fill), l.caption(format!("{} · {why}", super::format_size(c.size)))].spacing(12));
        }
        if plan.len() > 8 {
            list = list.push(l.caption(format!("and {} more", plan.len() - 8)));
        }
        page = page.push(
            container(
                column![
                    l.heading(format!("{} {} would go to the trash ({})", plan.len(), if plan.len() == 1 { "recording" } else { "recordings" }, super::format_size(total))),
                    list,
                    row![
                        action(&l, Some("trash"), "Move to the trash", Kind::Danger, Some(Message::CleanupConfirm)),
                        action(&l, None, "Keep them", Kind::Secondary, Some(Message::CleanupCancel)),
                    ]
                    .spacing(8),
                ]
                .spacing(12),
            )
            .padding(16)
            .style(l.card()),
        );
    }
    page.into()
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
                container(text(snippet.clone()).size(l.fs(12.0)).font(crate::style::mono()).color(l.text2)).padding(14).width(Length::Fill).style(l.card()),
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

/// The version of KDE's shell, asked for once.
fn kde_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        std::process::Command::new("plasmashell")
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|v| v.trim().trim_start_matches("plasmashell").trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "not detected".into())
    })
}

fn kde_page(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let monitors = if app.outputs.is_empty() {
        "none found".to_string()
    } else {
        app.outputs.iter().map(|o| format!("{} {}×{}", o.name, o.width, o.height)).collect::<Vec<_>>().join(", ")
    };
    let keys: Element<'_, Message> = match &app.keys {
        None => group(&l, vec![setting(&l, "Global keys", "Asking KDE to register them…", column![])]),
        Some(Err(e)) => group(
            &l,
            vec![setting(&l, "Global keys", &format!("KDE did not accept them: {e}. The `halvex` commands still work from a launcher or a terminal."), column![])],
        ),
        Some(Ok(bound)) => group(
            &l,
            bound.iter().map(|b| info(app, &b.label, if b.keys.is_empty() { "no key set".to_string() } else { b.keys.clone() })).collect(),
        ),
    };
    column![
        section(&l, "Desktop", group(&l, vec![info(app, "Plasma", kde_version().to_string()), info(app, "Monitors", monitors), info(app, "Screenshots", "taken by spectacle".into())])),
        section(&l, "Global keys", keys),
        section(
            &l,
            "About the control panel",
            group(&l, vec![setting(&l, "Kept out of recordings", "A screen recording can include anything drawn above the windows, so the panel is shown only where the video cannot contain it: outside the area of a region recording, or while recording a window. A whole-monitor recording shows no panel; use the keys, the tray icon or the launcher actions.", column![])])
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
    let s = &app.settings;
    let mut updates = vec![
        setting(&l, "Look for a newer version", "Asks GitHub for the latest release of Halvex. Nothing about you is sent.", action(&l, None, "Check now", Kind::Secondary, Some(Message::CheckUpdates))),
        setting(&l, "Check by itself", "Once a day at most, when Halvex starts", switch(&l, s.check_updates, |v| Message::Change(Change::CheckUpdates(v)))),
    ];
    if let Some(status) = &app.update_status {
        let button: Element<'_, Message> = match &app.update_url {
            Some(url) => action(&l, Some("external"), "Open the download page", Kind::Primary, Some(Message::OpenUrl(url.clone()))).into(),
            None => column![].into(),
        };
        updates.push(setting(&l, status, "", button));
    }
    let report_note = match &app.report_path {
        Some(path) => format!("Saved as {}", path.display()),
        None => "A text file with your versions, settings and Halvex's recent log, with your name and folders removed. Read it before you send it.".to_string(),
    };
    let problems = group(&l, vec![setting(&l, "Save a problem report", &report_note, action(&l, Some("download"), "Save report", Kind::Secondary, Some(Message::SaveReport)))]);
    column![section(&l, "Halvex", group(&l, rows)), section(&l, "Updates", group(&l, updates)), section(&l, "Something wrong?", problems)].spacing(24).into()
}

/// One line under the format setting about what the chosen format is good for.
fn container_hint(container: Container) -> &'static str {
    match container {
        Container::Mp4 => "Plays almost everywhere",
        Container::Mkv => "Flexible; the safest while recording",
        Container::Webm => "For the web; VP9 or AV1 only",
        Container::Mov => "QuickTime, for Apple and many editors; H.264 or H.265",
        Container::Ts => "A cut-off file still plays; H.264 or H.265",
    }
}
