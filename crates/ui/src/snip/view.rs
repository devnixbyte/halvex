//! The editor on screen: the frozen monitor, the selection, the markup and the toolbar.

use super::{
    render::{text_outline, Frame, Seg},
    shape::{prims, rect_between, thin, Kind, Prim, Pt, Shape, Tool, MOSAIC_CELL},
    Msg, Snip, COLORS, WIDTHS,
};
use crate::{
    app::{App, Message},
    region::{drag, hit, interaction, Grab, Rect},
    style::{bold, Look},
};
use iced::{
    mouse,
    widget::{
        button, canvas::{self, Frame as Canvas, Geometry, LineCap, LineJoin, Path, Stroke, Text},
        column, container, image, row, slider, space, stack, text, text_input, tooltip,
    },
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Rectangle, Renderer, Size, Theme,
};
use std::sync::Arc;

/// The toolbar as laid out (measured from a rendered one, with a little to spare) and the room kept
/// around it. The width must not be smaller than the real bar, or its right end leaves the screen.
const TOOLBAR_W: f64 = 1020.0;
const TOOLBAR_H: f64 = 52.0;
const EDGE: f64 = 8.0;
/// The left end of the toolbar is the handle that drags it.
const GRIP_W: f64 = 34.0;
/// The size label sits just above the selection, so a toolbar above it must clear that too.
const LABEL_GAP: f64 = 38.0;

fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgb8(c[0], c[1], c[2])
}

fn rgba(c: [u8; 4]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], f32::from(c[3]) / 255.0)
}

enum Gesture {
    None,
    Select { grab: Grab, start: Option<Rect>, from: Pt },
    Draw { start: Pt, points: Vec<Pt> },
    /// The toolbar is being dragged; this is where on it the pointer took hold.
    Bar { dx: f64, dy: f64 },
}

impl Default for Gesture {
    fn default() -> Self {
        Self::None
    }
}

struct Editor<'a> {
    output: &'a str,
    snip: &'a Snip,
    look: &'a Look,
    frame: Option<Arc<Frame>>,
    /// On-screen pixels per picture pixel (always 1 over the screen; the editor window can zoom).
    zoom: f32,
}

impl Editor<'_> {
    fn selection(&self) -> Option<Rect> {
        (self.snip.active.as_deref() == Some(self.output)).then_some(self.snip.sel).flatten()
    }

    /// The toolbar's corner on this monitor, when there is one to show.
    fn bar_corner(&self, screen: (f64, f64)) -> Option<(f64, f64)> {
        if self.snip.windowed || self.snip.busy.is_some() {
            return None;
        }
        Some(bar_origin(self.snip, self.selection()?, screen))
    }

    fn shape(&self, start: Pt, end: Pt, points: &[Pt]) -> Option<Shape> {
        let s = self.snip;
        let rect = rect_between(start, end);
        let big = rect.w >= 3.0 && rect.h >= 3.0;
        let kind = match s.tool {
            Tool::Pen => Kind::Pen(points.to_vec()),
            Tool::Arrow => (rect.w.hypot(rect.h) >= 6.0).then_some(Kind::Arrow(start, end))?,
            Tool::Rect => big.then_some(Kind::Rect(rect))?,
            Tool::Ellipse => big.then_some(Kind::Ellipse(rect))?,
            Tool::Highlight => big.then_some(Kind::Highlight(rect))?,
            Tool::Blur => big.then_some(Kind::Blur(rect))?,
            Tool::Select | Tool::Text => return None,
        };
        Some(Shape { kind, color: s.color, width: s.width })
    }

    fn draw_shape(&self, canvas: &mut Canvas, shape: &Shape) {
        let z = f64::from(self.zoom);
        for prim in prims(shape) {
            match prim {
                Prim::Line { points, closed, width, color } => {
                    let width = width * z;
                    let path = Path::new(|b| {
                        for (i, p) in points.iter().enumerate() {
                            let at = Point::new((p.0 * z) as f32, (p.1 * z) as f32);
                            if i == 0 {
                                b.move_to(at);
                            } else {
                                b.line_to(at);
                            }
                        }
                        if closed {
                            b.close();
                        }
                    });
                    canvas.stroke(
                        &path,
                        Stroke::default()
                            .with_width(width as f32)
                            .with_color(rgba(color))
                            .with_line_cap(LineCap::Round)
                            .with_line_join(LineJoin::Round),
                    );
                }
                Prim::Fill { rect, color } => {
                    canvas.fill_rectangle(
                        Point::new((rect.x * z) as f32, (rect.y * z) as f32),
                        Size::new((rect.w * z) as f32, (rect.h * z) as f32),
                        rgba(color),
                    );
                }
                Prim::Mosaic { rect } => self.mosaic(canvas, rect),
                Prim::Text { at, text, size, color } => self.text(canvas, (at.0 * z, at.1 * z), &text, size * z, rgba(color)),
            }
        }
    }

    /// Text is filled from the same glyph outlines the export draws, so the two always agree.
    fn text(&self, canvas: &mut Canvas, at: Pt, text: &str, size: f64, color: Color) {
        let Some(segs) = text_outline(text, at, size) else {
            canvas.fill_text(Text {
                content: text.to_string(),
                position: Point::new(at.0 as f32, at.1 as f32),
                color,
                size: (size as f32).into(),
                font: bold(),
                ..Text::default()
            });
            return;
        };
        let p = |(x, y): (f32, f32)| Point::new(x, y);
        let path = Path::new(|b| {
            for seg in segs {
                match seg {
                    Seg::Move(a) => b.move_to(p(a)),
                    Seg::Line(a) => b.line_to(p(a)),
                    Seg::Quad(c, a) => b.quadratic_curve_to(p(c), p(a)),
                    Seg::Cubic(c1, c2, a) => b.bezier_curve_to(p(c1), p(c2), p(a)),
                    Seg::Close => b.close(),
                }
            }
        });
        canvas.fill(&path, color);
    }

    /// Blocks of the average colour of the frozen pixels underneath.
    fn mosaic(&self, canvas: &mut Canvas, rect: Rect) {
        let Some(frame) = &self.frame else { return };
        let z = f64::from(self.zoom);
        let k = frame.scale();
        let (fw, fh) = (i64::from(frame.width), i64::from(frame.height));
        let mut y = rect.y;
        while y < rect.y + rect.h {
            let ch = MOSAIC_CELL.min(rect.y + rect.h - y);
            let mut x = rect.x;
            while x < rect.x + rect.w {
                let cw = MOSAIC_CELL.min(rect.x + rect.w - x);
                let (px0, py0) = (((x * k) as i64).clamp(0, fw - 1), ((y * k) as i64).clamp(0, fh - 1));
                let (px1, py1) = ((((x + cw) * k) as i64).clamp(px0 + 1, fw), (((y + ch) * k) as i64).clamp(py0 + 1, fh));
                let mut sum = [0u64; 3];
                let mut n = 0u64;
                // Sampling every other pixel is plenty for an average.
                for py in (py0..py1).step_by(2) {
                    for px in (px0..px1).step_by(2) {
                        let i = ((py * fw + px) * 4) as usize;
                        for c in 0..3 {
                            sum[c] += u64::from(frame.rgba[i + c]);
                        }
                        n += 1;
                    }
                }
                if n > 0 {
                    let c = [0, 1, 2].map(|c| (sum[c] / n) as u8);
                    // A hair larger than the cell, so no seams show.
                    canvas.fill_rectangle(
                        Point::new((x * z) as f32, (y * z) as f32),
                        Size::new((cw * z) as f32 + 0.5, (ch * z) as f32 + 0.5),
                        rgb(c),
                    );
                }
                x += MOSAIC_CELL;
            }
            y += MOSAIC_CELL;
        }
    }
}

