//! The record page: what to capture, with what sound, at which quality.

use super::{
    format_duration, record_bar,
    widgets::{action, choose, group, pill, section, segmented, setting, switch, tile, tile_sized, Choice, Kind},
};
use crate::{
    app::{App, Change, Message, Page},
};
use iced::{
    widget::{button, column, container, image, row, scrollable, text, Column, Row},
    Alignment, ContentFit, Element, Length,
};
use halvex_core::{
    config::{Container, Quality, Source},
    encoder,
};

const FPS: [(u32, &str); 4] = [(24, "24"), (30, "30"), (60, "60"), (144, "144")];
const HEIGHTS: [(u32, &str); 6] = [
    (0, "Same as source"),
    (2160, "2160p (4K)"),
    (1440, "1440p"),
    (1080, "1080p"),
    (720, "720p"),
    (480, "480p"),
];

fn summary(app: &App) -> String {
    let s = &app.settings;
    let source = match s.source {
        Source::Display => "Entire display",
        Source::Monitor => "Monitor",
        Source::Window => "Window",
        Source::Region => "Region",
    };
    let audio = match (s.record_mic, s.record_system) {
        (true, true) => "microphone and system audio",
        (true, false) => "microphone",
        (false, true) => "system audio",
        (false, false) => "no audio",
    };
    format!("{source} · {audio} · {} fps · {}", s.fps, s.container.extension().to_uppercase())
}

/// The page is laid out in two columns from this width (of the page itself, without the sidebar).
const TWO_COLUMNS_FROM: f32 = 1000.0;

/// The three audio tiles in a row share one height: room for a title and two lines.
const AUDIO_TILE_H: Option<f32> = Some(66.0);

/// Keeps `content` no wider than `max` and in the middle of the space it is given. (A container that is both
/// width-limited and centred stays at the left, because the limit shrinks the container itself.)
pub fn centred<'a>(content: impl Into<Element<'a, Message>>, max: f32) -> Element<'a, Message> {
    container(container(content).max_width(max)).width(Length::Fill).center_x(Length::Fill).into()
}

