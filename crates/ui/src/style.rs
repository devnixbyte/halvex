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
    /// 0.8, 1.0 or 1.25 for compact, comfortable and spacious.
    pub scale: f32,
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
        let (bg, border_color) = (self.bg, self.border);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: border_color, width: 1.0, radius: 16.0.into() },
            ..Default::default()
        }
    }

    pub fn sidebar(&self) -> impl Fn(&Theme) -> container::Style {
        let bg = self.sidebar;
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: border::left(16.0), ..Default::default() },
            ..Default::default()
        }
    }

    pub fn card(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, b, r) = (self.surface, self.border, self.radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: b, width: 1.0, radius: r.into() },
            ..Default::default()
        }
    }

    pub fn raised(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, b, r) = (self.elevated, self.border, self.radius);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: b, width: 1.0, radius: r.into() },
            shadow: Shadow {
                color: Color { a: 0.35, ..Color::BLACK },
                offset: iced::Vector::new(0.0, 8.0),
                blur_radius: 24.0,
            },
            ..Default::default()
        }
    }

    /// A small rounded label, e.g. a metadata chip.
    pub fn chip(&self) -> impl Fn(&Theme) -> container::Style {
        let (bg, b) = (self.surface, self.border);
        move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: b, width: 1.0, radius: 999.0.into() },
            ..Default::default()
        }
    }

    pub fn scrim(&self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            background: Some(Background::Color(Color { a: 0.55, ..Color::BLACK })),
            border: border::rounded(16.0),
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
                color: Color { a: 0.35, ..Color::BLACK },
                offset: iced::Vector::new(0.0, 6.0),
                blur_radius: 18.0,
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
        let hover = self.hover(self.sidebar, 0.07);
        let bg = active.then(|| self.hover(self.sidebar, 0.1));
        let fg = if active { self.text } else { self.text2 };
        self.button(bg, fg, Some(if active { self.hover(self.sidebar, 0.12) } else { hover }), Color::TRANSPARENT, self.radius)
    }

    /// An option in a segmented control.
    pub fn segment(&self, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        let bg = active.then_some(self.accent);
        let fg = if active { self.accent_fg } else { self.text2 };
        let hover = if active { self.accent_hover } else { self.hover(self.surface, 0.08) };
        self.button(bg, fg, Some(hover), Color::TRANSPARENT, (self.radius - 3.0).max(4.0))
    }

    /// A selectable card (source, microphone...).
    pub fn tile(&self, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        let bg = if active { mix(self.surface, self.accent, 0.12) } else { self.surface };
        let edge = if active { self.accent } else { self.border };
        self.button(Some(bg), self.text, Some(self.hover(bg, 0.05)), edge, self.radius)
    }

    pub fn primary(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(Some(self.accent), self.accent_fg, Some(self.accent_hover), Color::TRANSPARENT, self.radius)
    }

    pub fn secondary(&self) -> impl Fn(&Theme, button::Status) -> button::Style {
        self.button(Some(self.surface), self.text, Some(self.hover(self.surface, 0.07)), self.border, self.radius)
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
        text(s).size(26).color(self.text).font(bold())
    }

    pub fn heading<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(16).color(self.text).font(semibold())
    }

    pub fn body<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(14).color(self.text)
    }

    pub fn secondary_text<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(13).color(self.text2)
    }

    pub fn caption<'a>(&self, s: impl text::IntoFragment<'a>) -> Text<'a> {
        text(s).size(12).color(self.muted)
    }

    /// A small uppercase section label.
    pub fn eyebrow<'a>(&self, s: &str) -> Text<'a> {
        text(s.to_uppercase()).size(11).color(self.muted).font(semibold())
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

pub fn bold() -> Font {
    Font { weight: iced::font::Weight::Bold, ..Font::DEFAULT }
}

pub fn semibold() -> Font {
    Font { weight: iced::font::Weight::Semibold, ..Font::DEFAULT }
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
