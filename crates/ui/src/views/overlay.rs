//! The overlays: the countdown, the floating recording panel and the region selector.
//!
//! The panel is a layer-shell surface on the overlay layer rather than a toplevel window:
//! it is visible on every niri workspace, stays above fullscreen windows and never takes
//! keyboard focus. niri cannot hide a surface from a screencast without painting a black box
//! over it, so the panel is only shown where the video cannot contain it: outside a recorded
//! region, or for a window recording. For a whole-monitor recording nothing is shown.

use crate::{
    app::{App, Message},
    cli::Command,
    region::{Rect, Selector},
    style::mono,
    views::{format_duration, widgets::{action, Kind}},
};
use iced::{
    widget::{button, canvas, container, mouse_area, row, space, stack, text},
    Alignment, Element, Length,
};
use halvex_core::{
    config::{Corner, PanelMode, Settings},
    niri::Output,
    recording::{AudioKind, RecordingPlan},
};

/// Space the panel may take up in logical pixels, margins included. Generous on purpose.
const PANEL_W: i64 = 420;
const PANEL_H: i64 = 150;

/// A corner whose panel area does not touch `region` (x, y, w, h in logical pixels of an
/// output of `screen` size). The preferred corner wins when it is free.
pub fn free_corner(preferred: Corner, screen: (i64, i64), region: (i64, i64, i64, i64)) -> Option<Corner> {
    let (w, h) = screen;
    let (rx, ry, rw, rh) = region;
    let area = |c: Corner| match c {
        Corner::TopLeft => (0, 0),
        Corner::TopRight => (w - PANEL_W, 0),
        Corner::BottomLeft => (0, h - PANEL_H),
        Corner::BottomRight => (w - PANEL_W, h - PANEL_H),
    };
    let free = |c: Corner| {
        let (px, py) = area(c);
        px >= rx + rw || px + PANEL_W <= rx || py >= ry + rh || py + PANEL_H <= ry
    };
    [preferred, Corner::TopRight, Corner::BottomRight, Corner::TopLeft, Corner::BottomLeft]
        .into_iter()
        .find(|c| free(*c))
}

/// Where the panel can be shown without ending up in the video, if anywhere.
/// Where the controls go: a corner, and a monitor of their own if they should not be on the recorded one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub corner: Corner,
    /// `None` is the monitor being recorded (or the last one used).
    pub output: Option<String>,
}

/// Where to show the controls, in order of preference: outside the recorded area; on a monitor that is not
/// being recorded; and, only if the user asked for it, in the picture anyway.
pub fn spot(settings: &Settings, plan: &RecordingPlan, outputs: &[Output]) -> Option<Spot> {
    use halvex_core::config::Source;
    if let Some(corner) = placement(settings, plan, outputs) {
        return Some(Spot { corner, output: None });
    }
    if matches!(settings.source, Source::Monitor | Source::Region) {
        let recorded = if !settings.monitor.is_empty() {
            Some(settings.monitor.as_str())
        } else {
            (outputs.len() == 1).then(|| outputs[0].name.as_str())
        };
        if let Some(other) = recorded.and_then(|r| outputs.iter().find(|o| o.name != r)) {
            return Some(Spot { corner: settings.panel_corner, output: Some(other.name.clone()) });
        }
    }
    settings.panel_in_video.then(|| Spot { corner: settings.panel_corner, output: None })
}

pub fn placement(settings: &Settings, plan: &RecordingPlan, outputs: &[Output]) -> Option<Corner> {
    use halvex_core::config::Source;
    match settings.source {
        Source::Window => Some(settings.panel_corner),
        Source::Region => {
            let output = if settings.monitor.is_empty() {
                (outputs.len() == 1).then(|| outputs.first()).flatten()
            } else {
                outputs.iter().find(|o| o.name == settings.monitor)
            }?;
            let crop = plan.crop?;
            let scale = if output.scale > 0.0 { output.scale } else { 1.0 };
            let logical = |v: u32| (f64::from(v) / scale).round() as i64;
            // Round outwards so the estimate never undershoots the cropped area.
            let region = (
                (f64::from(crop.x) / scale).floor() as i64,
                (f64::from(crop.y) / scale).floor() as i64,
                logical(crop.width) + 2,
                logical(crop.height) + 2,
            );
            free_corner(settings.panel_corner, (i64::from(output.width), i64::from(output.height)), region)
        }
        _ => None,
    }
}


/// The size of the panel's layer surface.
pub fn panel_size(mode: PanelMode) -> (u32, u32) {
    match mode {
        PanelMode::Minimal => (176, 52),
        _ => (404, 60),
    }
}

