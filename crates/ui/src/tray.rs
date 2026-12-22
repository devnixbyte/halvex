//! StatusNotifierItem tray icon.

use crate::{app::Message, cli::Command, ext};
use ksni::blocking::TrayMethods;

/// What the tray icon shows. Each state has its own icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Ready: the app's logo.
    #[default]
    Idle,
    /// Choosing an area, waiting for the portal, or counting down.
    Preparing,
    Recording,
    Paused,
    /// The file is being finished.
    Saving,
}

impl State {
    const ALL: [State; 5] = [State::Idle, State::Preparing, State::Recording, State::Paused, State::Saving];

    fn svg(self) -> &'static [u8] {
        match self {
            State::Idle => include_bytes!("../../../data/dev.halvex.Halvex.svg"),
            State::Preparing => include_bytes!("../assets/tray/preparing.svg"),
            State::Recording => include_bytes!("../assets/tray/recording.svg"),
            State::Paused => include_bytes!("../assets/tray/paused.svg"),
            State::Saving => include_bytes!("../assets/tray/saving.svg"),
        }
    }

    fn describe(self) -> &'static str {
        match self {
            State::Idle => "Ready",
            State::Preparing => "Getting ready to record",
            State::Recording => "Recording",
            State::Paused => "Recording paused",
            State::Saving => "Saving the recording",
        }
    }
}

/// Sizes offered to the tray host, which picks the closest to what it draws.
const SIZES: [u32; 5] = [16, 24, 32, 48, 64];

/// One icon of a state at `size`, in the ARGB32 byte order the protocol uses.
fn render(svg: &[u8], size: u32) -> Option<ksni::Icon> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        data.extend_from_slice(&[c.alpha(), c.red(), c.green(), c.blue()]);
    }
    Some(ksni::Icon { width: size as i32, height: size as i32, data })
}

/// Every state's icons, drawn once. Drawn by us rather than looked up by name, so the icon theme (and
/// whatever the desktop shell cached for it earlier) cannot show the wrong picture.
fn icons(state: State) -> Vec<ksni::Icon> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<Vec<(i32, i32, Vec<u8>)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        State::ALL
            .iter()
            .map(|s| SIZES.iter().filter_map(|n| render(s.svg(), *n)).map(|i| (i.width, i.height, i.data)).collect())
            .collect()
    });
    let at = State::ALL.iter().position(|s| *s == state).unwrap_or(0);
    cache[at].iter().map(|(width, height, data)| ksni::Icon { width: *width, height: *height, data: data.clone() }).collect()
}

/// The icons drawn from an SVG made on the spot, kept by name so each is drawn once.
fn made_icons(key: &str, make: impl FnOnce() -> String) -> Vec<ksni::Icon> {
    use std::{collections::HashMap, sync::{Mutex, OnceLock}};
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<(i32, i32, Vec<u8>)>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Mutex::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = cache.entry(key.to_string()).or_insert_with(|| {
        let svg = make();
        SIZES.iter().filter_map(|n| render(svg.as_bytes(), *n)).map(|i| (i.width, i.height, i.data)).collect()
    });
    entry.iter().map(|(width, height, data)| ksni::Icon { width: *width, height: *height, data: data.clone() }).collect()
}

const TILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128"><defs><linearGradient id="tile" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2f3a40"/><stop offset="1" stop-color="#1c2327"/></linearGradient></defs><rect x="6" y="6" width="116" height="116" rx="30" fill="url(#tile)"/>"##;
const BRACKETS: &str = "M29 47 V29 H47 M81 29 H99 V47 M99 81 V99 H81 M47 99 H29 V81";

/// The red dot at the low point of its pulse: smaller and darker, so the icon seems to breathe.
fn dim_svg() -> String {
    format!(
        r##"{TILE}<path d="{BRACKETS}" fill="none" stroke="#a45f62" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/><circle cx="64" cy="64" r="13" fill="#a45f62"/></svg>"##
    )
}