impl canvas::Program<Message> for Editor<'_> {
    type State = Gesture;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        if self.snip.busy.is_some() || !self.snip.ready() {
            return None;
        }
        let z = f64::from(self.zoom);
        let at = cursor.position_in(bounds).map(|p| (f64::from(p.x) / z, f64::from(p.y) / z));
        let size = (f64::from(bounds.width) / z, f64::from(bounds.height) / z);
        let out = || self.output.to_string();
        let publish = |m: Msg| Some(canvas::Action::publish(Message::Snip(m)).and_capture());
        match event {
            iced::Event::Mouse(Mouse::ButtonPressed(Button::Left)) => {
                let p = at?;
                if self.snip.windowed && self.snip.tool == Tool::Select {
                    return None;
                }
                if let Some(origin) = self.bar_corner(size) {
                    match on_bar(origin, p) {
                        (_, true) => {
                            *state = Gesture::Bar { dx: p.0 - origin.0, dy: p.1 - origin.1 };
                            return Some(canvas::Action::request_redraw().and_capture());
                        }
                        // The bar's own padding: not the start of a new selection.
                        (true, false) => return Some(canvas::Action::request_redraw().and_capture()),
                        _ => {}
                    }
                }
                let selection = self.selection();
                let grab = hit(selection, p.0, p.1);
                let drawing = self.snip.tool != Tool::Select && selection.is_some() && grab == Grab::Move;
                if drawing {
                    if self.snip.tool == Tool::Text {
                        return publish(Msg::TextAt(p));
                    }
                    *state = Gesture::Draw { start: p, points: vec![p] };
                } else {
                    *state = Gesture::Select { grab, start: selection, from: p };
                }
                Some(canvas::Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(Mouse::CursorMoved { .. }) => {
                let to = match at {
                    Some(p) => p,
                    None => {
                        let p = cursor.position()?;
                        ((f64::from(p.x - bounds.x) / z).clamp(0.0, size.0), (f64::from(p.y - bounds.y) / z).clamp(0.0, size.1))
                    }
                };
                match state {
                    Gesture::Select { grab, start, from } => {
                        let rect = drag(*grab, *start, *from, to, size);
                        publish(Msg::Select(out(), Some(rect)))
                    }
                    Gesture::Draw { points, .. } => {
                        thin(points, to, 1.5);
                        if let Some(last) = points.last_mut() {
                            // Keep the live end on the cursor for the two-point shapes.
                            if self.snip.tool != Tool::Pen {
                                *last = to;
                            }
                        }
                        Some(canvas::Action::request_redraw().and_capture())
                    }
                    Gesture::Bar { dx, dy } => {
                        let (x, y) = keep_on_screen((to.0 - *dx, to.1 - *dy), size);
                        publish(Msg::BarTo(x, y))
                    }
                    Gesture::None => None,
                }
            }
            iced::Event::Mouse(Mouse::ButtonReleased(Button::Left)) => match std::mem::take(state) {
                Gesture::Select { .. } => {
                    let tiny = self.selection().is_some_and(|r| r.w < 8.0 || r.h < 8.0);
                    tiny.then(|| canvas::Action::publish(Message::Snip(Msg::Select(out(), None))).and_capture())
                }
                Gesture::Draw { start, points } => {
                    let end = points.last().copied().unwrap_or(start);
                    let shape = self.shape(start, end, &points)?;
                    publish(Msg::Commit(shape))
                }
                Gesture::Bar { .. } => Some(canvas::Action::request_redraw().and_capture()),
                Gesture::None => None,
            },
            _ => None,
        }
    }

    fn draw(&self, state: &Self::State, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut canvas = Canvas::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let active = self.snip.active.as_deref() == Some(self.output);
        if active {
            for shape in &self.snip.shapes {
                self.draw_shape(&mut canvas, shape);
            }
            if let Gesture::Draw { start, points } = state {
                let end = points.last().copied().unwrap_or(*start);
                if let Some(shape) = self.shape(*start, end, points) {
                    self.draw_shape(&mut canvas, &shape);
                }
            }
        }
        if self.snip.windowed {
            return vec![canvas.into_geometry()];
        }
        let dim = Color::from_rgba(0.04, 0.04, 0.06, 0.55);
        let Some(r) = self.selection() else {
            canvas.fill_rectangle(Point::ORIGIN, Size::new(w, h), dim);
            return vec![canvas.into_geometry()];
        };
        let (x, y, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        canvas.fill_rectangle(Point::ORIGIN, Size::new(w, y.max(0.0)), dim);
        canvas.fill_rectangle(Point::new(0.0, y + rh), Size::new(w, (h - y - rh).max(0.0)), dim);
        canvas.fill_rectangle(Point::new(0.0, y), Size::new(x.max(0.0), rh), dim);
        canvas.fill_rectangle(Point::new(x + rw, y), Size::new((w - x - rw).max(0.0), rh), dim);
        canvas.stroke_rectangle(
            Point::new(x, y),
            Size::new(rw, rh),
            Stroke::default().with_width(1.5).with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.9)),
        );
        if self.snip.tool == Tool::Select {
            let accent = self.look.accent;
            for (hx, hy) in [
                (x, y), (x + rw / 2.0, y), (x + rw, y),
                (x, y + rh / 2.0), (x + rw, y + rh / 2.0),
                (x, y + rh), (x + rw / 2.0, y + rh), (x + rw, y + rh),
            ] {
                let square = Path::rectangle(Point::new(hx - 4.5, hy - 4.5), Size::new(9.0, 9.0));
                canvas.fill(&square, Color::WHITE);
                canvas.stroke(&square, Stroke::default().with_width(1.5).with_color(accent));
            }
        }
        let label = format!("{} × {}", r.w.round() as u32, r.h.round() as u32);
        let (pw, ph) = (label.len() as f32 * 8.0 + 18.0, 26.0);
        let px = x.min(w - pw - 4.0).max(4.0);
        let py = if y > ph + 10.0 { y - ph - 6.0 } else { y + 6.0 };
        canvas.fill(&Path::rounded_rectangle(Point::new(px, py), Size::new(pw, ph), 7.0.into()), Color::from_rgba(0.09, 0.09, 0.11, 0.92));
        canvas.fill_text(Text {
            content: label,
            position: Point::new(px + 9.0, py + 5.0),
            color: Color::WHITE,
            size: 13.0.into(),
            ..Text::default()
        });
        vec![canvas.into_geometry()]
    }

    fn mouse_interaction(&self, state: &Self::State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if self.snip.busy.is_some() {
            return mouse::Interaction::Wait;
        }
        let z = f64::from(self.zoom);
        match state {
            Gesture::Draw { .. } => mouse::Interaction::Crosshair,
            Gesture::Bar { .. } => mouse::Interaction::Grabbing,
            Gesture::Select { grab, .. } => interaction(*grab, true),
            Gesture::None => {
                let Some(p) = cursor.position_in(bounds) else { return mouse::Interaction::Crosshair };
                let size = (f64::from(bounds.width) / z, f64::from(bounds.height) / z);
                if let Some(origin) = self.bar_corner(size) {
                    let here = (f64::from(p.x) / z, f64::from(p.y) / z);
                    match on_bar(origin, here) {
                        (_, true) => return mouse::Interaction::Grab,
                        (true, false) => return mouse::Interaction::None,
                        _ => {}
                    }
                }
                let grab = hit(self.selection(), f64::from(p.x) / z, f64::from(p.y) / z);
                // Inside the area a drawing tool draws; only the Select tool moves it.
                if grab == Grab::Move && (self.snip.tool != Tool::Select || self.snip.windowed) {
                    return mouse::Interaction::Crosshair;
                }
                interaction(grab, false)
            }
        }
    }
}

