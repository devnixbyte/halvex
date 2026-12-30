//! Small reusable pieces the pages are built from.

use crate::{app::{Change, Message}, style::Look};
use halvex_core::{config::{frame_rate_options, Container, Settings}, niri::Output};
use iced::{
    mouse,
    widget::{button, column, container, mouse_area, pick_list, row, space, stack, text, toggler, Column},
    Alignment, Element, Length,
};
use layershellev::ResizeEdge;

/// A value in a drop-down with the text shown for it.
#[derive(Clone, Debug)]
pub struct Choice<T> {
    pub value: T,
    pub label: String,
}

impl<T> Choice<T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self { value, label: label.into() }
    }
}

impl<T: PartialEq> PartialEq for Choice<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// A drop-down over `options`, showing the one equal to `current`.
pub fn choose<'a, T>(l: &Look, options: Vec<Choice<T>>, current: &T, on: impl Fn(T) -> Message + 'a) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
{
    let selected = options.iter().find(|c| &c.value == current).cloned();
    let look = *l;
    pick_list(options, selected, move |c: Choice<T>| on(c.value))
        .padding([6, 10])
        .text_size(l.fs(13.0))
        .style(move |theme, status| {
            let mut style = pick_list::default(theme, status);
            // A little lighter than the row it sits in, so the box can be seen.
            style.background = iced::Background::Color(crate::style::mix(look.surface, look.text, 0.09));
            style.border = iced::Border { radius: look.radius.into(), ..Default::default() };
            style.text_color = look.text;
            style.placeholder_color = look.muted;
            style.handle_color = look.text2;
            style
        })
        .menu_style(move |theme| {
            let mut style = iced::overlay::menu::default(theme);
            style.background = iced::Background::Color(look.elevated);
            style.border = iced::Border { color: look.border, width: 1.0, radius: look.radius.into() };
            style.text_color = look.text;
            style.selected_text_color = look.accent_fg;
            style.selected_background = iced::Background::Color(look.accent);
            style
        })
        .into()
}

/// Options side by side; the current one is filled.
pub fn segmented<'a, T>(l: &Look, options: &[(T, &str)], current: &T, on: impl Fn(T) -> Message + 'a) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
{
    let items = options.iter().map(|(value, label)| {
        let active = value == current;
        button(text(label.to_string()).size(l.fs(13.0)).center())
            .padding([6, 14])
            .style(l.segment(active))
            .on_press(on(value.clone()))
            .into()
    });
    container(row(items).spacing(2))
        .padding(3)
        .style(l.card())
        .into()
}

/// The frame rate buttons: every rate the screen can show, and "Match screen", which follows its refresh rate.
pub fn rate_buttons<'a>(l: &Look, s: &Settings, outputs: &[Output]) -> Element<'a, Message> {
    let max = outputs.iter().filter_map(|o| o.refresh_hz).fold(None, |best: Option<f64>, hz| Some(best.map_or(hz, |b| b.max(hz))));
    let mut rates = frame_rate_options(max);
    // A rate chosen earlier stays visible even if this screen cannot show it, so the choice is never hidden.
    if !s.fps_auto && !rates.contains(&s.fps) {
        rates.push(s.fps);
        rates.sort_unstable();
    }
    let mut labels: Vec<(Option<u32>, String)> = rates.into_iter().map(|r| (Some(r), r.to_string())).collect();
    labels.push((None, "Match screen".to_string()));
    let options: Vec<(Option<u32>, &str)> = labels.iter().map(|(v, n)| (*v, n.as_str())).collect();
    let current = if s.fps_auto { None } else { Some(s.fps) };
    segmented(l, &options, &current, |v| Message::Change(Change::Fps(v)))
}

/// The format buttons: every container Halvex can record into.
pub fn format_buttons<'a>(l: &Look, s: &Settings) -> Element<'a, Message> {
    let options: Vec<(Container, &str)> = Container::ALL.iter().map(|c| (*c, c.label())).collect();
    segmented(l, &options, &s.container, |v| Message::Change(Change::Container(v)))
}