/// Each digit as lines on a unit square (x across, y down), drawn with round ends.
fn glyph(digit: u32) -> &'static [&'static [(f32, f32)]] {
    match digit {
        0 => &[&[(0.2, 0.0), (0.8, 0.0), (1.0, 0.15), (1.0, 0.85), (0.8, 1.0), (0.2, 1.0), (0.0, 0.85), (0.0, 0.15), (0.2, 0.0)]],
        1 => &[&[(0.2, 0.2), (0.55, 0.0), (0.55, 1.0)]],
        2 => &[&[(0.0, 0.2), (0.2, 0.0), (0.8, 0.0), (1.0, 0.2), (1.0, 0.4), (0.0, 1.0), (1.0, 1.0)]],
        3 => &[&[(0.0, 0.1), (0.2, 0.0), (0.8, 0.0), (1.0, 0.15), (1.0, 0.35), (0.8, 0.5), (0.4, 0.5)], &[(0.8, 0.5), (1.0, 0.65), (1.0, 0.85), (0.8, 1.0), (0.2, 1.0), (0.0, 0.9)]],
        4 => &[&[(0.75, 1.0), (0.75, 0.0), (0.0, 0.7), (1.0, 0.7)]],
        5 => &[&[(1.0, 0.0), (0.1, 0.0), (0.0, 0.45), (0.7, 0.4), (1.0, 0.6), (1.0, 0.85), (0.8, 1.0), (0.2, 1.0), (0.0, 0.9)]],
        6 => &[&[(0.9, 0.05), (0.4, 0.0), (0.0, 0.4), (0.0, 0.85), (0.2, 1.0), (0.8, 1.0), (1.0, 0.85), (1.0, 0.6), (0.8, 0.45), (0.2, 0.45), (0.0, 0.6)]],
        7 => &[&[(0.0, 0.0), (1.0, 0.0), (0.4, 1.0)]],
        8 => &[&[(0.5, 0.5), (0.1, 0.35), (0.1, 0.1), (0.3, 0.0), (0.7, 0.0), (0.9, 0.1), (0.9, 0.35), (0.5, 0.5), (0.0, 0.7), (0.0, 0.9), (0.2, 1.0), (0.8, 1.0), (1.0, 0.9), (1.0, 0.7), (0.5, 0.5)]],
        _ => &[&[(0.1, 0.95), (0.6, 1.0), (1.0, 0.6), (1.0, 0.15), (0.8, 0.0), (0.2, 0.0), (0.0, 0.15), (0.0, 0.4), (0.2, 0.55), (0.8, 0.55), (1.0, 0.4)]],
    }
}