fn separator<'a>(look: &Look) -> Element<'a, Message> {
    let color = look.border;
    container(space())
        .width(1)
        .height(24)
        .style(move |_| container::Style { background: Some(Background::Color(color)), ..container::Style::default() })
        .into()
}

fn tip<'a>(look: &Look, content: impl Into<Element<'a, Message>>, label: &'a str) -> Element<'a, Message> {
    tip_at(look, content, label, tooltip::Position::Top)
}

fn tip_at<'a>(look: &Look, content: impl Into<Element<'a, Message>>, label: &'a str, at: tooltip::Position) -> Element<'a, Message> {
    tooltip(content, container(text(label).size(12)).padding([4, 8]).style(look.panel()), at).gap(6).into()
}

fn icon_button<'a>(look: &Look, icon: &str, label: &'a str, active: bool, press: Option<Message>) -> Element<'a, Message> {
    icon_button_at(look, icon, label, active, press, tooltip::Position::Top)
}

fn icon_button_at<'a>(
    look: &Look,
    icon: &str,
    label: &'a str,
    active: bool,
    press: Option<Message>,
    at: tooltip::Position,
) -> Element<'a, Message> {
    let color = if active { look.accent } else { look.text2 };
    let b = button(look.icon(icon, 18.0, color)).padding(8);
    let b = if active { b.style(look.segment(true)) } else { b.style(look.ghost()) };
    tip_at(look, b.on_press_maybe(press), label, at)
}

fn swatch<'a>(look: &Look, color: [u8; 3], chosen: bool) -> Element<'a, Message> {
    swatch_sized(look, color, chosen, 18.0)
}

fn swatch_sized<'a>(look: &Look, color: [u8; 3], chosen: bool, d: f32) -> Element<'a, Message> {
    let ring = if chosen { look.text } else { Color::TRANSPARENT };
    let dot = container(space())
        .width(d)
        .height(d)
        .style(move |_| container::Style {
            background: Some(Background::Color(rgb(color))),
            border: Border { color: Color::from_rgba(0.0, 0.0, 0.0, 0.35), width: 1.0, radius: (d / 2.0).into() },
            ..container::Style::default()
        });
    button(container(dot).padding(2).style(move |_| container::Style {
        border: Border { color: ring, width: 2.0, radius: 12.0.into() },
        ..container::Style::default()
    }))
    .padding(2)
    .style(look.ghost())
    .on_press(Message::Snip(Msg::Color(color)))
    .into()
}

