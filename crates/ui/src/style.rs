//! Look and feel: one copyable [`Look`] built from the palette and the user's choices, and the
//! container, button and text styles the views use.

use crate::{
    icons,
    palette::{alpha, c, palette_for, tokens, Tokens},
};
use iced::{
    border,
    widget::{button, container, svg, text, Svg, Text},
    Background, Border, Color, Font, Shadow, Theme,
};
use halvex_core::config::{Appearance, Density, Theme as ThemeChoice};

/// Corner radius of the window frame itself: the app's own outer corners are square on every desktop.
/// (Cards, buttons and other elements inside keep the rounding set in Appearance.)
pub fn frame_radius(_desktop: halvex_core::desktop::Desktop) -> f32 {
    0.0
}

/// Whether Halvex draws a title bar with minimize, maximize and close: on KDE only. niri windows have none.
pub fn draws_titlebar(desktop: halvex_core::desktop::Desktop) -> bool {
    desktop == halvex_core::desktop::Desktop::Kde
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub dark: bool,
    pub bg: Color,
    pub sidebar: Color,
    pub surface: Color,
    pub elevated: Color,
    pub border: Color,
    pub text: Color,
    pub text2: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_fg: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub record: Color,
    pub radius: f32,
    /// Corner radius of the window frame Halvex draws itself, or 0 when the desktop draws the title bar
    /// and frame (KDE), in which case Halvex's own frame and close button are left out.
    pub window_radius: f32,
    /// Halvex draws its own title bar with minimize, maximize and close buttons (KDE). On niri windows have
    /// no title bar, so there is only the small close button inside the page.
    pub titlebar: bool,
    /// 0.8, 1.0 or 1.25 for compact, comfortable and spacious.
    pub scale: f32,
    /// Text size, 1.0 for normal (see `Appearance::text_size`).
    pub text_scale: f32,
}

impl Look {
    pub fn new(choice: ThemeChoice, appearance: &Appearance, system_dark: bool) -> (Self, Tokens) {
        let palette = palette_for(choice, system_dark);
        let t = tokens(&palette, appearance);
        let border_alpha = ((t.border_alpha * 0.9) as f32).clamp(0.0, 1.0);
        let look = Look {
            dark: t.dark,
            bg: c(t.background),
            sidebar: c(t.sidebar),
            surface: c(t.surface),
            elevated: c(t.elevated),
            border: alpha(t.border, border_alpha),
            text: c(t.text),
            text2: c(t.text2),
            muted: c(t.muted),
            accent: c(t.accent),
            accent_hover: c(t.accent_hover),
            accent_fg: c(t.accent_fg),
            success: c(t.success),
            warning: c(t.warning),
            error: c(t.error),
            record: c(t.record),
            radius: appearance.radius as f32,
            window_radius: frame_radius(halvex_core::desktop::current()),
            titlebar: draws_titlebar(halvex_core::desktop::current()),
            text_scale: appearance.text_size as f32 / 100.0,
            scale: match appearance.density {
                Density::Compact => 0.8,
                Density::Comfortable => 1.0,
                Density::Spacious => 1.25,
            },
        };
        (look, t)
    }

    /// The iced theme, so stock widgets (sliders, toggles, inputs) pick up the palette.
    pub fn theme(&self) -> Theme {
        Theme::custom(
            "Halvex".to_string(),
            iced::theme::Palette {
                background: self.bg,
                text: self.text,
                primary: self.accent,
                success: self.success,
                warning: self.warning,
                danger: self.error,
            },
        )
    }

    /// A text size scaled by the user's choice.
    pub fn fs(&self, size: f32) -> f32 {
        (size * self.text_scale).round().max(8.0)
    }

    /// Spacing scaled by density.
    pub fn sp(&self, n: f32) -> f32 {
        (n * self.scale).round()
    }

    fn hover(&self, base: Color, amount: f32) -> Color {
        let toward = if self.dark { Color::WHITE } else { Color::BLACK };
        mix(base, toward, amount)
    }

    // ---- containers ----

