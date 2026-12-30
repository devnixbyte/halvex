//! The recordings page: a grid or list of what has been recorded, and a page for one recording.

use super::{
    format_date, format_duration, format_size,
    widgets::{action, choose, group, pill, section, segmented, setting, switch, Choice, Kind},
};
use crate::{
    app::{App, Message, Page},
    cli::Command,
    library::{Filter, Item, Make, Msg, Shot, Sort, Tab},
};
use halvex_core::{config::Container, media::Squeeze};
use iced::{
    widget::{button, column, container, image, progress_bar, responsive, row, scrollable, slider, space, stack, text, text_input, Column, Row},
    Alignment, ContentFit, Element, Length,
};
use std::path::PathBuf;

fn lib(m: Msg) -> Message {
    Message::Library(m)
}

/// `text` cut short with an ellipsis so it fits in `width` pixels at font size `size`. The width of a letter is
/// estimated from the size (a little generously), so the result never runs past the edge.
fn ellipsize(text: &str, width: f32, size: f32) -> String {
    let fits = ((width / (size * 0.58)).floor() as usize).max(4);
    if text.chars().count() <= fits {
        return text.to_string();
    }
    let kept: String = text.chars().take(fits - 1).collect();
    format!("{}…", kept.trim_end())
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
    // A small star in the corner of a favourite.
    let inner: Element<'a, Message> = if app.library.index.is_favorite(&item.entry.path) {
        let star = container(l.icon("star-fill", 14.0, l.warning)).padding(5).style(|_: &iced::Theme| container::Style {
            background: Some(iced::Background::Color(iced::Color { a: 0.68, ..iced::Color::BLACK })),
            border: iced::border::rounded(6),
            ..Default::default()
        });
        stack![inner, container(star).padding(8)].width(width).height(height).into()
    } else {
        inner
    };
    match item.info.as_ref().filter(|i| i.seconds > 0.0) {
        Some(info) => {
            let badge = container(text(format_duration(info.seconds)).size(l.fs(11.0)).color(iced::Color::WHITE))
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

/// The line under a recording's name in the grid: size and date, with the picture size too when the card is wide enough.
fn card_details(item: &Item, width: f32) -> String {
    if width >= 300.0 {
        subtitle(item)
    } else {
        format!("{} · {}", format_size(item.entry.size), format_date(item.entry.modified))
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
    // The text is inset by the card's padding on both sides; the buttons get a line of their own below it, so
    // a long name can never run under them whatever the card's width.
    let inner = width - 20.0;
    let name = ellipsize(&name_of(&shot.path), inner, l.fs(14.0));
    let when = ellipsize(&format!("{} · {}", format_size(shot.size), format_date(shot.modified)), inner, l.fs(12.0));
    container(
        column![
            button(picture).padding(0).style(l.tile(false)).on_press(lib(Msg::PlayExternal(shot.path.clone()))),
            column![l.body(name).font(crate::style::semibold()).wrapping(text::Wrapping::None), l.caption(when).wrapping(text::Wrapping::None)]
                .spacing(2)
                .padding(iced::Padding { top: 8.0, right: 10.0, bottom: 0.0, left: 10.0 }),
            row![
                space().width(Length::Fill),
                small("pencil", Message::EditFile(shot.path.clone())),
                small("copy", lib(Msg::ShotCopy(shot.path.clone()))),
                small("folder", lib(Msg::Reveal(shot.path.clone()))),
                small("trash", lib(Msg::ShotTrash(shot.path.clone()))),
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .padding(iced::Padding { top: 2.0, right: 6.0, bottom: 6.0, left: 6.0 }),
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
    scrollable(super::dashboard::centred(page.padding([28, 32]), 1500.0)).height(Length::Fill).into()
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
        text_input("Search recordings", &st.query).on_input(|t| lib(Msg::Search(t))).padding([8, 12]).size(l.fs(13.0)).width(Length::Fill),
        choose(&l, sorts, &st.sort, |s| lib(Msg::SortBy(s))),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let mut page = Column::new().spacing(18).push(top).push(tabs(app)).push(controls);
    if let Some(chips) = filter_chips(app) {
        page = page.push(chips);
    }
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
                                column![
                                    l.body(ellipsize(&name_of(&path), width - 24.0, l.fs(14.0))).font(crate::style::semibold()).wrapping(text::Wrapping::None),
                                    l.caption(ellipsize(&card_details(item, width), width - 24.0, l.fs(12.0))).wrapping(text::Wrapping::None)
                                ]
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
    scrollable(super::dashboard::centred(page.padding([28, 32]), 1500.0)).height(Length::Fill).into()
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

    let preview: Element<'a, Message> = if let Some(p) = &st.player {
        player_view(app, p)
    } else {
        match &item.thumb {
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
        }
    };

    let mut actions = Row::new().spacing(8).push(action(&l, Some("play"), "Play", Kind::Primary, Some(lib(Msg::Play(path.clone())))));
    actions = actions
        .push(action(&l, Some("play"), "Open externally", Kind::Secondary, Some(lib(Msg::PlayExternal(path.clone())))))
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
        organise(app, &path),
        editing(app, item, &path),
    ]
    .spacing(18);
    scrollable(super::dashboard::centred(page.padding([24, 32]), 1100.0)).height(Length::Fill).into()
}

/// "All", "Favourites" and one chip per tag, shown once there is something to filter by.
fn filter_chips(app: &App) -> Option<Element<'_, Message>> {
    let l = app.look;
    let st = &app.library;
    let tags = st.index.tags();
    let any_favorite = st.items.iter().any(|i| st.index.is_favorite(&i.entry.path));
    if tags.is_empty() && !any_favorite {
        return None;
    }
    let chip = |label: String, icon: Option<&str>, filter: Filter| {
        let active = st.filter == filter;
        let color = if active { l.text } else { l.text2 };
        let mut content = Row::new().spacing(6).align_y(Alignment::Center);
        if let Some(icon) = icon {
            content = content.push(l.icon(icon, 13.0, if active { l.accent } else { color }));
        }
        content = content.push(text(label).size(l.fs(12.0)).color(color));
        button(content).padding([5, 12]).style(l.segment(active)).on_press(lib(Msg::SetFilter(filter)))
    };
    let mut row = Row::new().spacing(6).align_y(Alignment::Center).push(chip("All".into(), None, Filter::All));
    if any_favorite {
        row = row.push(chip("Favourites".into(), Some("star-fill"), Filter::Favorites));
    }
    for (tag, count) in tags {
        row = row.push(chip(format!("{tag} · {count}"), Some("tag"), Filter::Tag(tag)));
    }
    Some(scrollable(row).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0))).into())
}