/// The countdown as an icon: the number being counted, large, in amber on the usual tile.
fn countdown_svg(n: u32) -> String {
    let digits: Vec<u32> = n.to_string().chars().filter_map(|c| c.to_digit(10)).collect();
    let (w, h, gap) = if digits.len() > 1 { (22.0, 44.0, 10.0) } else { (32.0, 54.0, 0.0) };
    let total = digits.len() as f32 * w + (digits.len() as f32 - 1.0) * gap;
    let mut paths = String::new();
    for (i, d) in digits.iter().enumerate() {
        let x0 = 64.0 - total / 2.0 + i as f32 * (w + gap);
        let y0 = 64.0 - h / 2.0;
        for line in glyph(*d) {
            let points: Vec<String> = line.iter().map(|(x, y)| format!("{:.1},{:.1}", x0 + x * w, y0 + y * h)).collect();
            paths.push_str(&format!(r##"<polyline points="{}" fill="none" stroke="#e5c07b" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/>"##, points.join(" ")));
        }
    }
    format!(r##"{TILE}<path d="{BRACKETS}" fill="none" stroke="#e5c07b" stroke-width="7" stroke-linecap="round" stroke-linejoin="round" opacity="0.55"/>{paths}</svg>"##)
}

pub struct Tray {
    pub state: State,
    /// Whole seconds recorded so far, not counting time paused.
    pub seconds: u64,
    /// While recording, flips to make the red dot pulse.
    pub pulse: bool,
    /// The number being counted down before a recording starts.
    pub countdown: Option<u32>,
}

impl Tray {
    /// The picture to show now.
    fn picture(&self) -> Vec<ksni::Icon> {
        match (self.state, self.countdown) {
            (State::Preparing, Some(n)) if (1..=99).contains(&n) => made_icons(&format!("count-{n}"), || countdown_svg(n)),
            (State::Recording, _) if !self.pulse => made_icons("recording-dim", dim_svg),
            _ => icons(self.state),
        }
    }
}

/// `1:02:03` from an hour on, otherwise `02:03`.
pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

impl Tray {
    /// The state in words, with the time once a recording exists.
    fn status_line(&self) -> String {
        match (self.state, self.countdown) {
            (State::Preparing, Some(n)) => format!("Starting in {n}"),
            (State::Recording | State::Paused | State::Saving, _) => {
                format!("{}  {}", self.state.describe(), clock(self.seconds))
            }
            _ => self.state.describe().into(),
        }
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "halvex".into()
    }

    fn title(&self) -> String {
        "Halvex".into()
    }

    fn icon_name(&self) -> String {
        // Only if no picture could be drawn, fall back to the installed icon.
        if self.picture().is_empty() { halvex_core::niri::APP_ID.into() } else { String::new() }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.picture()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "Halvex".into(), description: self.status_line(), ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        ext::emit(Message::Command(Command::Open));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let item = |label: &str, command: Command, enabled: bool| {
            ksni::MenuItem::from(StandardItem {
                label: label.into(),
                enabled,
                activate: Box::new(move |_: &mut Self| ext::emit(Message::Command(command))),
                ..Default::default()
            })
        };
        let mut items = Vec::new();
        if matches!(self.state, State::Recording | State::Paused | State::Saving) {
            // A line that only shows the time; it is greyed out because it does nothing.
            items.push(item(&self.status_line(), Command::Open, false));
            items.push(ksni::MenuItem::Separator);
        }
        items.extend([
            match self.state {
                State::Idle => item("Start recording", Command::Toggle, true),
                State::Preparing => item("Cancel", Command::Toggle, true),
                State::Recording | State::Paused => item("Stop recording", Command::Toggle, true),
                State::Saving => item("Saving…", Command::Toggle, false),
            },
            item(
                if self.state == State::Paused { "Resume" } else { "Pause" },
                Command::Pause,
                matches!(self.state, State::Recording | State::Paused),
            ),
            ksni::MenuItem::Separator,
            item("Open Halvex", Command::Open, true),
            item("Quit", Command::Quit, true),
        ]);
        items
    }
}

pub type Handle = ksni::blocking::Handle<Tray>;

pub fn spawn() -> Option<Handle> {
    Tray { state: State::Idle, seconds: 0, pulse: true, countdown: None }
        .spawn()
        .map_err(|e| tracing::warn!("no tray icon: {e}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(icon: &ksni::Icon, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * icon.width + x) * 4) as usize;
        [icon.data[i], icon.data[i + 1], icon.data[i + 2], icon.data[i + 3]]
    }

    #[test]
    fn every_state_draws_every_size_and_looks_different() {
        let all: Vec<_> = State::ALL.iter().map(|s| icons(*s)).collect();
        for set in &all {
            assert_eq!(set.len(), SIZES.len());
            for (icon, size) in set.iter().zip(SIZES) {
                assert_eq!((icon.width, icon.height), (size as i32, size as i32));
                assert_eq!(icon.data.len(), (size * size * 4) as usize);
            }
        }
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a[2].data, b[2].data, "two states share an icon");
            }
        }
    }

    #[test]
    fn the_colours_tell_the_states_apart() {
        let big = |s| icons(s).into_iter().find(|i| i.width == 64).unwrap();
        // [alpha, r, g, b]: recording is a red dot in the middle.
        let [a, r, g, b] = pixel(&big(State::Recording), 32, 32);
        assert!(a == 255 && r > 200 && g < 170 && b < 170, "recording centre is {r},{g},{b}");
        // Paused has an amber bar left of centre.
        let [a, r, g, b] = pixel(&big(State::Paused), 26, 32);
        assert!(a == 255 && r > 200 && g > 160 && b < 150, "pause bar is {r},{g},{b}");
        // Saving is teal where its arrow shaft is.
        let [a, r, g, b] = pixel(&big(State::Saving), 32, 26);
        assert!(a == 255 && g > r && b > r, "saving arrow is {r},{g},{b}");
        // The corners outside the rounded tile are transparent.
        assert_eq!(pixel(&big(State::Recording), 0, 0)[0], 0);
    }

    #[test]
    fn the_menu_and_tooltip_follow_the_state() {
        use ksni::Tray as _;
        let t = Tray { state: State::Paused, seconds: 3725, pulse: true, countdown: None };
        assert_eq!(t.tool_tip().description, "Recording paused  1:02:05");
        assert_eq!(clock(7), "00:07");
        assert_eq!(clock(754), "12:34");
        let labels: Vec<String> = t.menu().into_iter().filter_map(|m| match m {
            ksni::MenuItem::Standard(s) => Some(s.label),
            _ => None,
        }).collect();
        assert_eq!(labels[0], "Recording paused  1:02:05");
        assert!(labels.contains(&"Resume".to_string()));
        assert!(!Tray { state: State::Idle, seconds: 9, pulse: true, countdown: None }.status_line().contains(':'));
        assert!(t.icon_name().is_empty());
        assert!(!t.icon_pixmap().is_empty());
    }

    fn lit(icon: &ksni::Icon, x: i32, y: i32) -> bool {
        let i = ((y * icon.width + x) * 4) as usize;
        icon.data[i] == 255 && icon.data[i + 1] > 180 && icon.data[i + 2] > 140 && icon.data[i + 3] < 130
    }

    #[test]
    fn every_countdown_number_has_its_own_amber_picture() {
        let pictures: Vec<Vec<ksni::Icon>> = (1..=10).map(|n| Tray { state: State::Preparing, seconds: 0, pulse: true, countdown: Some(n) }.picture()).collect();
        for set in &pictures {
            assert_eq!(set.len(), SIZES.len());
        }
        for (i, a) in pictures.iter().enumerate() {
            for (j, b) in pictures.iter().enumerate().skip(i + 1) {
                assert_ne!(a[4].data, b[4].data, "{} and {} look the same", i + 1, j + 1);
            }
        }
        // Amber somewhere in the middle of the big picture, for a single digit and for 10.
        for set in [&pictures[2], &pictures[9]] {
            let big = &set[4];
            let amber = (16..48).flat_map(|y| (16..48).map(move |x| (x, y))).filter(|(x, y)| lit(big, *x, *y)).count();
            assert!(amber > 40, "only {amber} amber pixels");
        }
        assert_eq!(Tray { state: State::Preparing, seconds: 0, pulse: true, countdown: Some(3) }.status_line(), "Starting in 3");
    }

    #[test]
    fn the_recording_dot_pulses_between_two_pictures() {
        let bright = Tray { state: State::Recording, seconds: 0, pulse: true, countdown: None }.picture();
        let dim = Tray { state: State::Recording, seconds: 0, pulse: false, countdown: None }.picture();
        assert_ne!(bright[4].data, dim[4].data);
        // The dim one has the smaller dot: fewer red-ish pixels at the centre.
        let red = |icon: &ksni::Icon| (24..40).flat_map(|y| (24..40).map(move |x| (x, y))).filter(|(x, y)| {
            let i = ((y * icon.width + x) * 4) as usize;
            icon.data[i + 1] > 150
        }).count();
        assert!(red(&bright[4]) > red(&dim[4]));
        // Paused and idle do not pulse.
        let paused_a = Tray { state: State::Paused, seconds: 0, pulse: true, countdown: None }.picture();
        let paused_b = Tray { state: State::Paused, seconds: 0, pulse: false, countdown: None }.picture();
        assert_eq!(paused_a[4].data, paused_b[4].data);
    }

    /// A developer tool, not a check: writes every tray picture to the folder named by `HALVEX_TRAY_DUMP`.
    #[test]
    #[ignore]
    fn dump_the_pictures() {
        let dir = std::path::PathBuf::from(std::env::var("HALVEX_TRAY_DUMP").expect("set HALVEX_TRAY_DUMP to a folder"));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: String, tray: Tray| {
            let icon = tray.picture().into_iter().find(|i| i.width == 64).unwrap();
            // ARGB to RGBA for the image crate.
            let rgba: Vec<u8> = icon.data.chunks_exact(4).flat_map(|p| [p[1], p[2], p[3], p[0]]).collect();
            ::image::RgbaImage::from_raw(64, 64, rgba).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        };
        for n in 1..=10 {
            save(format!("count-{n:02}"), Tray { state: State::Preparing, seconds: 0, pulse: true, countdown: Some(n) });
        }
        save("rec-bright".into(), Tray { state: State::Recording, seconds: 0, pulse: true, countdown: None });
        save("rec-dim".into(), Tray { state: State::Recording, seconds: 0, pulse: false, countdown: None });
    }
}
