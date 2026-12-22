//! Theme cards and personalisation.

use super::widgets::{action, group, segmented, setting, Kind};
use crate::{
    app::{App, Change, Message},
    palette::{c, palette_for, Palette, PALETTES},
    style::Look,
};
use iced::{
    widget::{button, column, container, row, slider, space, text, text_input, Column, Row},
    Alignment, Element, Length,
};
use halvex_core::config::{Density, Theme};

/// A miniature of the interface in a palette's colours.
fn miniature<'a>(p: &Palette, radius: f32) -> Element<'a, Message> {
    let bar = |color: iced::Color, w: f32| container(space().width(w).height(5)).style(move |_: &iced::Theme| container::Style {
        background: Some(iced::Background::Color(color)),
        border: iced::border::rounded(3),
        ..Default::default()
    });
    let fill = |color: iced::Color| move |_: &iced::Theme| container::Style { background: Some(iced::Background::Color(color)), ..Default::default() };
    let (bg, side, surface) = (c(crate::palette::parse(p.background)), c(crate::palette::parse(p.sidebar)), c(crate::palette::parse(p.surface)));
    let (accent, text_color, muted) = (c(crate::palette::parse(p.accent)), c(crate::palette::parse(p.text)), c(crate::palette::parse(p.muted)));
    let sidebar = container(column![bar(accent, 14.0), space().height(6), bar(muted, 26.0), bar(muted, 20.0)].spacing(4).padding(7))
        .width(46)
        .height(Length::Fill)
        .style(fill(side));
    let tile = |active: bool| {
        container(space().width(Length::Fill).height(18)).width(Length::Fill).style(move |_: &iced::Theme| container::Style {
            background: Some(iced::Background::Color(surface)),
            border: iced::Border { color: if active { accent } else { iced::Color::TRANSPARENT }, width: 1.0, radius: 4.0.into() },
            ..Default::default()
        })
    };
    let main = container(
        column![bar(text_color, 60.0), bar(muted, 40.0), space().height(4), row![tile(true), tile(false)].spacing(5), tile(false)].spacing(5).padding(9),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(fill(bg));
    container(row![sidebar, main]).height(92).clip(true).style(move |_: &iced::Theme| container::Style {
        border: iced::border::rounded(radius),
        ..Default::default()
    }).into()
}

fn card<'a>(l: &Look, theme: Theme, name: &str, blurb: &str, active: bool, system_dark: bool, preview: Element<'a, Message>) -> Element<'a, Message> {
    let _ = (theme, system_dark);
    button(column![preview, column![l.body(name.to_string()).font(crate::style::semibold()), l.caption(blurb.to_string())].spacing(1)].spacing(10))
        .padding(10)
        .width(Length::Fill)
        .style(l.tile(active))
        .on_press(Message::Change(Change::Theme(theme)))
        .into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let s = &app.settings;
    let radius = l.radius - 2.0;
    let mut cards: Vec<Element<'_, Message>> = Vec::new();
    // "System" shows the dark and light palettes side by side.
    cards.push(card(&l, Theme::System, "System", "Follows your desktop", s.theme == Theme::System, app.system_dark, {
        let (d, w) = (palette_for(Theme::System, true), palette_for(Theme::System, false));
        row![container(miniature(&d, radius)).width(Length::Fill), container(miniature(&w, radius)).width(Length::Fill)].spacing(6).into()
    }));
    for p in PALETTES.iter() {
        cards.push(card(&l, p.id, p.name, p.blurb, s.theme == p.id, app.system_dark, miniature(p, radius)));
    }
    // Rows of cards built here (responsive would need owned elements).
    let mut rows = Column::new().spacing(12);
    let mut iter = cards.into_iter();
    loop {
        let mut r = Row::new().spacing(12);
        let mut n = 0;
        for _ in 0..3 {
            match iter.next() {
                Some(card) => {
                    r = r.push(container(card).width(Length::FillPortion(1)));
                    n += 1;
                }
                None => break,
            }
        }
        if n == 0 {
            break;
        }
        for _ in n..3 {
            r = r.push(space().width(Length::FillPortion(1)));
        }
        rows = rows.push(r);
        if n < 3 {
            break;
        }
    }

    let a = &s.appearance;
    let slider_row = |label: &str, description: &str, value: i32, range: std::ops::RangeInclusive<i32>, change: fn(i32) -> Change| {
        setting(
            &l,
            label,
            description,
            row![
                slider(range, value, move |v| Message::Change(change(v))).width(180),
                container(text(value.to_string()).size(l.fs(13.0)).color(l.text2)).width(34).align_right(Length::Fill)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
    };
    let accent_field = row![
        container(space().width(18).height(18)).style({
            let color = l.accent;
            move |_: &iced::Theme| container::Style { background: Some(iced::Background::Color(color)), border: iced::border::rounded(9), ..Default::default() }
        }),
        text_input("#rrggbb", &app.accent_text).on_input(Message::EditAccent).padding([6, 10]).size(l.fs(13.0)).width(110),
        action(&l, None, "Theme default", Kind::Ghost, Some(Message::Change(Change::Accent(String::new())))),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    // Percent sliders in steps of 5, with the value shown beside them.
    let percent_row = |label: &str, description: &str, value: u32, range: std::ops::RangeInclusive<u32>, change: fn(u32) -> Change| {
        setting(
            &l,
            label,
            description,
            row![
                slider(range, value, move |v| Message::Change(change((v + 2) / 5 * 5))).step(5u32).width(180),
                container(text(format!("{value}%")).size(l.fs(13.0)).color(l.text2)).width(48).align_x(iced::alignment::Horizontal::Right)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
    };
    let size = group(
        &l,
        vec![
            percent_row("Interface zoom", "Makes everything in this window larger or smaller", a.zoom, 80..=160, Change::Zoom),
            percent_row("Text size", "Makes only the text larger or smaller", a.text_size, 85..=150, Change::TextSize),
        ],
    );
    let densities = [(Density::Compact, "Compact"), (Density::Comfortable, "Comfortable"), (Density::Spacious, "Spacious")];
    let personal = group(
        &l,
        vec![
            setting(&l, "Accent colour", "Buttons, highlights and the record button", accent_field),
            slider_row("Background depth", "Deeper or lighter surfaces", a.background, -10..=10, Change::Background),
            slider_row("Contrast", "Separation between surfaces", a.contrast, -10..=10, Change::Contrast),
            slider_row("Border visibility", "How strong outlines are", a.borders as i32, 0..=100, |v| Change::Borders(v as u32)),
            slider_row("Corner radius", "Roundness of cards and buttons", a.radius as i32, 4..=20, |v| Change::Radius(v as u32)),
            setting(&l, "Density", "Spacing between elements", segmented(&l, &densities, &a.density, |v| Message::Change(Change::Density(v)))),
        ],
    );
    column![
        l.secondary_text("Changes apply at once, everywhere, and are remembered."),
        rows,
        l.eyebrow("Size"),
        size,
        l.eyebrow("Personalise"),
        personal,
        container(action(&l, Some("rotate"), "Reset appearance", Kind::Secondary, Some(Message::Change(Change::ResetAppearance)))).align_right(Length::Fill),
    ]
    .spacing(18)
    .into()
}
