//! Annotation shapes and their geometry.
//!
//! Both the on-screen canvas and the exported PNG draw from the same list of primitives
//! (`prims`), so what you see while editing is what ends up in the file.
//! All coordinates are logical pixels of the monitor the shape was drawn on.

use crate::region::Rect;

pub type Pt = (f64, f64);

/// Edge length of one mosaic block, in logical pixels.
pub const MOSAIC_CELL: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Adjust the selected area.
    Select,
    Pen,
    Arrow,
    Rect,
    Ellipse,
    Highlight,
    Text,
    Blur,
}

impl Tool {
    pub const ALL: [Tool; 8] = [
        Tool::Select,
        Tool::Pen,
        Tool::Arrow,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Highlight,
        Tool::Text,
        Tool::Blur,
    ];

    /// One line on what dragging does, shown beside the tools in the editor window.
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Drag to choose the area",
            Tool::Pen => "Drag to draw freehand",
            Tool::Arrow => "Drag from the tail to the point",
            Tool::Rect => "Drag to outline a box",
            Tool::Ellipse => "Drag to outline an ellipse",
            Tool::Highlight => "Drag over text to highlight it",
            Tool::Text => "Click where the text goes, type, press Enter",
            Tool::Blur => "Drag over anything private to pixelate it",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Adjust area",
            Tool::Pen => "Pen",
            Tool::Arrow => "Arrow",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Highlight => "Highlight",
            Tool::Text => "Text",
            Tool::Blur => "Hide with mosaic",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Select => "cursor",
            Tool::Pen => "pencil",
            Tool::Arrow => "arrow",
            Tool::Rect => "square",
            Tool::Ellipse => "circle",
            Tool::Highlight => "highlighter",
            Tool::Text => "type",
            Tool::Blur => "blur",
        }
    }
}

pub type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Pen(Vec<Pt>),
    Arrow(Pt, Pt),
    Rect(Rect),
    Ellipse(Rect),
    Highlight(Rect),
    Blur(Rect),
    Text { at: Pt, text: String },
}

impl Shape {
    /// The same shape moved by (`dx`, `dy`) logical pixels.
    pub fn shifted(&self, dx: f64, dy: f64) -> Shape {
        let p = |(x, y): Pt| (x + dx, y + dy);
        let r = |r: Rect| Rect { x: r.x + dx, y: r.y + dy, ..r };
        let kind = match &self.kind {
            Kind::Pen(points) => Kind::Pen(points.iter().copied().map(p).collect()),
            Kind::Arrow(a, b) => Kind::Arrow(p(*a), p(*b)),
            Kind::Rect(a) => Kind::Rect(r(*a)),
            Kind::Ellipse(a) => Kind::Ellipse(r(*a)),
            Kind::Highlight(a) => Kind::Highlight(r(*a)),
            Kind::Blur(a) => Kind::Blur(r(*a)),
            Kind::Text { at, text } => Kind::Text { at: p(*at), text: text.clone() },
        };
        Shape { kind, ..self.clone() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub color: Rgb,
    /// Stroke width in logical pixels; text size and arrow head scale from it.
    pub width: f64,
}

/// A drawing instruction that does not depend on the renderer.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Line { points: Vec<Pt>, closed: bool, width: f64, color: [u8; 4] },
    Fill { rect: Rect, color: [u8; 4] },
    Mosaic { rect: Rect },
    Text { at: Pt, text: String, size: f64, color: [u8; 4] },
}

pub fn text_size(width: f64) -> f64 {
    12.0 + width * 4.0
}

/// The rectangle spanned by two points.
pub fn rect_between(a: Pt, b: Pt) -> Rect {
    Rect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
}

fn rect_points(r: Rect) -> Vec<Pt> {
    vec![(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)]
}

fn ellipse_points(r: Rect) -> Vec<Pt> {
    const STEPS: usize = 72;
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    (0..STEPS)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / STEPS as f64;
            (cx + r.w / 2.0 * a.cos(), cy + r.h / 2.0 * a.sin())
        })
        .collect()
}

fn arrow_prims(from: Pt, to: Pt, width: f64, color: [u8; 4]) -> Vec<Prim> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return Vec::new();
    }
    let head = (width * 4.0).max(14.0).min(len);
    let angle = dy.atan2(dx);
    let wing = |side: f64| {
        let a = angle + std::f64::consts::PI + side * 0.5;
        (to.0 + head * a.cos(), to.1 + head * a.sin())
    };
    vec![
        Prim::Line { points: vec![from, to], closed: false, width, color },
        Prim::Line { points: vec![wing(1.0), to, wing(-1.0)], closed: false, width, color },
    ]
}