fn width_button<'a>(look: &Look, width: f64, chosen: bool) -> Element<'a, Message> {
    let color = if chosen { look.accent_fg } else { look.text };
    let d = (width as f32 * 1.6 + 2.0).min(18.0);
    let dot = container(space()).width(d).height(d).style(move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border { radius: (d / 2.0).into(), ..Border::default() },
        ..container::Style::default()
    });
    let b = button(container(dot).width(18).height(18).center(18)).padding(5);
    let b = if chosen { b.style(look.primary()) } else { b.style(look.ghost()) };
    b.on_press(Message::Snip(Msg::Width(width))).into()
}

fn copy_button<'a>(look: &Look) -> Element<'a, Message> {
    tip(
        look,
        button(row![look.icon("copy", 16.0, look.accent_fg), text("Copy").size(13)].spacing(8).align_y(Alignment::Center))
            .padding([8, 14])
            .style(look.primary())
            .on_press(Message::Snip(Msg::Copy)),
        "Copy to the clipboard (Enter)",
    )
}

fn toolbar<'a>(snip: &'a Snip, look: &'a Look) -> Element<'a, Message> {
    if let Some(label) = snip.busy {
        return container(text(label).size(14)).padding([12, 20]).style(look.panel()).into();
    }
    let s = |m: Msg| Some(Message::Snip(m));
    let mut tools = row![].spacing(2).align_y(Alignment::Center);
    for t in Tool::ALL {
        tools = tools.push(icon_button(look, t.icon(), t.label(), snip.tool == t, s(Msg::Tool(t))));
    }
    let mut colors = row![].spacing(0).align_y(Alignment::Center);
    for c in COLORS {
        colors = colors.push(swatch(look, c, snip.color == c));
    }
    let mut widths = row![].spacing(2).align_y(Alignment::Center);
    for w in WIDTHS {
        widths = widths.push(width_button(look, w, (snip.width - w).abs() < 0.01));
    }
    let history = row![
        icon_button(look, "undo", "Undo (Ctrl+Z)", false, snip.can_undo().then(|| Message::Snip(Msg::Undo))),
        icon_button(look, "redo", "Redo (Ctrl+Shift+Z)", false, snip.can_redo().then(|| Message::Snip(Msg::Redo))),
    ]
    .spacing(2);
    let actions = row![
        icon_button(look, "scan-text", "Copy the text in this area", false, s(Msg::ReadText)),
        icon_button(look, "qr", "Read a QR code", false, s(Msg::ReadQr)),
        // A pin belongs on the screen it was taken from; the editor window is already separate.
        icon_button(look, "pin", "Pin to the screen", false, s(Msg::Pin)),
        icon_button(look, "pencil", "Edit in a separate window", false, s(Msg::EditWindow)),
        icon_button(look, "download", "Save (Ctrl+S)", false, s(Msg::Save)),
        copy_button(look),
        icon_button(look, "close", "Cancel (Esc)", false, Some(Message::SnipClose)),
    ]
    .spacing(2)
    .align_y(Alignment::Center);
    let bar = row![grip(look), tools, separator(look), colors, widths, separator(look), history, separator(look), actions]
        .spacing(10)
        .align_y(Alignment::Center);
    container(bar).padding([6, 10]).height(TOOLBAR_H as f32 - 6.0).style(look.panel()).into()
}

/// Where the toolbar goes by itself: below the selection, else above it, else inside at the bottom.
fn toolbar_at(sel: Rect, screen: (f64, f64)) -> (f64, f64) {
    let x = (sel.x + sel.w - TOOLBAR_W).clamp(EDGE, (screen.0 - TOOLBAR_W - EDGE).max(EDGE));
    let below = sel.y + sel.h + 10.0;
    let y = if below + TOOLBAR_H + EDGE <= screen.1 {
        below
    } else if sel.y - TOOLBAR_H - LABEL_GAP >= EDGE {
        sel.y - TOOLBAR_H - LABEL_GAP
    } else {
        (sel.y + sel.h - TOOLBAR_H - 10.0).max(EDGE)
    };
    (x, y)
}

/// Keeps a toolbar corner where the whole bar is on the screen.
fn keep_on_screen((x, y): (f64, f64), screen: (f64, f64)) -> (f64, f64) {
    (x.clamp(EDGE, (screen.0 - TOOLBAR_W - EDGE).max(EDGE)), y.clamp(EDGE, (screen.1 - TOOLBAR_H - EDGE).max(EDGE)))
}

/// The toolbar's top-left corner: where the user left it, else beside the selection.
fn bar_origin(snip: &Snip, sel: Rect, screen: (f64, f64)) -> (f64, f64) {
    match snip.bar {
        Some(at) => keep_on_screen(at, screen),
        None => toolbar_at(sel, screen),
    }
}

/// Is `p` on the toolbar, and is it on the handle?
fn on_bar(origin: (f64, f64), p: Pt) -> (bool, bool) {
    let inside = p.0 >= origin.0 && p.0 <= origin.0 + TOOLBAR_W && p.1 >= origin.1 && p.1 <= origin.1 + TOOLBAR_H;
    (inside, inside && p.0 <= origin.0 + GRIP_W)
}

/// Six dots, the usual sign that a thing can be picked up.
fn grip<'a>(look: &Look) -> Element<'a, Message> {
    let color = look.muted;
    let dot = move || {
        container(space()).width(3).height(3).style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border { radius: 1.5.into(), ..Border::default() },
            ..container::Style::default()
        })
    };
    let pair = move || row![dot(), dot()].spacing(3);
    container(column![pair(), pair(), pair()].spacing(3)).center_y(Length::Fill).into()
}