/// A selectable card with an icon, a title and a line of detail.
pub fn tile<'a>(l: &Look, icon: &str, title: &str, detail: &str, active: bool, press: Message) -> Element<'a, Message> {
    tile_sized(l, icon, title, detail, active, press, None)
}

/// A tile with a set height, so tiles side by side match whatever their words wrap to.
pub fn tile_sized<'a>(l: &Look, icon: &str, title: &str, detail: &str, active: bool, press: Message, height: Option<f32>) -> Element<'a, Message> {
    let tint = if active { l.accent } else { l.text2 };
    let badge = container(l.icon(icon, 20.0, tint))
        .padding(4)
        .style({
            move |_: &iced::Theme| container::Style::default()
        });
    button(
        row![
            badge,
            column![l.body(title.to_string()).font(crate::style::semibold()), l.caption(detail.to_string())].spacing(1).width(Length::Fill)
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .height(height.map_or(Length::Shrink, |h| Length::Fixed(h * l.scale.max(0.8) * l.text_scale.max(1.0))))
    .style(l.tile(active))
    .on_press(press)
    .into()
}

/// A labelled setting: name and explanation on the left, the control on the right.
pub fn setting<'a>(l: &Look, label: &str, description: &str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let mut text_block = Column::new().spacing(2).push(l.body(label.to_string()));
    if !description.is_empty() {
        text_block = text_block.push(l.caption(description.to_string()));
    }
    row![text_block.width(Length::Fill), control.into()]
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
}

/// A rounded group of settings separated by hairlines.
pub fn group<'a>(l: &Look, rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut col = Column::new();
    let count = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        col = col.push(container(r).padding([l.sp(12.0), 16.0]));
        if i + 1 < count {
            let line = l.border;
            col = col.push(container(space().height(1)).width(Length::Fill).style(move |_: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(line)),
                ..Default::default()
            }));
        }
    }
    container(col).style(l.card()).width(Length::Fill).into()
}

/// A titled section: small label, then the content.
pub fn section<'a>(l: &Look, title: &str, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![l.eyebrow(title), content.into()].spacing(10).into()
}

pub fn switch<'a>(l: &Look, on: bool, change: impl Fn(bool) -> Message + 'a) -> Element<'a, Message> {
    let _ = l;
    toggler(on).on_toggle(change).size(22).into()
}

pub fn pill<'a>(l: &Look, label: String) -> Element<'a, Message> {
    container(l.secondary_text(label)).padding([3, 10]).style(l.chip()).into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

/// A button with an optional icon and a label.
pub fn action<'a>(l: &Look, icon: Option<&str>, label: &str, kind: Kind, press: Option<Message>) -> iced::widget::Button<'a, Message> {
    let color = match kind {
        Kind::Primary => l.accent_fg,
        Kind::Secondary => l.text,
        Kind::Danger => iced::Color::WHITE,
        Kind::Ghost => l.text2,
    };
    let mut content = row![].spacing(8).align_y(Alignment::Center);
    if let Some(icon) = icon {
        content = content.push(l.icon(icon, 16.0, color));
    }
    if !label.is_empty() {
        content = content.push(text(label.to_string()).size(l.fs(13.0)));
    }
    let b = button(content).padding(if label.is_empty() { [8, 8] } else { [8, 14] });
    let b = match kind {
        Kind::Primary => b.style(l.primary()),
        Kind::Secondary => b.style(l.secondary()),
        Kind::Danger => b.style(l.danger()),
        Kind::Ghost => b.style(l.ghost()),
    };
    b.on_press_maybe(press)
}

// ---- window frame, for desktops that leave the title bar to the application (KDE) ----

/// One window button: a 34 px soft square with a crisp glyph. Pointing at it tints it; the close button
/// tints red and its glyph turns red.
fn window_button<'a>(l: &Look, icon: &str, press: Message, danger: bool) -> Element<'a, Message> {
    let (bg, text, error) = (l.bg, l.text, l.error);
    let hover_glyph = if danger { error } else { text };
    let glyph = iced::widget::svg(crate::icons::icon(icon))
        .width(34)
        .height(34)
        .style(move |_, status| iced::widget::svg::Style {
            color: Some(if matches!(status, iced::widget::svg::Status::Hovered) { hover_glyph } else { text }),
        });
    button(glyph)
        .padding(0)
        .style(move |_, status| {
            let tint = if danger { error } else { text };
            let amount = if danger { 0.22 } else { 0.10 };
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let pressed = matches!(status, button::Status::Pressed);
            let background = hovered.then(|| iced::Background::Color(crate::style::mix(bg, tint, if pressed { amount * 1.5 } else { amount })));
            button::Style { background, text_color: text, border: iced::border::rounded(9), ..Default::default() }
        })
        .on_press(press)
        .into()
}

/// Minimize, maximize and close.
pub fn window_buttons<'a>(l: &Look, close: Message) -> Element<'a, Message> {
    row![
        window_button(l, "win-minimize", Message::WindowMinimize, false),
        window_button(l, "win-maximize", Message::WindowMaximize, false),
        window_button(l, "win-close", close, true),
    ]
    .spacing(4)
    .into()
}

/// Makes `bar` the part of the window that is dragged to move it, and double-clicked to maximize it.
pub fn draggable<'a>(bar: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    mouse_area(bar).on_press(Message::WindowDrag).on_double_click(Message::WindowMaximize).into()
}

