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

pub struct Tray {
    pub state: State,
    /// Whole seconds recorded so far, not counting time paused.
    pub seconds: u64,
}

/// `1:02:03` from an hour on, otherwise `02:03`.
pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

impl Tray {
    /// The state in words, with the time once a recording exists.
    fn status_line(&self) -> String {
        match self.state {
            State::Recording | State::Paused | State::Saving => {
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
        if icons(self.state).is_empty() { halvex_core::niri::APP_ID.into() } else { String::new() }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        icons(self.state)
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
    Tray { state: State::Idle, seconds: 0 }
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
        let t = Tray { state: State::Paused, seconds: 3725 };
        assert_eq!(t.tool_tip().description, "Recording paused  1:02:05");
        assert_eq!(clock(7), "00:07");
        assert_eq!(clock(754), "12:34");
        let labels: Vec<String> = t.menu().into_iter().filter_map(|m| match m {
            ksni::MenuItem::Standard(s) => Some(s.label),
            _ => None,
        }).collect();
        assert_eq!(labels[0], "Recording paused  1:02:05");
        assert!(labels.contains(&"Resume".to_string()));
        assert!(!Tray { state: State::Idle, seconds: 9 }.status_line().contains(':'));
        assert!(t.icon_name().is_empty());
        assert!(!t.icon_pixmap().is_empty());
    }
}