pub fn prims(shape: &Shape) -> Vec<Prim> {
    let [r, g, b] = shape.color;
    let solid = [r, g, b, 255];
    let w = shape.width;
    match &shape.kind {
        Kind::Pen(points) => {
            let mut points = points.clone();
            if points.len() == 1 {
                // A click is a dot.
                let p = points[0];
                points.push((p.0 + 0.1, p.1));
            }
            vec![Prim::Line { points, closed: false, width: w, color: solid }]
        }
        Kind::Arrow(from, to) => arrow_prims(*from, *to, w, solid),
        Kind::Rect(rect) => vec![Prim::Line { points: rect_points(*rect), closed: true, width: w, color: solid }],
        Kind::Ellipse(rect) => vec![Prim::Line { points: ellipse_points(*rect), closed: true, width: w, color: solid }],
        Kind::Highlight(rect) => vec![Prim::Fill { rect: *rect, color: [r, g, b, 100] }],
        Kind::Blur(rect) => vec![Prim::Mosaic { rect: *rect }],
        Kind::Text { at, text } => {
            if text.trim().is_empty() {
                Vec::new()
            } else {
                vec![Prim::Text { at: *at, text: text.clone(), size: text_size(w), color: solid }]
            }
        }
    }
}

/// Smooths a freehand stroke a little by dropping points closer than `min` apart.
pub fn thin(points: &mut Vec<Pt>, next: Pt, min: f64) {
    if points.last().is_none_or(|l| (l.0 - next.0).hypot(l.1 - next.1) >= min) {
        points.push(next);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shifting_moves_every_kind_of_shape() {
        let shapes = [
            Kind::Pen(vec![(1.0, 2.0), (3.0, 4.0)]),
            Kind::Arrow((1.0, 2.0), (3.0, 4.0)),
            Kind::Rect(Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 }),
            Kind::Text { at: (1.0, 2.0), text: "hi".into() },
        ];
        for kind in shapes {
            let shape = Shape { kind, color: [1, 2, 3], width: 3.0 };
            let there = shape.shifted(-10.0, 5.0);
            assert_ne!(there, shape);
            assert_eq!(there.shifted(10.0, -5.0), shape);
        }
    }

    use super::*;

    fn shape(kind: Kind) -> Shape {
        Shape { kind, color: [255, 0, 0], width: 4.0 }
    }

    #[test]
    fn rectangles_are_normalised() {
        let r = rect_between((50.0, 80.0), (10.0, 20.0));
        assert_eq!(r, Rect { x: 10.0, y: 20.0, w: 40.0, h: 60.0 });
    }

    #[test]
    fn arrow_has_a_shaft_and_a_head() {
        let p = prims(&shape(Kind::Arrow((0.0, 0.0), (100.0, 0.0))));
        assert_eq!(p.len(), 2);
        let Prim::Line { points, .. } = &p[1] else { panic!("head is a line") };
        // The wings sit behind the tip, on both sides.
        assert!(points[0].0 < 100.0 && points[2].0 < 100.0);
        assert!(points[0].1 * points[2].1 < 0.0);
    }

    #[test]
    fn zero_length_arrow_draws_nothing() {
        assert!(prims(&shape(Kind::Arrow((5.0, 5.0), (5.2, 5.0)))).is_empty());
    }

    #[test]
    fn a_pen_click_is_a_dot() {
        let p = prims(&shape(Kind::Pen(vec![(3.0, 3.0)])));
        let Prim::Line { points, .. } = &p[0] else { panic!() };
        assert_eq!(points.len(), 2);
    }

    #[test]
    fn highlight_is_translucent_and_blank_text_is_dropped() {
        let p = prims(&shape(Kind::Highlight(Rect { x: 0.0, y: 0.0, w: 5.0, h: 5.0 })));
        assert!(matches!(&p[0], Prim::Fill { color, .. } if color[3] < 255));
        assert!(prims(&shape(Kind::Text { at: (0.0, 0.0), text: "  ".into() })).is_empty());
    }

    #[test]
    fn thinning_skips_near_points() {
        let mut v = vec![(0.0, 0.0)];
        thin(&mut v, (0.5, 0.0), 2.0);
        thin(&mut v, (3.0, 0.0), 2.0);
        assert_eq!(v.len(), 2);
    }
}
