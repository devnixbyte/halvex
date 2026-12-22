//! The recordings page: a grid or list of what has been recorded, and a page for one recording.

use super::{
    format_date, format_duration, format_size,
    widgets::{action, choose, pill, segmented, Choice, Kind},
};
use crate::{
    app::{App, Message, Page},
    cli::Command,
    library::{Item, Msg, Shot, Sort, Tab},
};
use iced::{
    widget::{button, column, container, image, responsive, row, scrollable, space, stack, text, text_input, Column, Row},
    Alignment, ContentFit, Element, Length,
};
use std::path::PathBuf;

fn lib(m: Msg) -> Message {
    Message::Library(m)
}

fn name_of(path: &std::path::Path) -> String {
    path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn thumbnail<'a>(app: &App, item: &Item, width: f32, height: f32) -> Element<'a, Message> {
    let l = app.look;
    let inner: Element<'a, Message> = match &item.thumb {
        Some(handle) => image(handle.clone())
            .width(width)
            .height(height)
            .content_fit(ContentFit::Cover)
            .border_radius(l.radius - 2.0)
            .into(),
        None => container(l.icon("record", 22.0, l.muted)).center(Length::Fill).width(width).height(height).style(l.thumb()).into(),
    };
    match item.info.as_ref().filter(|i| i.seconds > 0.0) {
        Some(info) => {
            let badge = container(text(format_duration(info.seconds)).size(11).color(iced::Color::WHITE))
                .padding([2, 7])
                .style(|_: &iced::Theme| container::Style {
                    background: Some(iced::Background::Color(iced::Color { a: 0.68, ..iced::Color::BLACK })),
                    border: iced::border::rounded(6),
                    ..Default::default()
                });
            stack![inner, container(badge).align_right(Length::Fill).align_bottom(Length::Fill).padding(8)]
                .width(width)
                .height(height)
                .into()
        }
        None => inner,
    }
}

fn subtitle(item: &Item) -> String {
    let size = format_size(item.entry.size);
    let when = format_date(item.entry.modified);
    match &item.info {
        Some(i) if i.width > 0 => format!("{}×{} · {size} · {when}", i.width, i.height),
        _ => format!("{size} · {when}"),
    }
}

fn tabs(app: &App) -> Element<'static, Message> {
    let options = [(Tab::Videos, "Recordings"), (Tab::Screenshots, "Screenshots")];
    row![segmented(&app.look, &options, &app.library.tab, |t| lib(Msg::Tab(t)))].into()
}

fn shot_card<'a>(app: &App, shot: &Shot, width: f32) -> Element<'a, Message> {
    let l = app.look;
    let height = (width * 9.0 / 16.0).round();
    let picture: Element<'a, Message> = match &shot.thumb {
        Some(handle) => image(handle.clone()).width(width - 2.0).height(height).content_fit(ContentFit::Cover).border_radius(l.radius - 2.0).into(),
        None => container(l.icon("image", 22.0, l.muted)).center(Length::Fill).width(width - 2.0).height(height).style(l.thumb()).into(),
    };
    let small = |icon: &str, press: Message| button(l.icon(icon, 15.0, l.text2)).padding(7).style(l.ghost()).on_press(press);
    let name = name_of(&shot.path);
    let when = format!("{} · {}", format_size(shot.size), format_date(shot.modified));
    container(
        column![
            button(picture).padding(0).style(l.tile(false)).on_press(lib(Msg::Play(shot.path.clone()))),
            row![
                column![l.body(name).font(crate::style::semibold()).wrapping(text::Wrapping::None), l.caption(when).wrapping(text::Wrapping::None)]
                    .spacing(2)
                    .width(Length::Fill),
                small("pencil", Message::EditFile(shot.path.clone())),
                small("copy", lib(Msg::ShotCopy(shot.path.clone()))),
                small("folder", lib(Msg::Reveal(shot.path.clone()))),
                small("trash", lib(Msg::ShotTrash(shot.path.clone()))),
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .padding([6, 8]),
        ]
        .clip(true),
    )
    .width(width)
    .style(l.card())
    .into()
}