/// Minutes, seconds and tenths: `1:05.3`.
fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// Favourite and tags for one recording.
fn organise<'a>(app: &'a App, path: &PathBuf) -> Element<'a, Message> {
    let l = app.look;
    let st = &app.library;
    let favorite = st.index.is_favorite(path);
    let star = button(
        row![l.icon(if favorite { "star-fill" } else { "star" }, 15.0, if favorite { l.warning } else { l.text2 }), text(if favorite { "Favourite" } else { "Add to favourites" }).size(l.fs(13.0))]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .style(l.secondary())
    .on_press(lib(Msg::Favorite(path.clone())));
    let mut tags = Row::new().spacing(6).align_y(Alignment::Center);
    for tag in st.index.meta(path).tags {
        tags = tags.push(
            button(row![l.icon("tag", 12.0, l.text2), text(tag.clone()).size(l.fs(12.0)), l.icon("close", 11.0, l.muted)].spacing(6).align_y(Alignment::Center))
                .padding([4, 10])
                .style(l.segment(false))
                .on_press(lib(Msg::RemoveTag(path.clone(), tag))),
        );
    }
    let add = row![
        text_input("Add a tag, then Enter", &st.tag_input)
            .on_input(|t| lib(Msg::TagInput(t)))
            .on_submit(lib(Msg::AddTags(path.clone())))
            .padding([7, 12])
            .size(l.fs(13.0))
            .width(220),
        action(&l, None, "Add", Kind::Secondary, (!st.tag_input.trim().is_empty()).then(|| lib(Msg::AddTags(path.clone())))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    column![row![star, tags].spacing(12).align_y(Alignment::Center), add].spacing(10).into()
}

fn frame_box<'a>(app: &App, picture: Option<&iced::widget::image::Handle>, at: f64, caption: &str) -> Element<'a, Message> {
    let l = app.look;
    let pic: Element<'a, Message> = match picture {
        Some(handle) => image(handle.clone()).width(176).height(99).content_fit(ContentFit::Cover).border_radius(l.radius - 4.0).into(),
        None => container(l.icon("record", 18.0, l.muted)).center(Length::Fill).width(176).height(99).style(l.thumb()).into(),
    };
    column![pic, row![l.caption(caption.to_string()), space().width(Length::Fill), l.caption(clock(at))]].spacing(4).width(176).into()
}

/// Cut, GIF, smaller copy, conversion and sharing for the recording that is open.
fn editing<'a>(app: &'a App, item: &Item, path: &PathBuf) -> Element<'a, Message> {
    let l = app.look;
    let st = &app.library;
    let e = &st.edit;
    let total = item.info.as_ref().map_or(0.0, |i| i.seconds);
    if total <= 0.0 {
        return section(&l, "Edit and export", group(&l, vec![setting(&l, "Reading the recording…", "", column![])]));
    }
    let busy = st.running.is_some();
    let go = |press: Message| (!busy).then_some(press);
    let range = |label: &'static str, value: f64, on: fn(f64) -> Msg| {
        row![
            container(l.secondary_text(label)).width(52),
            slider(0.0..=total, value, move |v| lib(on(v))).step(0.1).on_release(lib(Msg::EditRelease)).width(Length::Fill),
            container(text(clock(value)).size(l.fs(13.0)).color(l.text2).font(crate::style::mono())).width(72).align_x(iced::alignment::Horizontal::Right),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
    };
    let kept = (e.end - e.start).max(0.0);
    let cut = column![
        row![frame_box(app, st.frames.start.as_ref(), e.start, "Starts here"), frame_box(app, st.frames.end.as_ref(), e.end, "Ends here")].spacing(14),
        range("Start", e.start, Msg::EditStart),
        range("End", e.end, Msg::EditEnd),
        row![
            l.secondary_text(format!("Keeps {} of {}", clock(kept), clock(total))),
            space().width(Length::Fill),
            l.secondary_text("Exact frame (a fast cut can start a little early)"),
            switch(&l, e.exact, |v| lib(Msg::EditExact(v))),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        row![
            action(&l, Some("scissors"), "Save the cut", Kind::Primary, go(lib(Msg::Make(path.clone(), Make::Cut)))),
            action(&l, Some("image"), "Make a GIF of it", Kind::Secondary, go(lib(Msg::Make(path.clone(), Make::Gif)))),
        ]
        .spacing(8),
    ]
    .spacing(12);
    let fps = [(10u32, "10"), (15, "15"), (20, "20")];
    let widths = [(480u32, "480"), (640, "640"), (800, "800")];
    let gif = group(
        &l,
        vec![
            setting(&l, "GIF frames per second", "More is smoother and bigger", segmented(&l, &fps, &e.gif_fps, |v| lib(Msg::GifFps(v)))),
            setting(&l, "GIF width in pixels", "", segmented(&l, &widths, &e.gif_width, |v| lib(Msg::GifWidth(v)))),
        ],
    );
    let squeezes: Vec<(Squeeze, &str)> = Squeeze::ALL.iter().map(|s| (*s, s.label())).collect();
    let containers: Vec<(Container, &str)> = Container::ALL.iter().map(|c| (*c, c.label())).collect();
    let heights: Vec<Choice<u32>> = [(0u32, "Same as the original"), (1080, "1080p"), (720, "720p"), (480, "480p")].iter().map(|(v, n)| Choice::new(*v, *n)).collect();
    let copy = group(
        &l,
        vec![
            setting(&l, "Format", "", segmented(&l, &containers, &e.container, |v| lib(Msg::SetContainer(v)))),
            setting(&l, "Quality", "Smaller files look softer", segmented(&l, &squeezes, &e.squeeze, |v| lib(Msg::SetSqueeze(v)))),
            setting(&l, "Largest height", "A picture is never made larger", choose(&l, heights, &e.height, |v| lib(Msg::SetHeight(v)))),
            row![
                action(&l, Some("download"), "Make a smaller copy", Kind::Primary, go(lib(Msg::Make(path.clone(), Make::Compress)))),
                action(&l, None, "Only change the format", Kind::Secondary, go(lib(Msg::Make(path.clone(), Make::Convert)))),
            ]
            .spacing(8)
            .into(),
        ],
    );
    let share = row![
        action(&l, Some("copy"), "Copy the file", Kind::Secondary, Some(lib(Msg::CopyFile(path.clone())))),
        action(&l, None, "Copy its location", Kind::Ghost, Some(lib(Msg::CopyPath(path.clone())))),
    ]
    .spacing(8);
    let mut panel = Column::new().spacing(18);
    if let Some(run) = &st.running {
        panel = panel.push(
            container(
                column![
                    row![l.body(format!("{}… {}%", run.label, (run.progress * 100.0).round() as u32)), space().width(Length::Fill), action(&l, None, "Cancel", Kind::Secondary, Some(lib(Msg::CancelJob)))]
                        .align_y(Alignment::Center),
                    progress_bar(0.0..=1.0, run.progress).girth(6),
                ]
                .spacing(10),
            )
            .padding(14)
            .style(l.card()),
        );
    }
    panel = panel
        .push(section(&l, "Cut a piece", container(cut).padding(14).style(l.card())))
        .push(section(&l, "GIF options", gif))
        .push(section(&l, "Smaller copy or other format", copy))
        .push(section(&l, "Share", share));
    panel.into()
}

