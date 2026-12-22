//! Small reusable pieces the pages are built from.

use crate::{app::Message, style::Look};
use iced::{
    widget::{button, column, container, pick_list, row, space, text, toggler, Column},
    Alignment, Element, Length,
};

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
        .text_size(13)
        .style(move |theme, status| {
            let mut style = pick_list::default(theme, status);
            style.background = iced::Background::Color(look.surface);
            style.border = iced::Border { color: look.border, width: 1.0, radius: look.radius.into() };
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
        button(text(label.to_string()).size(13).center())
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

/// A selectable card with an icon, a title and a line of detail.
pub fn tile<'a>(l: &Look, icon: &str, title: &str, detail: &str, active: bool, press: Message) -> Element<'a, Message> {
    let tint = if active { l.accent } else { l.text2 };
    let badge = container(l.icon(icon, 18.0, if active { l.accent_fg } else { tint }))
        .padding(9)
        .style({
            let (bg, radius) = (if active { l.accent } else { l.sidebar }, l.radius);
            move |_: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(bg)),
                border: iced::border::rounded(radius - 2.0),
                ..Default::default()
            }
        });
    button(
        row![
            badge,
            column![l.body(title.to_string()).font(crate::style::semibold()), l.caption(detail.to_string())].spacing(1)
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([10, 12])
    .width(Length::Fill)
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
        content = content.push(text(label.to_string()).size(13));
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