/// The title bar of a window Halvex frames itself.
pub fn title_bar<'a>(l: &Look, title: &str, close: Message) -> Element<'a, Message> {
    let line = l.border;
    let bar = container(
        row![l.secondary_text(title.to_string()).width(Length::Fill), window_buttons(l, close)].align_y(Alignment::Center),
    )
    .padding(iced::Padding { top: 5.0, right: 8.0, bottom: 5.0, left: 16.0 })
    .width(Length::Fill)
    .height(44)
    .style({
        let bg = l.bg;
        move |_: &iced::Theme| container::Style { background: Some(iced::Background::Color(bg)), ..Default::default() }
    });
    column![
        draggable(bar),
        container(space().height(1)).width(Length::Fill).style(move |_: &iced::Theme| container::Style {
            background: Some(iced::Background::Color(line)),
            ..Default::default()
        })
    ]
    .into()
}

/// Thin strips along the edges and corners that start a resize when pressed: a window without a frame
/// from the desktop has no border to grab.
pub fn resize_edges<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 12.0;
    let strip = |edge: ResizeEdge, w: Length, h: Length, interaction: mouse::Interaction| -> Element<'a, Message> {
        mouse_area(space().width(w).height(h)).on_press(Message::WindowResize(edge)).interaction(interaction).into()
    };
    use iced::alignment::{Horizontal as H, Vertical as V};
    let place = |e: Element<'a, Message>, x: H, y: V| -> Element<'a, Message> {
        container(e).width(Length::Fill).height(Length::Fill).align_x(x).align_y(y).into()
    };
    let fixed = |v: f32| Length::Fixed(v);
    stack![
        content.into(),
        place(strip(ResizeEdge::Top, Length::Fill, fixed(EDGE), mouse::Interaction::ResizingVertically), H::Left, V::Top),
        place(strip(ResizeEdge::Bottom, Length::Fill, fixed(EDGE), mouse::Interaction::ResizingVertically), H::Left, V::Bottom),
        place(strip(ResizeEdge::Left, fixed(EDGE), Length::Fill, mouse::Interaction::ResizingHorizontally), H::Left, V::Top),
        place(strip(ResizeEdge::Right, fixed(EDGE), Length::Fill, mouse::Interaction::ResizingHorizontally), H::Right, V::Top),
        place(strip(ResizeEdge::TopLeft, fixed(CORNER), fixed(CORNER), mouse::Interaction::ResizingDiagonallyDown), H::Left, V::Top),
        place(strip(ResizeEdge::TopRight, fixed(CORNER), fixed(CORNER), mouse::Interaction::ResizingDiagonallyUp), H::Right, V::Top),
        place(strip(ResizeEdge::BottomLeft, fixed(CORNER), fixed(CORNER), mouse::Interaction::ResizingDiagonallyUp), H::Left, V::Bottom),
        place(strip(ResizeEdge::BottomRight, fixed(CORNER), fixed(CORNER), mouse::Interaction::ResizingDiagonallyDown), H::Right, V::Bottom),
    ]
    .into()
}