fn level_fraction(peak: f64) -> f32 {
    ((peak + 60.0) / 60.0).clamp(0.0, 1.0) as f32
}

pub fn countdown(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let n = match app.phase {
        crate::app::Phase::Countdown(n) => n,
        _ => 0,
    };
    let body = container(text(n.to_string()).size(84).font(crate::style::bold()).color(l.text))
        .center(Length::Fill)
        .style({
            let (bg, edge, accent) = (l.elevated, l.border, l.accent);
            move |_: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(iced::Color { a: 0.94, ..bg })),
                border: iced::Border { color: if n > 0 { accent } else { edge }, width: 3.0, radius: 90.0.into() },
                ..Default::default()
            }
        });
    mouse_area(body).on_press(Message::CancelPending).into()
}

pub fn panel(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let paused = app.phase == crate::app::Phase::Paused;
    let elapsed = app.recorder.as_ref().map_or(0.0, |r| r.elapsed().as_secs_f64());
    let dot = container(space().width(10).height(10)).style({
        let color = if paused { l.warning } else { l.record };
        move |_: &iced::Theme| container::Style {
            background: Some(iced::Background::Color(color)),
            border: iced::border::rounded(5),
            ..Default::default()
        }
    });
    let time = text(format_duration(elapsed)).size(16).font(mono()).color(l.text);
    let stop = action(&l, Some("stop"), "", Kind::Danger, Some(Message::Command(Command::Stop)));
    let minimal = app.settings.panel == PanelMode::Minimal;
    let mut content = row![dot, time].spacing(10).align_y(Alignment::Center);
    if !minimal {
        let plan = app.recorder.as_ref().map(|r| r.plan());
        let meter = |peak: f64| -> Element<'_, Message> {
            let height = 28.0;
            let fill = level_fraction(peak) * height;
            container(
                container(space().width(5).height(fill)).style({
                    let c = if level_fraction(peak) > 0.85 { l.warning } else { l.success };
                    move |_: &iced::Theme| container::Style {
                        background: Some(iced::Background::Color(c)),
                        border: iced::border::rounded(2),
                        ..Default::default()
                    }
                }),
            )
            .height(height)
            .align_bottom(Length::Fill)
            .style(l.thumb())
            .into()
        };
        let mute = |kind: AudioKind, on: bool, icon: &str, off_icon: &str, muted: bool, peak: f64| -> Element<'_, Message> {
            let _ = on;
            row![
                button(l.icon(if muted { off_icon } else { icon }, 16.0, if muted { l.warning } else { l.text }))
                    .padding(8)
                    .style(l.ghost())
                    .on_press(Message::ToggleMute(kind)),
                meter(if muted { -60.0 } else { peak })
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into()
        };
        content = content.push(space().width(Length::Fill));
        if plan.is_some_and(|p| p.audio.iter().any(|a| a.kind == AudioKind::Microphone)) {
            content = content.push(mute(AudioKind::Microphone, true, "mic", "mic-off", app.muted.0, app.panel.levels.0));
        }
        if plan.is_some_and(|p| p.audio.iter().any(|a| a.kind == AudioKind::System)) {
            content = content.push(mute(AudioKind::System, true, "speaker", "speaker-off", app.muted.1, app.panel.levels.1));
        }
        content = content.push(
            action(&l, Some(if paused { "play" } else { "pause" }), "", Kind::Secondary, Some(Message::TogglePause)),
        );
    } else {
        content = content.push(space().width(Length::Fill));
    }
    content = content.push(stop);
    container(content.padding([0, 12]).align_y(Alignment::Center))
        .center_y(Length::Fill)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(l.panel())
        .into()
}

pub fn region<'a>(app: &'a App, output: &str) -> Element<'a, Message> {
    let l = app.look;
    let selected: Option<Rect> = app.region.as_ref().filter(|(o, _)| o == output).map(|(_, r)| *r);
    let surface = canvas(Selector { output: output.to_string(), selected, look: l })
        .width(Length::Fill)
        .height(Length::Fill);
    let hint = container(
        container(l.secondary_text("Drag to select an area   ·   Enter to confirm   ·   Esc to cancel"))
            .padding([8, 16])
            .style(l.panel()),
    )
    .center_x(Length::Fill)
    .padding(iced::Padding { top: 48.0, ..Default::default() });
    let mut layers: Vec<Element<'a, Message>> = vec![surface.into(), hint.into()];
    if selected.is_some() {
        let confirm = "Record";
        let bar = row![
            action(&l, None, "Cancel", Kind::Secondary, Some(Message::RegionCancel)),
            action(&l, None, confirm, Kind::Primary, Some(Message::RegionConfirm)),
        ]
        .spacing(8);
        layers.push(
            container(container(bar).padding(8).style(l.panel()))
                .center_x(Length::Fill)
                .align_bottom(Length::Fill)
                .padding(iced::Padding { bottom: 56.0, ..Default::default() })
                .into(),
        );
    }
    stack(layers).into()
}