/// The box for text being typed, placed where it was clicked.
fn text_layer<'a>(snip: &'a Snip, zoom: f32) -> Option<Element<'a, Message>> {
    let (at, value) = snip.text.as_ref()?;
    let size = super::shape::text_size(snip.width) as f32 * zoom;
    let color = rgb(snip.color);
    let input = text_input("Type, then press Enter", value)
        .id(super::text_input_id())
        .on_input(|v| Message::Snip(Msg::TextInput(v)))
        .on_submit(Message::Snip(Msg::TextCommit))
        .size(size)
        .padding(2)
        .width(Length::Fixed(((value.chars().count() + 14) as f32 * size * 0.62).clamp(220.0, 900.0)))
        .font(bold())
        .style(move |_, _| text_input::Style {
            background: Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45)),
            border: Border { color, width: 1.0, radius: 4.0.into() },
            icon: color,
            placeholder: Color::from_rgba(1.0, 1.0, 1.0, 0.5),
            value: color,
            selection: Color::from_rgba(0.4, 0.6, 1.0, 0.5),
        });
    Some(
        container(input)
            .padding(Padding { top: at.1 as f32 * zoom, left: at.0 as f32 * zoom, right: 0.0, bottom: 0.0 })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

/// A flat strip of the window's chrome: header, status bar, the side panels.
fn flat(look: &Look) -> impl Fn(&Theme) -> container::Style {
    let (bg, line) = (look.surface, look.border);
    move |_| container::Style {
        background: Some(Background::Color(bg)),
        border: Border { color: line, width: 0.0, radius: 0.0.into() },
        ..container::Style::default()
    }
}

fn line<'a>(look: &Look, vertical: bool) -> Element<'a, Message> {
    let color = look.border;
    let c = container(space()).style(move |_| container::Style { background: Some(Background::Color(color)), ..container::Style::default() });
    if vertical { c.width(1).height(Length::Fill).into() } else { c.width(Length::Fill).height(1).into() }
}

fn section<'a>(look: &Look, title: &'a str, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![look.caption(title).font(crate::style::semibold()), body.into()].spacing(10).into()
}

fn small_button<'a>(look: &Look, label: &'a str, press: Msg) -> Element<'a, Message> {
    button(text(label).size(13)).padding([3, 10]).style(look.ghost()).on_press(Message::Snip(press)).into()
}

/// Tools down the left edge.
fn rail<'a>(snip: &'a Snip, look: &Look) -> Element<'a, Message> {
    let mut tools = column![].spacing(4).align_x(Alignment::Center);
    for t in Tool::ALL.into_iter().filter(|t| *t != Tool::Select) {
        let press = Some(Message::Snip(Msg::Tool(t)));
        tools = tools.push(icon_button_at(look, t.icon(), t.label(), snip.tool == t, press, tooltip::Position::Right));
    }
    container(tools).padding([12, 8]).height(Length::Fill).style(flat(look)).into()
}

/// The panel on the right: what the current tool will draw with.
fn inspector<'a>(snip: &'a Snip, look: &Look) -> Element<'a, Message> {
    let mut colors = row![].spacing(0);
    for c in COLORS {
        colors = colors.push(swatch_sized(look, c, snip.color == c, 20.0));
    }
    let dot = (snip.width as f32 * 1.4).clamp(4.0, 30.0);
    let preview = container(
        container(space()).width(dot).height(dot).style({
            let c = rgb(snip.color);
            move |_| container::Style {
                background: Some(Background::Color(c)),
                border: Border { radius: (dot / 2.0).into(), ..Border::default() },
                ..container::Style::default()
            }
        }),
    )
    .center(34);
    let width = column![
        slider(2.0..=24.0, snip.width, |v| Message::Snip(Msg::Width(v.round()))).step(1.0),
        row![preview, look.body(format!("{} px", snip.width.round())).font(crate::style::semibold())]
            .spacing(8)
            .align_y(Alignment::Center),
    ]
    .spacing(6);
    let shapes = snip.shapes.len();
    let markup = match shapes {
        0 => "Nothing drawn yet".to_string(),
        1 => "1 shape".to_string(),
        n => format!("{n} shapes"),
    };
    container(
        column![
            section(look, "Tool", column![look.body(snip.tool.label()).font(crate::style::semibold()), look.caption(snip.tool.hint())].spacing(3)),
            section(look, "Colour", colors),
            section(look, "Width", width),
            section(look, "Markup", look.caption(markup)),
        ]
        .spacing(24),
    )
    .padding(18)
    .width(224)
    .height(Length::Fill)
    .style(flat(look))
    .into()
}