fn screenshots(app: &App) -> Element<'_, Message> {
    let l = app.look;
    let shots = app.library.shots.clone();
    let count = match shots.len() {
        0 => "Nothing captured yet".to_string(),
        1 => "1 screenshot".to_string(),
        n => format!("{n} screenshots"),
    };
    let mut page = Column::new()
        .spacing(18)
        .push(column![l.title("Screenshots"), l.secondary_text(count)].spacing(4))
        .push(tabs(app));
    if shots.is_empty() {
        page = page.push(
            container(
                column![
                    l.icon("image", 40.0, l.muted),
                    l.heading("No screenshots yet"),
                    l.secondary_text(format!("Press {} to capture an area, mark it up and keep it here.", app.settings.shortcuts.get("screenshot").map_or("the screenshot shortcut", String::as_str))),
                    action(&l, Some("camera"), "Take a screenshot", Kind::Primary, Some(Message::Command(Command::Screenshot))),
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .padding([60, 0]),
        );
    } else {
        page = page.push(
            responsive(move |size| {
                let gap = 14.0;
                let avail = (size.width - 4.0).max(200.0);
                let columns = ((avail + gap) / (240.0 + gap)).floor().max(1.0) as usize;
                let width = ((avail - gap * (columns as f32 - 1.0)) / columns as f32).floor();
                let mut grid = Column::new().spacing(gap);
                for chunk in shots.chunks(columns) {
                    let mut r = Row::new().spacing(gap);
                    for shot in chunk {
                        r = r.push(shot_card(app, shot, width));
                    }
                    grid = grid.push(r);
                }
                grid.into()
            })
            .height(Length::Shrink),
        );
    }
    scrollable(container(page.padding([28, 32])).max_width(1180).center_x(Length::Fill)).height(Length::Fill).into()
}

pub fn view(app: &App, compact: bool) -> Element<'_, Message> {
    if app.library.tab == Tab::Screenshots {
        return screenshots(app);
    }
    if let Some(path) = &app.library.open {
        if let Some(item) = app.library.item(path) {
            return detail(app, item);
        }
    }
    let l = app.look;
    let st = &app.library;
    let visible = st.visible();
    let count = match st.items.len() {
        0 => "Nothing recorded yet".to_string(),
        1 => "1 recording".to_string(),
        n => format!("{n} recordings"),
    };
    let sorts: Vec<_> = Sort::ALL.iter().map(|s| Choice::new(*s, s.to_string())).collect();
    let toggle = |icon: &str, active: bool, grid: bool| {
        button(l.icon(icon, 16.0, if active { l.accent_fg } else { l.text2 }))
            .padding(8)
            .style(l.segment(active))
            .on_press(lib(Msg::SetGrid(grid)))
    };
    let top = row![
        column![l.title("Recordings"), l.secondary_text(count)].spacing(4).width(Length::Fill),
        container(row![toggle("dashboard", st.grid, true), toggle("list", !st.grid, false)].spacing(2)).padding(3).style(l.card()),
    ]
    .align_y(Alignment::Center);
    let controls = row![
        text_input("Search recordings", &st.query).on_input(|t| lib(Msg::Search(t))).padding([8, 12]).size(13).width(Length::Fill),
        choose(&l, sorts, &st.sort, |s| lib(Msg::SortBy(s))),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let mut page = Column::new().spacing(18).push(top).push(tabs(app)).push(controls);
    if !st.unfinished.is_empty() {
        page = page.push(
            container(
                row![
                    l.icon("info", 18.0, l.warning),
                    column![
                        l.body("Unfinished recordings found"),
                        l.caption("A recording was interrupted. They can usually be recovered.")
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    action(&l, None, "Recover", Kind::Primary, Some(lib(Msg::Recover))),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(14)
            .style(l.card()),
        );
    }
    if st.items.is_empty() && st.loaded {
        page = page.push(
            container(
                column![
                    l.icon("leaf", 40.0, l.muted),
                    l.heading("No recordings yet"),
                    l.secondary_text("Recordings you make will show up here."),
                    action(&l, Some("record"), "Start recording", Kind::Primary, Some(Message::Command(Command::Toggle))),
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .padding([60, 0]),
        );
    } else if visible.is_empty() && !st.items.is_empty() {
        page = page.push(container(l.secondary_text("No recordings match your search.")).center_x(Length::Fill).padding([40, 0]));
    } else if st.grid {
        let items: Vec<Item> = visible.into_iter().cloned().collect();
        page = page.push(responsive(move |size| {
            let gap = 14.0;
            let avail = (size.width - 4.0).max(200.0);
            let columns = ((avail + gap) / (240.0 + gap)).floor().max(1.0) as usize;
            let width = ((avail - gap * (columns as f32 - 1.0)) / columns as f32).floor();
            let height = (width * 9.0 / 16.0).round();
            let mut grid = Column::new().spacing(gap);
            for chunk in items.chunks(columns) {
                let mut r = Row::new().spacing(gap);
                for item in chunk {
                    let path = item.entry.path.clone();
                    r = r.push(
                        button(
                            column![
                                thumbnail(app, item, width - 2.0, height),
                                column![l.body(name_of(&path)).font(crate::style::semibold()).wrapping(text::Wrapping::None), l.caption(subtitle(item)).wrapping(text::Wrapping::None)]
                                    .spacing(2)
                                    .padding([8, 10]),
                            ]
                            .clip(true),
                        )
                        .padding(1)
                        .width(width)
                        .style(l.tile(false))
                        .on_press(lib(Msg::Open(path))),
                    );
                }
                grid = grid.push(r);
            }
            grid.into()
        }).height(Length::Shrink));
    } else {
        let mut list = Column::new().spacing(6);
        for item in visible {
            let path = item.entry.path.clone();
            list = list.push(
                button(
                    row![
                        thumbnail(app, item, 112.0, 63.0),
                        column![l.body(name_of(&path)).font(crate::style::semibold()), l.caption(subtitle(item))].spacing(3).width(Length::Fill),
                        l.icon("chevron-down", 14.0, l.muted),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                )
                .padding(8)
                .width(Length::Fill)
                .style(l.row())
                .on_press(lib(Msg::Open(path))),
            );
        }
        page = page.push(list);
    }
    let _ = (compact, pill, space::<>, Page::Record);
    scrollable(container(page.padding([28, 32])).max_width(1180).center_x(Length::Fill)).height(Length::Fill).into()
}

fn detail<'a>(app: &'a App, item: &'a Item) -> Element<'a, Message> {
    let l = app.look;
    let st = &app.library;
    let path: PathBuf = item.entry.path.clone();
    let title: Element<'a, Message> = match &st.rename {
        Some((p, current)) if p == &path => row![
            text_input("Name", current).on_input(|t| lib(Msg::RenameInput(t))).on_submit(lib(Msg::CommitRename)).padding([8, 12]).width(Length::Fill),
            action(&l, None, "Save", Kind::Primary, Some(lib(Msg::CommitRename))),
            action(&l, None, "Cancel", Kind::Secondary, Some(lib(Msg::CancelRename))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
        _ => l.title(name_of(&path)).into(),
    };
    let mut chips = Row::new().spacing(8);
    if let Some(info) = &item.info {
        if info.width > 0 {
            chips = chips.push(pill(&l, format!("{}×{}", info.width, info.height)));
        }
        if info.seconds > 0.0 {
            chips = chips.push(pill(&l, format_duration(info.seconds)));
        }
        if !info.video_codec.is_empty() {
            chips = chips.push(pill(&l, info.video_codec.clone()));
        }
        chips = chips.push(pill(&l, if info.has_audio { "With sound".into() } else { "No sound".into() }));
    }
    chips = chips.push(pill(&l, format_size(item.entry.size))).push(pill(&l, format_date(item.entry.modified)));

    let preview: Element<'a, Message> = match &item.thumb {
        Some(handle) => button(
            stack![
                image(handle.clone()).width(Length::Fill).height(440).content_fit(ContentFit::Contain).border_radius(l.radius),
                container(
                    container(l.icon("play", 30.0, iced::Color::WHITE)).padding(20).style(|_: &iced::Theme| container::Style {
                        background: Some(iced::Background::Color(iced::Color { a: 0.55, ..iced::Color::BLACK })),
                        border: iced::border::rounded(60),
                        ..Default::default()
                    })
                )
                .center(Length::Fill)
                .height(440)
            ],
        )
        .padding(0)
        .style(l.row())
        .on_press(lib(Msg::Play(path.clone())))
        .into(),
        None => container(l.icon("record", 30.0, l.muted)).center(Length::Fill).height(320).width(Length::Fill).style(l.thumb()).into(),
    };

    let mut actions = Row::new().spacing(8).push(action(&l, Some("play"), "Play", Kind::Primary, Some(lib(Msg::Play(path.clone())))));
    actions = actions
        .push(action(&l, Some("folder"), "Show in folder", Kind::Secondary, Some(lib(Msg::Reveal(path.clone())))))
        .push(action(&l, Some("pencil"), "Rename", Kind::Secondary, Some(lib(Msg::StartRename(path.clone())))));
    let delete: Element<'a, Message> = if st.confirm_delete.as_ref() == Some(&path) {
        row![
            l.secondary_text("Move to trash?"),
            action(&l, Some("trash"), "Move to trash", Kind::Danger, Some(lib(Msg::ConfirmDelete))),
            action(&l, None, "Keep", Kind::Ghost, Some(lib(Msg::CancelDelete))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        action(&l, Some("trash"), "", Kind::Ghost, Some(lib(Msg::AskDelete(path.clone())))).into()
    };
    actions = actions.push(space().width(Length::Fill)).push(delete);

    let page = column![
        row![action(&l, Some("back"), "Recordings", Kind::Ghost, Some(lib(Msg::Close)))],
        title,
        chips,
        preview,
        actions,
    ]
    .spacing(18);
    scrollable(container(page.padding([24, 32])).max_width(980).center_x(Length::Fill)).height(Length::Fill).into()
}