/// `width` is the width of the page area, so the layout can use a wide window.
pub fn view(app: &App, compact: bool, width: f32) -> Element<'_, Message> {
    let l = app.look;
    let s = &app.settings;
    let _ = compact;
    let wide = width >= TWO_COLUMNS_FROM;

    let header = row![
        container(l.heading(summary(app))).width(Length::Fill),
        action(&l, Some("camera"), "Screenshot", Kind::Secondary, Some(Message::Command(crate::cli::Command::Screenshot))),
    ]
    .align_y(Alignment::Center);

    // --- source ---
    let src = |icon: &str, title: &str, detail: &str, value: Source| {
        tile(&l, icon, title, detail, s.source == value, Message::Change(Change::Source(value)))
    };
    let sources = column![
        row![
            src("monitors", "Entire display", "Every monitor", Source::Display),
            src("monitor", "Monitor", "One screen", Source::Monitor),
        ]
        .spacing(10),
        row![
            src("window", "Window", "Pick one", Source::Window),
            src("region", "Region", "Drag an area", Source::Region),
        ]
        .spacing(10),
    ]
    .spacing(10);
    let mut source_block = Column::new().spacing(12).push(sources);
    if s.source == Source::Monitor && app.outputs.len() > 1 {
        let chips = app.outputs.iter().map(|o| {
            let active = s.monitor == o.name;
            let hz = o.refresh_hz.map_or_else(String::new, |hz| format!(" · {hz:.0} Hz"));
            button(
                column![l.body(o.name.clone()).font(crate::style::semibold()), l.caption(format!("{}×{}{hz}", o.width, o.height))].spacing(1),
            )
            .padding([10, 14])
            .style(l.tile(active))
            .on_press(Message::Change(Change::Monitor(o.name.clone())))
            .into()
        });
        source_block = source_block.push(Row::with_children(chips).spacing(10));
    }

    // --- audio and camera ---
    let mic_note = if s.mic_device.starts_with("bluez")
        || (s.mic_device.is_empty() && app.devices.microphones.iter().any(|d| d.is_default && d.name.starts_with("bluez")))
    {
        "Bluetooth: call mode"
    } else {
        "Your voice"
    };
    // Three tiles side by side when the page is one column; stacked, full width, in the narrower left column.
    let audio_tile = |icon: &str, title: &str, detail: &str, on: bool, change: Change, height: Option<f32>| {
        tile_sized(&l, icon, title, detail, on, Message::Change(change), height)
    };
    let h = if wide { None } else { AUDIO_TILE_H };
    let tiles = [
        audio_tile(if s.record_mic { "mic" } else { "mic-off" }, "Microphone", mic_note, s.record_mic, Change::Mic(!s.record_mic), h),
        audio_tile(if s.record_system { "speaker" } else { "speaker-off" }, "System audio", "Everything you hear", s.record_system, Change::System(!s.record_system), h),
        audio_tile("webcam", "Camera", "Picture in a corner", s.camera, Change::Camera(!s.camera), h),
    ];
    let toggles: Element<'_, Message> = if wide { column(tiles).spacing(10).into() } else { row(tiles).spacing(10).into() };
    let mut audio_block = Column::new().spacing(12).push(toggles);
    let mut devices = Vec::new();
    if s.record_mic {
        let mut options = vec![Choice::new(String::new(), "Default")];
        options.extend(app.devices.microphones.iter().map(|d| Choice::new(d.name.clone(), d.description.clone())));
        devices.push(setting(&l, "Microphone", "", choose(&l, options, &s.mic_device, |v| Message::Change(Change::MicDevice(v)))));
    }
    if s.record_system {
        let mut options = vec![Choice::new(String::new(), "Default")];
        options.extend(app.devices.outputs.iter().map(|d| Choice::new(d.name.clone(), d.description.clone())));
        devices.push(setting(&l, "Output to capture", "", choose(&l, options, &s.system_device, |v| Message::Change(Change::SystemDevice(v)))));
    }
    if s.camera {
        let mut options = vec![Choice::new(String::new(), "First camera")];
        options.extend(app.cameras.iter().map(|c| Choice::new(c.path.display().to_string(), c.name.clone())));
        devices.push(setting(&l, "Camera", "", choose(&l, options, &s.camera_device, |v| Message::Change(Change::CameraDevice(v)))));
    }
    if !devices.is_empty() {
        audio_block = audio_block.push(group(&l, devices));
    }

    // --- quality ---
    let containers = [(Container::Mp4, "MP4"), (Container::Mkv, "MKV"), (Container::Webm, "WebM")];
    let qualities = [(Quality::Low, "Low"), (Quality::Balanced, "Balanced"), (Quality::High, "High"), (Quality::Lossless, "Lossless")];
    let mut quality_rows = vec![
        setting(&l, "Frame rate", "", segmented(&l, &FPS, &s.fps, |v| Message::Change(Change::Fps(v)))),
        setting(&l, "Format", "", segmented(&l, &containers, &s.container, |v| Message::Change(Change::Container(v)))),
        setting(&l, "Quality", "", segmented(&l, &qualities, &s.quality, |v| Message::Change(Change::Quality(v)))),
    ];
    let more_label = if app.more { "Fewer options" } else { "More options" };
    let more = button(
        row![text(more_label).size(l.fs(13.0)).color(l.text2), l.icon("chevron-down", 14.0, l.text2)].spacing(6).align_y(Alignment::Center),
    )
    .padding([6, 10])
    .style(l.ghost())
    .on_press(Message::ToggleMore);
    if app.more {
        let heights: Vec<_> = HEIGHTS.iter().map(|(v, name)| Choice::new(*v, *name)).collect();
        quality_rows.push(setting(&l, "Resolution", "Scale the video down; never up", choose(&l, heights, &s.height, |v| Message::Change(Change::Height(v)))));
        let mut encoders = vec![Choice::new("auto".to_string(), "Automatic")];
        encoders.extend(
            encoder::available()
                .iter()
                .filter(|e| e.codec.fits(s.container))
                .map(|e| Choice::new(e.id.to_string(), e.label)),
        );
        quality_rows.push(setting(&l, "Encoder", "Automatic picks the fastest that fits", choose(&l, encoders, &s.encoder, |v| Message::Change(Change::Encoder(v)))));
        quality_rows.push(setting(
            &l,
            "Folder",
            &s.output_dir.display().to_string(),
            action(&l, Some("folder"), "Change", Kind::Secondary, Some(Message::PickFolder)),
        ));
        quality_rows.push(setting(&l, "Show the mouse cursor", "", switch(&l, s.show_cursor, |v| Message::Change(Change::Cursor(v)))));
    }

    // --- recent ---
    let mut recent = Column::new().spacing(8);
    let latest: Vec<_> = {
        let mut items = app.library.items.iter().collect::<Vec<_>>();
        items.sort_by_key(|i| std::cmp::Reverse(i.entry.modified));
        items.into_iter().take(if wide { 5 } else { 3 }).collect()
    };
    for item in &latest {
        let path = item.entry.path.clone();
        let thumb: Element<'_, Message> = match &item.thumb {
            Some(handle) => image(handle.clone()).width(96).height(54).content_fit(ContentFit::Cover).border_radius(l.radius - 4.0).into(),
            None => container(l.icon("record", 16.0, l.muted)).center(Length::Fill).width(96).height(54).style(l.thumb()).into(),
        };
        let name = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let detail = match &item.info {
            Some(i) if i.seconds > 0.0 => format!("{} · {}", format_duration(i.seconds), super::format_size(item.entry.size)),
            _ => super::format_size(item.entry.size),
        };
        recent = recent.push(
            button(row![thumb, column![l.body(name), l.caption(detail)].spacing(2)].spacing(14).align_y(Alignment::Center))
                .padding(8)
                .width(Length::Fill)
                .style(l.row())
                .on_press(Message::ShowRecording(path)),
        );
    }

    let source_section = section(&l, "Source", source_block);
    let audio_section = section(&l, "Audio and camera", audio_block);
    let quality_section = section(&l, "Quality", column![group(&l, quality_rows), container(more).align_right(Length::Fill)].spacing(6));
    let recent_section = (!latest.is_empty()).then(|| {
        section(
            &l,
            "Recent",
            column![recent, container(action(&l, None, "See all recordings", Kind::Ghost, Some(Message::Navigate(Page::Library)))).align_right(Length::Fill)].spacing(6),
        )
    });
    let _ = pill;
    let page: Element<'_, Message> = if wide {
        // Wide window: what to record on the left, how and what came before on the right.
        let left = column![source_section, audio_section].spacing(26).width(Length::FillPortion(1));
        let mut right = Column::new().spacing(26).push(quality_section).width(Length::FillPortion(1));
        if let Some(recent) = recent_section {
            right = right.push(recent);
        }
        // The heading runs across both columns, so they start level with each other.
        centred(column![header, row![left, right].spacing(36)].spacing(26).padding([28, 32]), 1280.0)
    } else {
        let mut page = Column::new().spacing(26).push(header).push(source_section).push(audio_section).push(quality_section);
        if let Some(recent) = recent_section {
            page = page.push(recent);
        }
        centred(page.padding([28, 32]), 820.0)
    };
    let body = scrollable(page).height(Length::Fill);
    column![body, container(record_bar(app)).padding([6, 0])].into()
}