    /// The window itself: rounded, so the transparent surface shows its corners.
    pub fn window(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, border_color, radius) = (self.bg, self.border, self.window_radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: border_color, width: 1.0, radius: radius.into() },
            ..Default::default()
        }
    }

    pub fn sidebar(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, radius) = (self.bg, self.window_radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: border::left(radius), ..Default::default() },
            ..Default::default()
        }
    }

    pub fn card(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, r) = (self.surface, self.radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: r.into(), ..Default::default() },
            ..Default::default()
        }
    }

    pub fn raised(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, b, r) = (self.elevated, self.border, self.radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: b, width: 1.0, radius: r.into() },
            shadow: Shadow {
                color: Color { a: 0.18, ..Color::BLACK },
                offset: iced::Vector::new(0.0, 4.0),
                blur_radius: 14.0,
            },
            ..Default::default()
        }
    }

    /// A small rounded label, e.g. a metadata chip.
    pub fn chip(&self) -> impl Fn(&Theme) -> container::Style {
        let bg = self.surface;
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        }
    }

    pub fn scrim(&self) -> impl Fn(&Theme) -> container::Style {
        let radius = self.window_radius;
        move |_| container::Style {
            background: Some(Background::Color(Color { a: 0.55, ..Color::BLACK })),
            border: border::rounded(radius),
            ..Default::default()
        }
    }

    pub fn toast(&self, kind: ToastKind) -> impl Fn(&Theme) -> container::Style {
        let (bg, b, r) = (self.elevated, self.border, self.radius);
        let edge = match kind {
            ToastKind::Info => b,
            ToastKind::Error => self.error,
        };
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: edge, width: 1.0, radius: r.into() },
            shadow: Shadow {
                color: Color { a: 0.18, ..Color::BLACK },
                offset: iced::Vector::new(0.0, 3.0),
                blur_radius: 12.0,
            },
            ..Default::default()
        }
    }

    /// The floating recording panel.
    pub fn panel(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, b) = (self.elevated, self.border);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: b, width: 1.0, radius: 999.0.into() },
            ..Default::default()
        }
    }

    /// A quiet panel inside another surface, for a group of tools opened in place.
    pub fn panel_soft(&self) -> impl Fn(&Theme) -> container::Style {
        let bg = mix(self.sidebar, self.text, 0.06);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: 10.0.into(), ..Default::default() },
            ..Default::default()
        }
    }

    pub fn thumb(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, r) = (self.sidebar, self.radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: border::rounded(r),
            ..Default::default()
        }
    }

    // ---- buttons ----

    fn button(&self, bg: Option<Color>, fg: Color, hover_bg: Option<Color>, border_color: Color, radius: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| {
            let background = match status {
                button::Status::Hovered | button::Status::Pressed => hover_bg.or(bg),
                _ => bg,
            };
            let fg = match status {
                button::Status::Disabled => Color { a: 0.4, ..fg },
                _ => fg,
            };
            button::Style {
                background: background.map(Background::Color),
                text_color: fg,
                border: Border { color: border_color, width: if border_color.a > 0.0 { 1.0 } else { 0.0 }, radius: radius.into() },
                ..Default::default()
            }
        }
    }

    /// A sidebar entry.
    pub fn nav(&self, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        let hover = self.hover(self.bg, 0.05);
        let bg = active.then(|| mix(self.bg, self.accent, 0.14));
        let fg = if active { self.text } else { self.text2 };
        self.button(bg, fg, Some(if active { mix(self.bg, self.accent, 0.18) } else { hover }), Color::TRANSPARENT, self.radius)
    }

    /// An option in a segmented control.
    pub fn segment(&self, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        let bg = active.then(|| mix(self.surface, self.accent, 0.28));
        let fg = if active { self.text } else { self.text2 };
        let hover = if active { mix(self.surface, self.accent, 0.34) } else { self.hover(self.surface, 0.08) };
        self.button(bg, fg, Some(hover), Color::TRANSPARENT, (self.radius - 3.0).max(4.0))
    }

    /// A selectable card (source, microphone...).
    pub fn tile(&self, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        let bg = if active { mix(self.surface, self.accent, 0.2) } else { self.surface };
        self.button(Some(bg), self.text, Some(self.hover(bg, 0.05)), Color::TRANSPARENT, self.radius)
    }

    pub fn primary(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(Some(self.accent), self.accent_fg, Some(self.accent_hover), Color::TRANSPARENT, self.radius)
    }

    pub fn secondary(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(Some(self.surface), self.text, Some(self.hover(self.surface, 0.07)), Color::TRANSPARENT, self.radius)
    }

    pub fn danger(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(Some(self.error), Color::WHITE, Some(self.hover(self.error, 0.1)), Color::TRANSPARENT, self.radius)
    }

    pub fn ghost(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(None, self.text2, Some(self.hover(self.bg, 0.07)), Color::TRANSPARENT, self.radius)
    }

    /// A transparent row that lights up on hover (list rows).
    pub fn row(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(None, self.text, Some(self.hover(self.bg, 0.05)), Color::TRANSPARENT, self.radius)
    }

    /// The round record / stop button.
    pub fn record(&self, recording: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        let bg = if recording { self.record } else { self.accent };
        let fg = if recording { Color::WHITE } else { self.accent_fg };
        self.button(Some(bg), fg, Some(self.hover(bg, 0.12)), Color::TRANSPARENT, 999.0)
    }

    // ---- text ----

    pub fn title<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(self.fs(24.0)).color(self.text).font(semibold())
    }

    pub fn heading<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(self.fs(16.0)).color(self.text).font(semibold())
    }

    pub fn body<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(self.fs(14.0)).color(self.text)
    }

    pub fn secondary_text<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(self.fs(13.0)).color(self.text2)
    }

    pub fn caption<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(self.fs(12.0)).color(self.muted)
    }

    /// A small uppercase section label.
    pub fn eyebrow<'a>(&self, s: &str) -> Text<'a> {
        text(s.to_uppercase()).size(self.fs(11.0)).color(self.muted).font(semibold())
    }

    pub fn icon<'a>(&self, name: &str, size: f32, color: Color) -> Svg<'a> {
        svg(icons::icon(name))
            .width(size)
            .height(size)
            .style(move |_, _| svg::Style { color: Some(color) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

/// The app's typeface: Adwaita Sans, a clean UI face based on Inter, in every weight. If it is not installed,
/// the system's default sans-serif is used instead.
pub const FAMILY: &str = "Adwaita Sans";

pub fn family() -> Font {
    Font::with_name(FAMILY)
}

pub fn bold() -> Font {
    Font { weight: iced::font::Weight::Bold, ..family() }
}

pub fn semibold() -> Font {
    Font { weight: iced::font::Weight::Semibold, ..family() }
}

pub fn mono() -> Font {
    Font::MONOSPACE
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use halvex_core::desktop::Desktop;

    #[test]
    fn the_window_corners_are_square_everywhere() {
        for desktop in [Desktop::Niri, Desktop::Kde, Desktop::Other] {
            assert_eq!(frame_radius(desktop), 0.0);
        }
    }

    #[test]
    fn only_kde_gets_halvexs_title_bar() {
        assert!(draws_titlebar(Desktop::Kde));
        assert!(!draws_titlebar(Desktop::Niri));
        assert!(!draws_titlebar(Desktop::Other));
    }
}