#[cfg(test)]
mod tests {
    fn output(name: &str, x: i32) -> halvex_core::niri::Output {
        halvex_core::niri::Output { name: name.into(), description: String::new(), x, y: 0, width: 1920, height: 1080, scale: 1.0, refresh_hz: None }
    }

    fn plan_of(crop: Option<halvex_core::recording::Rect>) -> halvex_core::recording::RecordingPlan {
        halvex_core::recording::RecordingPlan {
            video: Vec::new(),
            canvas: (1920, 1080),
            crop,
            size: (1920, 1080),
            fps: 60,
            camera: None,
            audio: Vec::new(),
            audio_offset_ms: 0,
            // Any entry will do: the placement never looks at it, and this avoids probing the machine.
            encoder: &halvex_core::encoder::ENCODERS[0],
            quality: halvex_core::config::Quality::Balanced,
            container: halvex_core::config::Container::Mp4,
        }
    }

    #[test]
    fn controls_go_to_the_monitor_that_is_not_being_recorded() {
        use halvex_core::config::{Settings, Source};
        let outputs = [output("A", 0), output("B", 1920)];
        let mut s = Settings::default();
        s.source = Source::Monitor;
        s.monitor = "A".into();
        assert_eq!(super::spot(&s, &plan_of(None), &outputs), Some(super::Spot { corner: s.panel_corner, output: Some("B".into()) }));
        s.monitor = "B".into();
        assert_eq!(super::spot(&s, &plan_of(None), &outputs).unwrap().output.as_deref(), Some("A"));
    }

    #[test]
    fn one_monitor_has_no_second_place_unless_asked() {
        use halvex_core::config::{Settings, Source};
        let outputs = [output("A", 0)];
        let mut s = Settings::default();
        s.source = Source::Monitor;
        assert_eq!(super::spot(&s, &plan_of(None), &outputs), None);
        s.panel_in_video = true;
        assert_eq!(super::spot(&s, &plan_of(None), &outputs), Some(super::Spot { corner: s.panel_corner, output: None }));
    }

    #[test]
    fn a_window_recording_and_a_free_region_corner_keep_the_controls_on_the_same_monitor() {
        use halvex_core::config::{Settings, Source};
        let outputs = [output("A", 0), output("B", 1920)];
        let mut s = Settings::default();
        s.source = Source::Window;
        assert_eq!(super::spot(&s, &plan_of(None), &outputs).unwrap().output, None);
    }

    #[test]
    fn an_entire_display_recording_has_nowhere_to_hide_the_controls() {
        use halvex_core::config::{Settings, Source};
        let outputs = [output("A", 0), output("B", 1920)];
        let mut s = Settings::default();
        s.source = Source::Display;
        assert_eq!(super::spot(&s, &plan_of(None), &outputs), None);
    }

    use super::{free_corner, level_fraction};
    use halvex_core::config::Corner;

    #[test]
    fn panel_avoids_the_recorded_region() {
        let screen = (1920, 1080);
        // Region in the top-left: the preferred bottom-right corner is free.
        assert_eq!(free_corner(Corner::BottomRight, screen, (100, 100, 800, 450)), Some(Corner::BottomRight));
        // Region covering the bottom-right: another corner is chosen.
        let c = free_corner(Corner::BottomRight, screen, (1000, 500, 900, 560)).unwrap();
        assert_ne!(c, Corner::BottomRight);
        // Region is the whole screen: nowhere to put it.
        assert_eq!(free_corner(Corner::BottomRight, screen, (0, 0, 1920, 1080)), None);
        // Region that touches every corner strip leaves nothing.
        assert_eq!(free_corner(Corner::TopLeft, screen, (0, 0, 1920, 1000)), None);
    }

    #[test]
    fn meter_range() {
        assert_eq!(level_fraction(-350.0), 0.0);
        assert_eq!(level_fraction(0.0), 1.0);
        assert!((level_fraction(-30.0) - 0.5).abs() < 1e-9);
    }
}