#[cfg(test)]
mod tests {
    use super::ellipsize;

    #[test]
    fn short_text_is_kept_and_long_text_gets_an_ellipsis_that_fits() {
        assert_eq!(ellipsize("Screenshot", 240.0, 14.0), "Screenshot");
        let long = "Screenshot 2026-12-23 02-18-33 of the quarterly report";
        let cut = ellipsize(long, 150.0, 14.0);
        assert!(cut.ends_with('…') && cut.chars().count() < long.chars().count());
        // About 0.58 of the size per letter: it fits in the width it was cut for.
        assert!(cut.chars().count() as f32 * 14.0 * 0.58 <= 150.0 + 14.0);
        // Never shorter than a few letters, and safe with other alphabets.
        assert!(ellipsize(long, 1.0, 14.0).chars().count() >= 4);
        assert_eq!(ellipsize("日本語のとても長いファイル名です", 80.0, 14.0).chars().last(), Some('…'));
    }
}

/// The playing video, with a play/pause button, a seek bar and the time.
/// Full screen: only the picture and the controls, on black.
pub fn player_view<'a>(app: &'a App, p: &'a crate::player::Player) -> Element<'a, Message> {
    let l = app.look;
    let full = p.fullscreen;
    // The shader keeps the video's proportions inside its box.
    let screen: Element<'a, Message> = container(
        iced::widget::shader(crate::video::Video { frame: p.frame.clone() }).width(Length::Fill).height(Length::Fill),
    )
    .width(Length::Fill)
    .height(if full { Length::Fill } else { Length::Fixed(440.0) })
    .into();
    let screen = iced::widget::mouse_area(screen)
        .on_press(lib(Msg::PlayToggle))
        .on_double_click(lib(Msg::PlayFullscreen(!full)));
    let total = p.duration.max(0.1);
    let ink = if full { iced::Color::from_rgb(0.85, 0.85, 0.85) } else { l.text2 };
    let controls = row![
        action(&l, Some(if p.playing { "pause" } else { "play" }), "", Kind::Secondary, Some(lib(Msg::PlayToggle))),
        text(clock(p.position)).size(l.fs(12.0)).color(ink),
        slider(0.0..=total, p.position.min(total), |v| lib(Msg::PlaySeek(v))).step(0.05).on_release(lib(Msg::PlaySeekRelease)).width(Length::Fill),
        text(clock(p.duration)).size(l.fs(12.0)).color(ink),
        action(&l, Some("maximize"), "", Kind::Ghost, Some(lib(Msg::PlayFullscreen(!full)))),
        action(&l, Some("close"), "", Kind::Ghost, Some(lib(Msg::PlayStop))),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if full {
        return container(column![screen, container(controls).padding([8, 20])].spacing(4))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_: &iced::Theme| container::Style { background: Some(iced::Background::Color(iced::Color::BLACK)), ..Default::default() })
            .into();
    }
    column![screen, controls].spacing(10).into()
}