/// The editor in a window of its own: header, tools, the picture at a chosen zoom, properties, status.
fn window<'a>(app: &'a App, snip: &'a Snip) -> Element<'a, Message> {
    const STATUS_H: f32 = 34.0;
    let look = &app.look;
    let name = Snip::WINDOW;
    let Some(handle) = snip.handles.get(name) else { return space().into() };
    let (w, h) = snip.outputs.first().map_or((800.0, 600.0), |(_, s)| *s);
    let frame = snip.frames.get(name).cloned();
    let s = |m: Msg| Some(Message::Snip(m));

    let mut bar = row![
            column![look.heading("Edit screenshot"), look.caption(format!("{} × {} px", w.round(), h.round()))].spacing(2),
            space().width(Length::Fill),
            icon_button(look, "undo", "Undo (Ctrl+Z)", false, snip.can_undo().then(|| Message::Snip(Msg::Undo))),
            icon_button(look, "redo", "Redo (Ctrl+Shift+Z)", false, snip.can_redo().then(|| Message::Snip(Msg::Redo))),
            separator(look),
            icon_button(look, "scan-text", "Copy the text in the picture", false, s(Msg::ReadText)),
            icon_button(look, "qr", "Read a QR code", false, s(Msg::ReadQr)),
            separator(look),
            icon_button(look, "download", "Save (Ctrl+S)", false, s(Msg::Save)),
            copy_button(look),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
    // On KDE the window buttons are Halvex's own (minimize, maximize, close); on niri just a close button.
    if look.titlebar {
        bar = bar.push(separator(look)).push(crate::views::widgets::window_buttons(look, Message::SnipClose));
    } else {
        bar = bar.push(icon_button(look, "close", "Close (Esc)", false, Some(Message::SnipClose)));
    }
    let header = container(bar)
    .padding([10, 16])
    .width(Length::Fill)
    .style(flat(look));

    let handle = handle.clone();
    let area = iced::widget::responsive(move |size| {
        let avail = (f64::from((size.width - 48.0).max(120.0)), f64::from((size.height - STATUS_H - 48.0).max(120.0)));
        let fit = (avail.0 / w).min(avail.1 / h).min(1.0) as f32;
        let zoom = snip.zoom.unwrap_or(fit).clamp(0.1, 8.0);
        snip.shown_zoom.set(zoom);
        let (aw, ah) = ((w as f32 * zoom).round(), (h as f32 * zoom).round());
        let mut layers: Vec<Element<'a, Message>> = vec![
            image(handle.clone()).width(Length::Fill).height(Length::Fill).content_fit(iced::ContentFit::Fill).into(),
            canvas::Canvas::new(Editor { output: name, snip, look, frame: frame.clone(), zoom })
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        ];
        layers.extend(text_layer(snip, zoom));
        let border = look.border;
        let art = container(stack(layers).width(Length::Fixed(aw)).height(Length::Fixed(ah))).style(move |_| container::Style {
            border: Border { color: border, width: 1.0, radius: 0.0.into() },
            shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.28), offset: iced::Vector::new(0.0, 6.0), blur_radius: 22.0 },
            ..container::Style::default()
        });
        let stage: Element<'a, Message> = if f64::from(aw) <= avail.0 + 1.0 && f64::from(ah) <= avail.1 + 1.0 {
            container(art).center(Length::Fill).into()
        } else {
            iced::widget::scrollable(container(art).padding(24))
                .direction(iced::widget::scrollable::Direction::Both { vertical: Default::default(), horizontal: Default::default() })
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        };
        let bg = look.bg;
        let stage = container(stage).width(Length::Fill).height(Length::Fill).style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            ..container::Style::default()
        });
        let message = match (snip.busy, &snip.note) {
            (Some(busy), _) => busy.to_string(),
            (None, Some(note)) => note.clone(),
            _ => "Draw on the picture · Ctrl+Z undo · Ctrl+S save · Enter copy".to_string(),
        };
        let status = container(
            row![
                look.caption(message),
                space().width(Length::Fill),
                small_button(look, "−", Msg::ZoomOut),
                small_button(look, "Fit", Msg::ZoomFit),
                small_button(look, "100%", Msg::ZoomActual),
                small_button(look, "+", Msg::ZoomIn),
                container(look.caption(format!("{}%", (zoom * 100.0).round()))).width(46).align_x(iced::alignment::Horizontal::Right),
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        )
        .padding([0, 14])
        .height(STATUS_H)
        .center_y(STATUS_H)
        .width(Length::Fill)
        .style(flat(look));
        column![stage, line(look, false), status].into()
    });

    let middle = row![rail(snip, look), line(look, true), area, line(look, true), inspector(snip, look)].height(Length::Fill);
    if look.titlebar {
        // The header is the title bar here: drag it to move the window, double-click to maximize.
        let page = column![crate::views::widgets::draggable(header), line(look, false), middle];
        return crate::views::widgets::resize_edges(container(page).width(Length::Fill).height(Length::Fill).style(look.window()));
    }
    column![header, line(look, false), middle].into()
}

pub fn editor<'a>(app: &'a App, output: &'a str) -> Element<'a, Message> {
    let look = &app.look;
    let Some(snip) = app.snip.as_ref() else { return space().into() };
    if snip.windowed {
        return window(app, snip);
    }
    let Some(handle) = snip.handles.get(output) else {
        return container(text("Capturing…").size(16))
            .center(Length::Fill)
            .style(|_| container::Style { background: Some(Background::Color(Color::from_rgb(0.05, 0.05, 0.06))), ..container::Style::default() })
            .into();
    };
    let screen = snip.outputs.iter().find(|(n, _)| n == output).map_or((1920.0, 1080.0), |(_, s)| *s);
    let frame = snip.frames.get(output).cloned();
    let mut layers: Vec<Element<'a, Message>> = vec![
        image(handle.clone()).width(Length::Fill).height(Length::Fill).content_fit(iced::ContentFit::Fill).into(),
        canvas::Canvas::new(Editor { output, snip, look, frame, zoom: 1.0 }).width(Length::Fill).height(Length::Fill).into(),
    ];
    let active = snip.active.as_deref() == Some(output);
    if let (true, Some(sel)) = (active, snip.sel) {
        layers.extend(text_layer(snip, 1.0));
        let (x, y) = bar_origin(snip, sel, screen);
        layers.push(
            container(column![toolbar(snip, look)])
                .padding(Padding { top: y as f32, left: x as f32, right: 0.0, bottom: 0.0 })
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        );
    } else if snip.sel.is_none() && snip.active.is_none() && output == snip.outputs.first().map_or("", |(n, _)| n.as_str()) {
        let hint = container(text("Drag to select an area · Ctrl+A for the whole screen · Esc to cancel").size(14))
            .padding([10, 16])
            .style(look.panel());
        layers.push(container(hint).center_x(Length::Fill).padding(Padding { top: 36.0, ..Padding::ZERO }).into());
    }
    stack(layers).into()
}

