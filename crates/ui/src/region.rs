//! Full-screen region selection: one dimmed layer surface per monitor, drawn on a canvas.

use crate::{app::Message, style::Look};
use iced::{
    mouse,
    widget::canvas::{self, Frame, Geometry, Path, Stroke, Text},
    Color, Point, Rectangle, Renderer, Size, Theme,
};

const MIN_SIZE: f64 = 24.0;
const GRAB: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    New,
    Move,
    Edges { left: bool, right: bool, top: bool, bottom: bool },
}

impl Rect {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// What a press at `(px, py)` would grab.
pub fn hit(rect: Option<Rect>, px: f64, py: f64) -> Grab {
    let Some(r) = rect else {
        return Grab::New;
    };
    let near = |a: f64, b: f64| (a - b).abs() <= GRAB;
    let within_x = px >= r.x - GRAB && px <= r.x + r.w + GRAB;
    let within_y = py >= r.y - GRAB && py <= r.y + r.h + GRAB;
    let left = near(px, r.x) && within_y;
    let right = near(px, r.x + r.w) && within_y;
    let top = near(py, r.y) && within_x;
    let bottom = near(py, r.y + r.h) && within_x;
    if left || right || top || bottom {
        Grab::Edges { left, right, top, bottom }
    } else if r.contains(px, py) {
        Grab::Move
    } else {
        Grab::New
    }
}

/// The pointer shape that tells what a press here would do: draw a new area, move it, or drag an
/// edge or a corner. `dragging` shows the closed hand while an area is being moved.
pub fn interaction(grab: Grab, dragging: bool) -> mouse::Interaction {
    use mouse::Interaction as I;
    match grab {
        Grab::New => I::Crosshair,
        Grab::Move if dragging => I::Grabbing,
        Grab::Move => I::Grab,
        Grab::Edges { left, right, top, bottom } => match (left, right, top, bottom) {
            // Top-left and bottom-right lean one way, top-right and bottom-left the other.
            (true, _, true, _) | (_, true, _, true) => I::ResizingDiagonallyDown,
            (true, _, _, true) | (_, true, true, _) => I::ResizingDiagonallyUp,
            (true, ..) | (_, true, ..) => I::ResizingHorizontally,
            _ => I::ResizingVertically,
        },
    }
}

/// The rectangle after dragging from `start` (pressed at `from`) to `to`,
/// kept inside `bounds` (width, height).
pub fn drag(grab: Grab, start: Option<Rect>, from: (f64, f64), to: (f64, f64), bounds: (f64, f64)) -> Rect {
    let (bw, bh) = bounds;
    let clamp = |v: f64, max: f64| v.clamp(0.0, max);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    match (grab, start) {
        (Grab::Move, Some(r)) => Rect {
            x: (r.x + dx).clamp(0.0, (bw - r.w).max(0.0)),
            y: (r.y + dy).clamp(0.0, (bh - r.h).max(0.0)),
            ..r
        },
        (Grab::Edges { left, right, top, bottom }, Some(r)) => {
            let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
            if left {
                x0 = clamp(x0 + dx, x1 - MIN_SIZE);
            }
            if right {
                x1 = clamp(x1 + dx, bw).max(x0 + MIN_SIZE).min(bw);
            }
            if top {
                y0 = clamp(y0 + dy, y1 - MIN_SIZE);
            }
            if bottom {
                y1 = clamp(y1 + dy, bh).max(y0 + MIN_SIZE).min(bh);
            }
            Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        }
        _ => {
            let (ax, ay) = (clamp(from.0, bw), clamp(from.1, bh));
            let (bx, by) = (clamp(to.0, bw), clamp(to.1, bh));
            Rect {
                x: ax.min(bx),
                y: ay.min(by),
                w: (ax - bx).abs(),
                h: (ay - by).abs(),
            }
        }
    }
}

/// The canvas for one monitor. `selected` is the current selection if it is on this monitor.
pub struct Selector {
    pub output: String,
    pub selected: Option<Rect>,
    pub look: Look,
}

/// A drag in progress: what was grabbed, the rectangle at the start and where the press was.
#[derive(Default)]
pub struct Drag(Option<(Grab, Option<Rect>, (f64, f64))>);

impl canvas::Program<Message> for Selector {
    type State = Drag;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        let at = cursor.position_in(bounds).map(|p| (f64::from(p.x), f64::from(p.y)));
        let size = (f64::from(bounds.width), f64::from(bounds.height));
        match event {
            iced::Event::Mouse(Mouse::ButtonPressed(Button::Left)) => {
                let (x, y) = at?;
                state.0 = Some((hit(self.selected, x, y), self.selected, (x, y)));
                Some(canvas::Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(Mouse::CursorMoved { .. }) => {
                let (grab, start, from) = state.0?;
                // Dragging past the edge keeps following the pointer, clamped to the monitor.
                let to = match at {
                    Some(p) => p,
                    None => {
                        let p = cursor.position()?;
                        (f64::from(p.x - bounds.x).clamp(0.0, size.0), f64::from(p.y - bounds.y).clamp(0.0, size.1))
                    }
                };
                let rect = drag(grab, start, from, to, size);
                Some(canvas::Action::publish(Message::RegionRect(self.output.clone(), Some(rect))).and_capture())
            }
            iced::Event::Mouse(Mouse::ButtonReleased(Button::Left)) => {
                state.0.take()?;
                // A click without a drag leaves nothing selected.
                let tiny = self.selected.is_some_and(|r| r.w < 8.0 || r.h < 8.0);
                tiny.then(|| canvas::Action::publish(Message::RegionRect(self.output.clone(), None)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, _state: &Self::State, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let dim = Color::from_rgba(0.04, 0.04, 0.06, 0.62);
        let (w, h) = (bounds.width, bounds.height);
        let Some(r) = self.selected else {
            frame.fill_rectangle(Point::ORIGIN, Size::new(w, h), dim);
            return vec![frame.into_geometry()];
        };
        let (x, y, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        // Dim everything around the selection.
        frame.fill_rectangle(Point::ORIGIN, Size::new(w, y.max(0.0)), dim);
        frame.fill_rectangle(Point::new(0.0, y + rh), Size::new(w, (h - y - rh).max(0.0)), dim);
        frame.fill_rectangle(Point::new(0.0, y), Size::new(x.max(0.0), rh), dim);
        frame.fill_rectangle(Point::new(x + rw, y), Size::new((w - x - rw).max(0.0), rh), dim);
        frame.stroke_rectangle(Point::new(x, y), Size::new(rw, rh), Stroke::default().with_width(2.0).with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.95)));
        let handle = 5.0;
        let accent = self.look.accent;
        for (hx, hy) in [
            (x, y), (x + rw / 2.0, y), (x + rw, y),
            (x, y + rh / 2.0), (x + rw, y + rh / 2.0),
            (x, y + rh), (x + rw / 2.0, y + rh), (x + rw, y + rh),
        ] {
            let square = Path::rectangle(Point::new(hx - handle, hy - handle), Size::new(handle * 2.0, handle * 2.0));
            frame.fill(&square, Color::WHITE);
            frame.stroke(&square, Stroke::default().with_width(1.5).with_color(accent));
        }
        // The size, above the rectangle or inside it at the top of the screen.
        let label = format!("{} × {}", r.w.round() as u32, r.h.round() as u32);
        let (pw, ph) = (label.len() as f32 * 8.5 + 20.0, 28.0);
        let px = x.min(w - pw - 4.0).max(4.0);
        let py = if y > ph + 10.0 { y - ph - 8.0 } else { y + 8.0 };
        frame.fill(&Path::rounded_rectangle(Point::new(px, py), Size::new(pw, ph), 8.0.into()), Color::from_rgba(0.09, 0.09, 0.11, 0.92));
        frame.fill_text(Text {
            content: label,
            position: Point::new(px + 10.0, py + 6.0),
            color: Color::WHITE,
            size: 14.0.into(),
            ..Text::default()
        });
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &Self::State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        // While dragging, the shape of what was grabbed stays, wherever the pointer goes.
        if let Some((grab, ..)) = state.0 {
            return interaction(grab, true);
        }
        match cursor.position_in(bounds) {
            Some(p) => interaction(hit(self.selected, f64::from(p.x), f64::from(p.y)), false),
            None => mouse::Interaction::Crosshair,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_pointer_shows_what_a_press_would_do() {
        use mouse::Interaction as I;
        let r = Some(Rect { x: 100.0, y: 100.0, w: 200.0, h: 100.0 });
        let at = |x, y| interaction(hit(r, x, y), false);
        assert_eq!(at(10.0, 10.0), I::Crosshair);
        assert_eq!(at(200.0, 150.0), I::Grab);
        assert_eq!(at(100.0, 150.0), I::ResizingHorizontally);
        assert_eq!(at(300.0, 150.0), I::ResizingHorizontally);
        assert_eq!(at(200.0, 100.0), I::ResizingVertically);
        assert_eq!(at(200.0, 200.0), I::ResizingVertically);
        assert_eq!(at(100.0, 100.0), I::ResizingDiagonallyDown);
        assert_eq!(at(300.0, 200.0), I::ResizingDiagonallyDown);
        assert_eq!(at(300.0, 100.0), I::ResizingDiagonallyUp);
        assert_eq!(at(100.0, 200.0), I::ResizingDiagonallyUp);
        assert_eq!(interaction(Grab::Move, true), I::Grabbing);
    }

    use super::*;

    const BOUNDS: (f64, f64) = (1000.0, 600.0);
    const R: Rect = Rect { x: 100.0, y: 100.0, w: 200.0, h: 150.0 };

    #[test]
    fn new_selection_is_normalised_and_clamped() {
        let r = drag(Grab::New, None, (500.0, 400.0), (300.0, 1000.0), BOUNDS);
        assert_eq!(r, Rect { x: 300.0, y: 400.0, w: 200.0, h: 200.0 });
    }

    #[test]
    fn hit_testing() {
        assert_eq!(hit(None, 5.0, 5.0), Grab::New);
        assert_eq!(hit(Some(R), 200.0, 170.0), Grab::Move);
        assert_eq!(hit(Some(R), 500.0, 500.0), Grab::New);
        assert_eq!(
            hit(Some(R), 101.0, 250.0),
            Grab::Edges { left: true, right: false, top: false, bottom: true }
        );
    }

    #[test]
    fn moving_stays_on_screen() {
        let r = drag(Grab::Move, Some(R), (150.0, 150.0), (2000.0, -500.0), BOUNDS);
        assert_eq!(r, Rect { x: 800.0, y: 0.0, w: 200.0, h: 150.0 });
    }

    #[test]
    fn resizing_keeps_a_minimum() {
        let edges = Grab::Edges { left: false, right: true, top: false, bottom: false };
        let r = drag(edges, Some(R), (300.0, 150.0), (0.0, 150.0), BOUNDS);
        assert_eq!((r.x, r.w), (100.0, MIN_SIZE));
        let corner = Grab::Edges { left: true, right: false, top: true, bottom: false };
        let r = drag(corner, Some(R), (100.0, 100.0), (50.0, 60.0), BOUNDS);
        assert_eq!(r, Rect { x: 50.0, y: 60.0, w: 250.0, h: 190.0 });
    }
}