#[cfg(test)]
#[allow(unused_must_use)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64) = (1920.0, 1080.0);

    #[test]
    fn toolbar_sits_below_when_there_is_room() {
        let (x, y) = toolbar_at(Rect { x: 100.0, y: 100.0, w: 400.0, h: 300.0 }, SCREEN);
        assert_eq!(y, 410.0);
        assert!(x >= 8.0 && x + TOOLBAR_W <= SCREEN.0);
    }

    #[test]
    fn toolbar_moves_above_at_the_bottom_edge() {
        let (_, y) = toolbar_at(Rect { x: 100.0, y: 700.0, w: 400.0, h: 380.0 }, SCREEN);
        assert_eq!(y, 700.0 - TOOLBAR_H - LABEL_GAP);
    }

    #[test]
    fn toolbar_goes_inside_for_a_full_screen_selection() {
        let (_, y) = toolbar_at(Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 }, SCREEN);
        assert!(y > 900.0 && y + TOOLBAR_H <= SCREEN.1);
    }

    #[test]
    fn the_toolbar_never_leaves_the_screen_wherever_the_selection_is() {
        for sx in [0.0, 400.0, 1000.0, 1700.0, 1900.0] {
            for sy in [0.0, 300.0, 700.0, 1000.0, 1075.0] {
                for (w, h) in [(20.0_f64, 20.0_f64), (400.0, 300.0), (1920.0, 1080.0)] {
                    let sel = Rect { x: sx, y: sy, w: w.min(1920.0 - sx), h: h.min(1080.0 - sy) };
                    let (x, y) = toolbar_at(sel, SCREEN);
                    assert!(x >= EDGE && x + TOOLBAR_W <= SCREEN.0, "x {x} for {sel:?}");
                    assert!(y >= EDGE && y + TOOLBAR_H <= SCREEN.1, "y {y} for {sel:?}");
                }
            }
        }
    }

    #[test]
    fn a_dragged_toolbar_is_kept_inside_the_screen() {
        assert_eq!(keep_on_screen((-50.0, -20.0), SCREEN), (EDGE, EDGE));
        let (x, y) = keep_on_screen((5000.0, 5000.0), SCREEN);
        assert_eq!((x, y), (SCREEN.0 - TOOLBAR_W - EDGE, SCREEN.1 - TOOLBAR_H - EDGE));
        assert_eq!(keep_on_screen((300.0, 200.0), SCREEN), (300.0, 200.0));
    }

    #[test]
    fn only_the_left_end_of_the_toolbar_is_the_handle() {
        let o = (100.0, 500.0);
        assert_eq!(on_bar(o, (110.0, 520.0)), (true, true));
        assert_eq!(on_bar(o, (100.0 + GRIP_W + 5.0, 520.0)), (true, false));
        assert_eq!(on_bar(o, (99.0, 520.0)), (false, false));
        assert_eq!(on_bar(o, (110.0, 500.0 + TOOLBAR_H + 1.0)), (false, false));
    }

    #[test]
    fn dragging_the_handle_moves_the_toolbar_and_keeps_the_selection() {
        let mut rig = Rig::new();
        rig.snip.outputs = vec![("A".into(), (3000.0, 2000.0))];
        rig.with_selection(Tool::Pen);
        let before = rig.snip.sel;
        let (ox, oy) = bar_origin(&rig.snip, before.unwrap(), (3000.0, 2000.0));
        // Take hold 10 px in from the corner, then move; the corner keeps that distance from the pointer.
        assert_eq!(rig.press((ox + 10.0) as f32, (oy + 20.0) as f32), None);
        assert!(matches!(rig.state, Gesture::Bar { .. }));
        let m = rig.moved(600.0, 400.0);
        // The test canvas (1000 wide) is narrower than the bar, so across it the bar can only sit at the edge.
        let want = keep_on_screen((590.0, 380.0), (BOUNDS.width as f64, BOUNDS.height as f64));
        assert_eq!(want, (EDGE, 380.0));
        assert_eq!(m, Some(Msg::BarTo(want.0, want.1)));
        rig.apply(m);
        assert_eq!(rig.snip.bar, Some(want));
        assert_eq!(rig.release(600.0, 400.0), None);
        assert!(matches!(rig.state, Gesture::None));
        assert_eq!(rig.snip.sel, before);
        assert!(rig.snip.shapes.is_empty());
    }

    #[test]
    fn dragging_the_handle_past_the_edge_stops_at_the_edge() {
        let mut rig = Rig::new();
        rig.snip.outputs = vec![("A".into(), (3000.0, 2000.0))];
        rig.with_selection(Tool::Pen);
        let (ox, oy) = bar_origin(&rig.snip, rig.snip.sel.unwrap(), (3000.0, 2000.0));
        rig.press((ox + 10.0) as f32, (oy + 20.0) as f32);
        assert_eq!(rig.moved(0.0, 0.0), Some(Msg::BarTo(EDGE, EDGE)));
    }

    #[test]
    fn pressing_the_toolbar_between_its_buttons_does_not_start_a_selection() {
        let mut rig = Rig::new();
        rig.snip.outputs = vec![("A".into(), (3000.0, 2000.0))];
        rig.with_selection(Tool::Select);
        let (ox, oy) = bar_origin(&rig.snip, rig.snip.sel.unwrap(), (3000.0, 2000.0));
        assert_eq!(rig.press((ox + 300.0) as f32, (oy + 2.0) as f32), None);
        assert!(matches!(rig.state, Gesture::None));
    }

    #[test]
    fn toolbar_stays_on_screen_at_the_right_edge() {
        let (x, _) = toolbar_at(Rect { x: 1800.0, y: 10.0, w: 100.0, h: 100.0 }, SCREEN);
        assert!(x + TOOLBAR_W <= SCREEN.0);
    }

    // --- gestures, driven with synthetic events ---

    use crate::{snip::render::Frame as Pixels, style::Look};
    use iced::{mouse::{Button, Cursor, Event as MouseEvent}, widget::canvas::Program};
    use halvex_core::config::Settings;

    struct Rig {
        snip: Snip,
        look: Look,
        state: Gesture,
        zoom: f32,
    }

    const BOUNDS: Rectangle = Rectangle { x: 0.0, y: 0.0, width: 1000.0, height: 600.0 };

    impl Rig {
        fn new() -> Self {
            let settings = Settings::default();
            let (look, _) = Look::new(settings.theme, &settings.appearance, true);
            let mut snip = Snip::new(settings, &[]);
            snip.outputs = vec![("A".into(), (1000.0, 600.0))];
            snip.frames.insert("A".into(), Arc::new(Pixels { width: 1000, height: 600, rgba: Vec::new(), logical: (1000.0, 600.0) }));
            Self { snip, look, state: Gesture::None, zoom: 1.0 }
        }

        /// Sends an event with the cursor at `(x, y)` and returns the message it published.
        fn send(&mut self, event: MouseEvent, x: f32, y: f32) -> Option<Msg> {
            let editor = Editor { output: "A", snip: &self.snip, look: &self.look, frame: None, zoom: self.zoom };
            let action = editor.update(&mut self.state, &iced::Event::Mouse(event), BOUNDS, Cursor::Available(Point::new(x, y)))?;
            match action.into_inner().0? {
                Message::Snip(m) => Some(m),
                other => panic!("unexpected message {other:?}"),
            }
        }

        fn press(&mut self, x: f32, y: f32) -> Option<Msg> {
            self.send(MouseEvent::ButtonPressed(Button::Left), x, y)
        }
        fn moved(&mut self, x: f32, y: f32) -> Option<Msg> {
            self.send(MouseEvent::CursorMoved { position: Point::new(x, y) }, x, y)
        }
        fn release(&mut self, x: f32, y: f32) -> Option<Msg> {
            self.send(MouseEvent::ButtonReleased(Button::Left), x, y)
        }
        /// Applies a published message the way the app would.
        fn apply(&mut self, m: Option<Msg>) {
            if let Some(m) = m {
                let _ = self.snip.update(m);
            }
        }
        fn with_selection(&mut self, tool: Tool) {
            self.snip.active = Some("A".into());
            self.snip.sel = Some(Rect { x: 100.0, y: 100.0, w: 400.0, h: 300.0 });
            self.snip.tool = tool;
        }
    }

    #[test]
    fn dragging_selects_a_normalised_area() {
        let mut rig = Rig::new();
        assert_eq!(rig.press(300.0, 250.0), None);
        let m = rig.moved(120.0, 90.0);
        assert_eq!(m, Some(Msg::Select("A".into(), Some(Rect { x: 120.0, y: 90.0, w: 180.0, h: 160.0 }))));
    }

    #[test]
    fn a_plain_click_leaves_no_selection() {
        let mut rig = Rig::new();
        rig.press(300.0, 250.0);
        let m = rig.moved(302.0, 251.0);
        rig.apply(m);
        assert_eq!(rig.release(302.0, 251.0), Some(Msg::Select("A".into(), None)));
    }

    #[test]
    fn a_drawing_tool_draws_inside_the_selection() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Rect);
        assert_eq!(rig.press(150.0, 150.0), None);
        assert_eq!(rig.moved(300.0, 260.0), None);
        let Some(Msg::Commit(shape)) = rig.release(300.0, 260.0) else { panic!("no shape was committed") };
        assert_eq!(shape.kind, Kind::Rect(Rect { x: 150.0, y: 150.0, w: 150.0, h: 110.0 }));
        assert_eq!(shape.color, COLORS[0]);
    }

    #[test]
    fn the_pen_keeps_the_path() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Pen);
        rig.press(150.0, 150.0);
        for (x, y) in [(160.0, 155.0), (180.0, 170.0), (200.0, 160.0)] {
            rig.moved(x, y);
        }
        let Some(Msg::Commit(shape)) = rig.release(200.0, 160.0) else { panic!("no stroke") };
        let Kind::Pen(points) = shape.kind else { panic!("not a pen stroke") };
        assert_eq!(points.first(), Some(&(150.0, 150.0)));
        assert_eq!(points.last(), Some(&(200.0, 160.0)));
        assert!(points.len() >= 4);
    }

    #[test]
    fn zoomed_in_pointer_positions_are_picture_positions() {
        // At 2x, a click at screen (300, 240) is picture pixel (150, 120), and a stroke is stored in picture pixels.
        let mut rig = Rig::new();
        rig.with_selection(Tool::Arrow);
        rig.zoom = 2.0;
        rig.snip.sel = Some(Rect { x: 0.0, y: 0.0, w: 500.0, h: 300.0 });
        rig.press(300.0, 240.0);
        rig.moved(500.0, 340.0);
        let Some(Msg::Commit(shape)) = rig.release(500.0, 340.0) else { panic!("no arrow") };
        assert_eq!(shape.kind, Kind::Arrow((150.0, 120.0), (250.0, 170.0)));
        rig.with_selection(Tool::Text);
        rig.snip.sel = Some(Rect { x: 0.0, y: 0.0, w: 500.0, h: 300.0 });
        assert_eq!(rig.press(222.0, 334.0), Some(Msg::TextAt((111.0, 167.0))));
    }

    #[test]
    fn the_text_tool_asks_for_a_text_box_where_you_click() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Text);
        assert_eq!(rig.press(222.0, 333.0), Some(Msg::TextAt((222.0, 333.0))));
    }

    #[test]
    fn a_tiny_arrow_is_not_committed() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Arrow);
        rig.press(150.0, 150.0);
        rig.moved(152.0, 151.0);
        assert_eq!(rig.release(152.0, 151.0), None);
    }

    #[test]
    fn pressing_outside_with_a_drawing_tool_starts_a_new_selection() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Rect);
        rig.press(700.0, 500.0);
        let m = rig.moved(800.0, 560.0);
        assert_eq!(m, Some(Msg::Select("A".into(), Some(Rect { x: 700.0, y: 500.0, w: 100.0, h: 60.0 }))));
    }

    #[test]
    fn the_adjust_tool_resizes_by_the_edges_and_moves_by_the_inside() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Select);
        // The right edge at x = 500.
        rig.press(500.0, 250.0);
        let m = rig.moved(560.0, 250.0);
        assert_eq!(m, Some(Msg::Select("A".into(), Some(Rect { x: 100.0, y: 100.0, w: 460.0, h: 300.0 }))));
        rig.release(560.0, 250.0);
        // Inside moves the whole area.
        let mut rig = Rig::new();
        rig.with_selection(Tool::Select);
        rig.press(300.0, 250.0);
        let m = rig.moved(320.0, 270.0);
        assert_eq!(m, Some(Msg::Select("A".into(), Some(Rect { x: 120.0, y: 120.0, w: 400.0, h: 300.0 }))));
    }

    #[test]
    fn nothing_reacts_while_busy() {
        let mut rig = Rig::new();
        rig.with_selection(Tool::Rect);
        rig.snip.busy = Some("Saving…");
        assert_eq!(rig.press(150.0, 150.0), None);
        assert!(matches!(rig.state, Gesture::None));
    }
}
