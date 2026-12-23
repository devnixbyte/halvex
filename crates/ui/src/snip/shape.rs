//! Annotation shapes and their geometry.
//!
//! Both the on-screen canvas and the exported PNG draw from the same list of primitives
//! (`prims`), so what you see while editing is what ends up in the file.
//! All coordinates are logical pixels of the monitor the shape was drawn on.

use crate::region::Rect;

pub type Pt = (f64, f64);

/// Edge length of one mosaic block, in logical pixels.
pub const MOSAIC_CELL: f64 = 10.0;

/// How strongly "Hide with blur" blurs, in logical pixels.
pub const BLUR_SIGMA: f64 = 9.0;

/// Tools that sit together in the toolbar: one button shows the one used last, and a second press opens the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Area,
    Pick,
    Pens,
    Lines,
    Shapes,
    Numbers,
    Texts,
    Hide,
    Stickers,
}

impl Group {
    pub const ALL: [Group; 9] =
        [Group::Area, Group::Pick, Group::Pens, Group::Lines, Group::Shapes, Group::Numbers, Group::Texts, Group::Hide, Group::Stickers];

    pub fn tools(self) -> &'static [Tool] {
        match self {
            Group::Area => &[Tool::Select],
            Group::Pick => &[Tool::Pick],
            Group::Pens => &[Tool::Pen, Tool::MarkerPen],
            Group::Lines => &[Tool::Line, Tool::Arrow, Tool::DoubleArrow],
            Group::Shapes => &[Tool::Rect, Tool::Ellipse, Tool::Highlight, Tool::MarkerEllipse],
            Group::Numbers => &[Tool::Number, Tool::NumberPointer, Tool::NumberArrow],
            Group::Texts => &[Tool::Text, Tool::TextPointer, Tool::TextArrow],
            Group::Hide => &[Tool::Blur, Tool::GaussBlur],
            Group::Stickers => &[Tool::Check, Tool::Cross, Tool::Warning, Tool::Question, Tool::Star],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Adjust the selected area.
    Select,
    /// Select, move, duplicate and delete markup already drawn.
    Pick,
    Pen,
    MarkerPen,
    Line,
    Arrow,
    DoubleArrow,
    Rect,
    Ellipse,
    Highlight,
    MarkerEllipse,
    Number,
    NumberPointer,
    NumberArrow,
    Text,
    TextPointer,
    TextArrow,
    /// Hide with a mosaic.
    Blur,
    /// Hide with a smooth blur.
    GaussBlur,
    Check,
    Cross,
    Warning,
    Question,
    Star,
}

/// What a press and drag with a tool does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Adjusts the area or picks markup; handled apart from drawing.
    None,
    /// Follows the pointer.
    Freehand,
    /// From one point to another.
    TwoPoints,
    /// The box between two corners.
    Box,
    /// A single click places it.
    Click,
    /// Text is typed first at the press, and the drag points the callout at something.
    Callout,
}

impl Tool {
    pub const ALL: [Tool; 24] = [
        Tool::Select,
        Tool::Pick,
        Tool::Pen,
        Tool::MarkerPen,
        Tool::Line,
        Tool::Arrow,
        Tool::DoubleArrow,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Highlight,
        Tool::MarkerEllipse,
        Tool::Number,
        Tool::NumberPointer,
        Tool::NumberArrow,
        Tool::Text,
        Tool::TextPointer,
        Tool::TextArrow,
        Tool::Blur,
        Tool::GaussBlur,
        Tool::Check,
        Tool::Cross,
        Tool::Warning,
        Tool::Question,
        Tool::Star,
    ];

    pub fn group(self) -> Group {
        Group::ALL.into_iter().find(|g| g.tools().contains(&self)).unwrap_or(Group::Area)
    }

    pub fn gesture(self) -> Gesture {
        match self {
            Tool::Select | Tool::Pick => Gesture::None,
            Tool::Pen | Tool::MarkerPen => Gesture::Freehand,
            Tool::Line | Tool::Arrow | Tool::DoubleArrow | Tool::NumberPointer | Tool::NumberArrow => Gesture::TwoPoints,
            Tool::Rect | Tool::Ellipse | Tool::Highlight | Tool::MarkerEllipse | Tool::Blur | Tool::GaussBlur => Gesture::Box,
            Tool::Number | Tool::Text | Tool::Check | Tool::Cross | Tool::Warning | Tool::Question | Tool::Star => Gesture::Click,
            Tool::TextPointer | Tool::TextArrow => Gesture::Callout,
        }
    }

    /// The key that chooses the tool in the editor window.
    pub fn key(self) -> Option<char> {
        Some(match self {
            Tool::Pick => 'v',
            Tool::Pen => 'p',
            Tool::MarkerPen => 'm',
            Tool::Line => 'l',
            Tool::Arrow => 'a',
            Tool::Rect => 'r',
            Tool::Ellipse => 'e',
            Tool::Highlight => 'h',
            Tool::Number => 'n',
            Tool::Text => 't',
            Tool::Blur => 'b',
            _ => return None,
        })
    }

    /// One line on what dragging does, shown beside the tools in the editor window.
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Drag to choose the area",
            Tool::Pick => "Click markup to select it, drag to move it, Delete removes it, Ctrl+D copies it",
            Tool::Pen => "Drag to draw freehand",
            Tool::MarkerPen => "Drag to mark over text with a wide, see-through pen",
            Tool::Line => "Drag from one end to the other",
            Tool::Arrow => "Drag from the tail to the point",
            Tool::DoubleArrow => "Drag between the two points",
            Tool::Rect => "Drag to outline a box",
            Tool::Ellipse => "Drag to outline an ellipse",
            Tool::Highlight => "Drag over text to highlight it",
            Tool::MarkerEllipse => "Drag to mark an oval, filled and see-through",
            Tool::Number => "Click to place the next number",
            Tool::NumberPointer => "Drag from what it points at to where the number goes",
            Tool::NumberArrow => "Drag from the number to what it points at",
            Tool::Text => "Click where the text goes, type, press Enter",
            Tool::TextPointer => "Drag from the text to what it points at, then type",
            Tool::TextArrow => "Drag from the text to what the arrow points at, then type",
            Tool::Blur => "Drag over anything private to pixelate it",
            Tool::GaussBlur => "Drag over anything private to blur it",
            Tool::Check | Tool::Cross | Tool::Warning | Tool::Question | Tool::Star => "Click to place it; its size follows the width",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Adjust area",
            Tool::Pick => "Select and move markup",
            Tool::Pen => "Pen",
            Tool::MarkerPen => "Marker pen",
            Tool::Line => "Line",
            Tool::Arrow => "Arrow",
            Tool::DoubleArrow => "Double arrow",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Highlight => "Highlight box",
            Tool::MarkerEllipse => "Highlight oval",
            Tool::Number => "Number",
            Tool::NumberPointer => "Number with pointer",
            Tool::NumberArrow => "Number with arrow",
            Tool::Text => "Text",
            Tool::TextPointer => "Text with pointer",
            Tool::TextArrow => "Text with arrow",
            Tool::Blur => "Hide with mosaic",
            Tool::GaussBlur => "Hide with blur",
            Tool::Check => "Check mark",
            Tool::Cross => "Cross",
            Tool::Warning => "Warning",
            Tool::Question => "Question mark",
            Tool::Star => "Star",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Select => "cursor",
            Tool::Pick => "move",
            Tool::Pen => "pencil",
            Tool::MarkerPen => "marker",
            Tool::Line => "line",
            Tool::Arrow => "arrow",
            Tool::DoubleArrow => "double-arrow",
            Tool::Rect => "square",
            Tool::Ellipse => "circle",
            Tool::Highlight => "highlighter",
            Tool::MarkerEllipse => "oval-fill",
            Tool::Number => "number",
            Tool::NumberPointer => "number-pointer",
            Tool::NumberArrow => "number-arrow",
            Tool::Text => "type",
            Tool::TextPointer => "text-pointer",
            Tool::TextArrow => "text-arrow",
            Tool::Blur => "blur",
            Tool::GaussBlur => "droplet",
            Tool::Check => "check",
            Tool::Cross => "close",
            Tool::Warning => "warning",
            Tool::Question => "question",
            Tool::Star => "star-fill",
        }
    }
}

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sticker {
    Check,
    Cross,
    Warning,
    Question,
    Star,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Pen(Vec<Pt>),
    MarkerPen(Vec<Pt>),
    Line(Pt, Pt),
    Arrow(Pt, Pt),
    DoubleArrow(Pt, Pt),
    Rect(Rect),
    Ellipse(Rect),
    Highlight(Rect),
    MarkerEllipse(Rect),
    Number { at: Pt, n: u32 },
    NumberPointer { at: Pt, tip: Pt, n: u32 },
    NumberArrow { at: Pt, to: Pt, n: u32 },
    Blur(Rect),
    GaussBlur(Rect),
    Text { at: Pt, text: String },
    /// Text with a pointer (`arrow` false) or an arrow (`arrow` true) to `tip`.
    Callout { at: Pt, tip: Pt, text: String, arrow: bool },
    Sticker { at: Pt, which: Sticker },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub color: Rgb,
    /// Stroke width in logical pixels; text size, number size and arrow heads scale from it.
    pub width: f64,
}

/// A drawing instruction that does not depend on the renderer.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Line { points: Vec<Pt>, closed: bool, width: f64, color: [u8; 4] },
    Fill { rect: Rect, color: [u8; 4] },
    /// A filled polygon.
    Poly { points: Vec<Pt>, color: [u8; 4] },
    /// A filled circle.
    Disc { center: Pt, radius: f64, color: [u8; 4] },
    Mosaic { rect: Rect },
    Blur { rect: Rect },
    /// Text whose top-left is `at`, or whose middle is `at` when `center` is set.
    Text { at: Pt, text: String, size: f64, color: [u8; 4], center: bool },
}

pub fn text_size(width: f64) -> f64 {
    12.0 + width * 4.0
}

/// Radius of a number's disc.
pub fn number_radius(width: f64) -> f64 {
    10.0 + width * 1.6
}

/// Half the size of a sticker.
fn sticker_half(width: f64) -> f64 {
    12.0 + width * 3.0
}

/// A width and height for `text` at `size`, good enough for placing pointers (the glyphs themselves are
/// measured by the renderers).
pub fn rough_text_size(text: &str, size: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.lines().collect();
    let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0).max(1);
    (widest as f64 * size * 0.56, lines.len().max(1) as f64 * size * 1.25)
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

/// Rounds the corners of a freehand stroke (Chaikin's corner cutting), keeping its ends, so a hand-drawn line is a
/// smooth curve and not a chain of short straight pieces.
pub fn smooth(points: &[Pt]) -> Vec<Pt> {
    let mut points = points.to_vec();
    for _ in 0..2 {
        if points.len() < 3 {
            break;
        }
        let mut next = Vec::with_capacity(points.len() * 2);
        next.push(points[0]);
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            next.push((a.0 * 0.75 + b.0 * 0.25, a.1 * 0.75 + b.1 * 0.25));
            next.push((a.0 * 0.25 + b.0 * 0.75, a.1 * 0.25 + b.1 * 0.75));
        }
        next.push(points[points.len() - 1]);
        points = next;
    }
    points
}

/// The head of an arrow whose tip is at `to`, pointing away from `from`.
fn arrow_head(from: Pt, to: Pt, width: f64, color: [u8; 4]) -> Option<Prim> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return None;
    }
    let head = (width * 4.0).max(14.0).min(len);
    let angle = dy.atan2(dx);
    let wing = |side: f64| {
        let a = angle + std::f64::consts::PI + side * 0.5;
        (to.0 + head * a.cos(), to.1 + head * a.sin())
    };
    Some(Prim::Line { points: vec![wing(1.0), to, wing(-1.0)], closed: false, width, color })
}

fn arrow_prims(from: Pt, to: Pt, width: f64, color: [u8; 4]) -> Vec<Prim> {
    let Some(head) = arrow_head(from, to, width, color) else { return Vec::new() };
    vec![Prim::Line { points: vec![from, to], closed: false, width, color }, head]
}

fn double_arrow_prims(a: Pt, b: Pt, width: f64, color: [u8; 4]) -> Vec<Prim> {
    let (Some(h1), Some(h2)) = (arrow_head(a, b, width, color), arrow_head(b, a, width, color)) else { return Vec::new() };
    vec![Prim::Line { points: vec![a, b], closed: false, width, color }, h1, h2]
}

/// Black or white, whichever reads better on `rgb`.
fn on(rgb: Rgb) -> [u8; 4] {
    let luminance = 0.299 * f64::from(rgb[0]) + 0.587 * f64::from(rgb[1]) + 0.114 * f64::from(rgb[2]);
    if luminance > 150.0 {
        [20, 20, 22, 255]
    } else {
        [255, 255, 255, 255]
    }
}

fn number_prims(at: Pt, n: u32, width: f64, rgb: Rgb) -> Vec<Prim> {
    let radius = number_radius(width);
    let [r, g, b] = rgb;
    let size = if n >= 100 { radius * 0.85 } else if n >= 10 { radius * 1.05 } else { radius * 1.3 };
    vec![
        Prim::Disc { center: at, radius, color: [r, g, b, 255] },
        Prim::Text { at, text: n.to_string(), size, color: on(rgb), center: true },
    ]
}

/// The point on the edge of a disc at `at` facing `toward`.
fn edge_toward(at: Pt, radius: f64, toward: Pt) -> Pt {
    let (dx, dy) = (toward.0 - at.0, toward.1 - at.1);
    let len = dx.hypot(dy).max(0.0001);
    (at.0 + dx / len * radius, at.1 + dy / len * radius)
}

fn callout_prims(at: Pt, tip: Pt, text: &str, arrow: bool, width: f64, rgb: Rgb) -> Vec<Prim> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let [r, g, b] = rgb;
    let size = text_size(width);
    let (tw, th) = rough_text_size(text, size);
    let pad = 8.0;
    let box_ = Rect { x: at.0 - pad, y: at.1 - pad * 0.6, w: tw + pad * 2.0, h: th + pad * 1.2 };
    // The point of the box closest to the tip is where the pointer or arrow leaves it.
    let start = (tip.0.clamp(box_.x, box_.x + box_.w), tip.1.clamp(box_.y, box_.y + box_.h));
    if arrow {
        let mut out = vec![Prim::Text { at, text: text.to_string(), size, color: [r, g, b, 255], center: false }];
        out.extend(arrow_prims(start, tip, width, [r, g, b, 255]));
        out
    } else {
        let mut out = vec![Prim::Fill { rect: box_, color: [r, g, b, 255] }];
        // A triangle from the box to the tip, as wide as the text is tall at most.
        let (dx, dy) = (tip.0 - start.0, tip.1 - start.1);
        let len = dx.hypot(dy);
        if len > 2.0 {
            let half = (10.0 + width * 1.5).min(len * 0.6);
            let (nx, ny) = (-dy / len, dx / len);
            out.push(Prim::Poly {
                points: vec![tip, (start.0 + nx * half, start.1 + ny * half), (start.0 - nx * half, start.1 - ny * half)],
                color: [r, g, b, 255],
            });
        }
        out.push(Prim::Text { at, text: text.to_string(), size, color: on(rgb), center: false });
        out
    }
}

fn star_points(center: Pt, outer: f64) -> Vec<Pt> {
    (0..10)
        .map(|i| {
            let radius = if i % 2 == 0 { outer } else { outer * 0.42 };
            let angle = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * i as f64 / 5.0;
            (center.0 + radius * angle.cos(), center.1 + radius * angle.sin())
        })
        .collect()
}

fn sticker_prims(at: Pt, which: Sticker, width: f64) -> Vec<Prim> {
    let h = sticker_half(width);
    let (x, y) = at;
    let stroke = h * 0.3;
    match which {
        Sticker::Check => vec![Prim::Line {
            points: vec![(x - h * 0.7, y + h * 0.05), (x - h * 0.2, y + h * 0.55), (x + h * 0.75, y - h * 0.55)],
            closed: false,
            width: stroke,
            color: [34, 197, 94, 255],
        }],
        Sticker::Cross => vec![
            Prim::Line { points: vec![(x - h * 0.6, y - h * 0.6), (x + h * 0.6, y + h * 0.6)], closed: false, width: stroke, color: [239, 68, 68, 255] },
            Prim::Line { points: vec![(x + h * 0.6, y - h * 0.6), (x - h * 0.6, y + h * 0.6)], closed: false, width: stroke, color: [239, 68, 68, 255] },
        ],
        Sticker::Warning => vec![
            Prim::Poly { points: vec![(x, y - h * 0.9), (x + h, y + h * 0.8), (x - h, y + h * 0.8)], color: [250, 204, 21, 255] },
            Prim::Text { at: (x, y + h * 0.28), text: "!".into(), size: h * 1.25, color: [30, 30, 30, 255], center: true },
        ],
        Sticker::Question => vec![
            Prim::Disc { center: at, radius: h, color: [59, 130, 246, 255] },
            Prim::Text { at, text: "?".into(), size: h * 1.4, color: [255, 255, 255, 255], center: true },
        ],
        Sticker::Star => vec![Prim::Poly { points: star_points(at, h), color: [250, 204, 21, 255] }],
    }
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
            vec![Prim::Line { points: smooth(&points), closed: false, width: w, color: solid }]
        }
        Kind::MarkerPen(points) => {
            let mut points = points.clone();
            if points.len() == 1 {
                let p = points[0];
                points.push((p.0 + 0.1, p.1));
            }
            // One wide stroke that lets the page show through, so a line crossing itself is not darker.
            vec![Prim::Line { points: smooth(&points), closed: false, width: (w * 4.0).max(14.0), color: [r, g, b, 105] }]
        }
        Kind::Line(a, b2) => {
            if (a.0 - b2.0).hypot(a.1 - b2.1) < 1.0 {
                Vec::new()
            } else {
                vec![Prim::Line { points: vec![*a, *b2], closed: false, width: w, color: solid }]
            }
        }
        Kind::Arrow(from, to) => arrow_prims(*from, *to, w, solid),
        Kind::DoubleArrow(a, b2) => double_arrow_prims(*a, *b2, w, solid),
        Kind::Rect(rect) => vec![Prim::Line { points: rect_points(*rect), closed: true, width: w, color: solid }],
        Kind::Ellipse(rect) => vec![Prim::Line { points: ellipse_points(*rect), closed: true, width: w, color: solid }],
        Kind::Highlight(rect) => vec![Prim::Fill { rect: *rect, color: [r, g, b, 100] }],
        Kind::MarkerEllipse(rect) => vec![Prim::Poly { points: ellipse_points(*rect), color: [r, g, b, 100] }],
        Kind::Number { at, n } => number_prims(*at, *n, w, shape.color),
        Kind::NumberPointer { at, tip, n } => {
            let radius = number_radius(w);
            let mut out = Vec::new();
            let (dx, dy) = (tip.0 - at.0, tip.1 - at.1);
            let len = dx.hypot(dy);
            if len > radius * 1.2 {
                // A triangle from the disc to the tip.
                let (ux, uy) = (dx / len, dy / len);
                let (nx, ny) = (-uy, ux);
                let base = (at.0 + ux * radius * 0.5, at.1 + uy * radius * 0.5);
                out.push(Prim::Poly { points: vec![*tip, (base.0 + nx * radius * 0.85, base.1 + ny * radius * 0.85), (base.0 - nx * radius * 0.85, base.1 - ny * radius * 0.85)], color: solid });
            }
            out.extend(number_prims(*at, *n, w, shape.color));
            out
        }
        Kind::NumberArrow { at, to, n } => {
            let radius = number_radius(w);
            let mut out = Vec::new();
            if (to.0 - at.0).hypot(to.1 - at.1) > radius * 1.2 {
                out.extend(arrow_prims(edge_toward(*at, radius, *to), *to, w, solid));
            }
            out.extend(number_prims(*at, *n, w, shape.color));
            out
        }
        Kind::Blur(rect) => vec![Prim::Mosaic { rect: *rect }],
        Kind::GaussBlur(rect) => vec![Prim::Blur { rect: *rect }],
        Kind::Text { at, text } => {
            if text.trim().is_empty() {
                Vec::new()
            } else {
                vec![Prim::Text { at: *at, text: text.clone(), size: text_size(w), color: solid, center: false }]
            }
        }
        Kind::Callout { at, tip, text, arrow } => callout_prims(*at, *tip, text, *arrow, w, shape.color),
        Kind::Sticker { at, which } => sticker_prims(*at, *which, w),
    }
}

impl Shape {
    /// The same shape moved by (`dx`, `dy`) logical pixels.
    pub fn shifted(&self, dx: f64, dy: f64) -> Shape {
        let p = |(x, y): Pt| (x + dx, y + dy);
        let r = |r: Rect| Rect { x: r.x + dx, y: r.y + dy, ..r };
        let kind = match &self.kind {
            Kind::Pen(points) => Kind::Pen(points.iter().copied().map(p).collect()),
            Kind::MarkerPen(points) => Kind::MarkerPen(points.iter().copied().map(p).collect()),
            Kind::Line(a, b) => Kind::Line(p(*a), p(*b)),
            Kind::Arrow(a, b) => Kind::Arrow(p(*a), p(*b)),
            Kind::DoubleArrow(a, b) => Kind::DoubleArrow(p(*a), p(*b)),
            Kind::Rect(a) => Kind::Rect(r(*a)),
            Kind::Ellipse(a) => Kind::Ellipse(r(*a)),
            Kind::Highlight(a) => Kind::Highlight(r(*a)),
            Kind::MarkerEllipse(a) => Kind::MarkerEllipse(r(*a)),
            Kind::Number { at, n } => Kind::Number { at: p(*at), n: *n },
            Kind::NumberPointer { at, tip, n } => Kind::NumberPointer { at: p(*at), tip: p(*tip), n: *n },
            Kind::NumberArrow { at, to, n } => Kind::NumberArrow { at: p(*at), to: p(*to), n: *n },
            Kind::Blur(a) => Kind::Blur(r(*a)),
            Kind::GaussBlur(a) => Kind::GaussBlur(r(*a)),
            Kind::Text { at, text } => Kind::Text { at: p(*at), text: text.clone() },
            Kind::Callout { at, tip, text, arrow } => Kind::Callout { at: p(*at), tip: p(*tip), text: text.clone(), arrow: *arrow },
            Kind::Sticker { at, which } => Kind::Sticker { at: p(*at), which: *which },
        };
        Shape { kind, ..self.clone() }
    }

    /// Is `p` on the shape, give or take a few pixels? Used to pick markup with the pointer.
    pub fn hit(&self, p: Pt) -> bool {
        const SLOP: f64 = 6.0;
        prims(self).iter().any(|prim| match prim {
            Prim::Line { points, closed, width, .. } => {
                let near = |a: Pt, b: Pt| distance_to_segment(p, a, b) <= width / 2.0 + SLOP;
                points.windows(2).any(|w| near(w[0], w[1])) || (*closed && points.len() > 2 && near(points[points.len() - 1], points[0]))
            }
            Prim::Fill { rect, .. } | Prim::Mosaic { rect } | Prim::Blur { rect } => inflate(*rect, SLOP).contains(p.0, p.1),
            Prim::Poly { points, .. } => inside_polygon(p, points) || points.windows(2).any(|w| distance_to_segment(p, w[0], w[1]) <= SLOP),
            Prim::Disc { center, radius, .. } => (p.0 - center.0).hypot(p.1 - center.1) <= radius + SLOP,
            Prim::Text { at, text, size, center, .. } => {
                let (w, h) = rough_text_size(text, *size);
                let origin = if *center { (at.0 - w / 2.0, at.1 - h / 2.0) } else { *at };
                inflate(Rect { x: origin.0, y: origin.1, w, h }, SLOP).contains(p.0, p.1)
            }
        })
    }

    /// The smallest rectangle around the whole shape.
    pub fn bounds(&self) -> Option<Rect> {
        let mut min = (f64::MAX, f64::MAX);
        let mut max = (f64::MIN, f64::MIN);
        let mut add = |x: f64, y: f64| {
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        };
        for prim in prims(self) {
            match prim {
                Prim::Line { points, width, .. } => points.iter().for_each(|p| {
                    add(p.0 - width / 2.0, p.1 - width / 2.0);
                    add(p.0 + width / 2.0, p.1 + width / 2.0);
                }),
                Prim::Poly { points, .. } => points.iter().for_each(|p| add(p.0, p.1)),
                Prim::Fill { rect, .. } | Prim::Mosaic { rect } | Prim::Blur { rect } => {
                    add(rect.x, rect.y);
                    add(rect.x + rect.w, rect.y + rect.h);
                }
                Prim::Disc { center, radius, .. } => {
                    add(center.0 - radius, center.1 - radius);
                    add(center.0 + radius, center.1 + radius);
                }
                Prim::Text { at, text, size, center, .. } => {
                    let (w, h) = rough_text_size(&text, size);
                    let origin = if center { (at.0 - w / 2.0, at.1 - h / 2.0) } else { at };
                    add(origin.0, origin.1);
                    add(origin.0 + w, origin.1 + h);
                }
            }
        }
        (min.0 <= max.0).then(|| Rect { x: min.0, y: min.1, w: max.0 - min.0, h: max.1 - min.1 })
    }
}

fn inflate(r: Rect, by: f64) -> Rect {
    Rect { x: r.x - by, y: r.y - by, w: r.w + 2.0 * by, h: r.h + 2.0 * by }
}

fn distance_to_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

fn inside_polygon(p: Pt, poly: &[Pt]) -> bool {
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Smooths a freehand stroke a little by dropping points closer than `min` apart.
pub fn thin(points: &mut Vec<Pt>, next: Pt, min: f64) {
    if points.last().is_none_or(|l| (l.0 - next.0).hypot(l.1 - next.1) >= min) {
        points.push(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(kind: Kind) -> Shape {
        Shape { kind, color: [255, 0, 0], width: 4.0 }
    }

    fn every_kind() -> Vec<Kind> {
        let r = Rect { x: 10.0, y: 20.0, w: 60.0, h: 40.0 };
        vec![
            Kind::Pen(vec![(1.0, 2.0), (30.0, 40.0)]),
            Kind::MarkerPen(vec![(1.0, 2.0), (30.0, 40.0)]),
            Kind::Line((1.0, 2.0), (60.0, 70.0)),
            Kind::Arrow((1.0, 2.0), (60.0, 70.0)),
            Kind::DoubleArrow((1.0, 2.0), (60.0, 70.0)),
            Kind::Rect(r),
            Kind::Ellipse(r),
            Kind::Highlight(r),
            Kind::MarkerEllipse(r),
            Kind::Number { at: (40.0, 40.0), n: 3 },
            Kind::NumberPointer { at: (40.0, 40.0), tip: (120.0, 90.0), n: 12 },
            Kind::NumberArrow { at: (40.0, 40.0), to: (120.0, 90.0), n: 1 },
            Kind::Blur(r),
            Kind::GaussBlur(r),
            Kind::Text { at: (5.0, 6.0), text: "hello".into() },
            Kind::Callout { at: (5.0, 6.0), tip: (120.0, 90.0), text: "look".into(), arrow: false },
            Kind::Callout { at: (5.0, 6.0), tip: (120.0, 90.0), text: "look".into(), arrow: true },
            Kind::Sticker { at: (50.0, 50.0), which: Sticker::Check },
            Kind::Sticker { at: (50.0, 50.0), which: Sticker::Cross },
            Kind::Sticker { at: (50.0, 50.0), which: Sticker::Warning },
            Kind::Sticker { at: (50.0, 50.0), which: Sticker::Question },
            Kind::Sticker { at: (50.0, 50.0), which: Sticker::Star },
        ]
    }

    #[test]
    fn shifting_moves_every_kind_of_shape() {
        for kind in every_kind() {
            let shape = shape(kind);
            let there = shape.shifted(-10.0, 5.0);
            assert_ne!(there, shape);
            assert_eq!(there.shifted(10.0, -5.0), shape);
        }
    }

    #[test]
    fn every_kind_draws_something_and_has_bounds_that_hold_its_centre() {
        for kind in every_kind() {
            let s = shape(kind.clone());
            assert!(!prims(&s).is_empty(), "{kind:?} draws nothing");
            let b = s.bounds().unwrap_or_else(|| panic!("{kind:?} has no bounds"));
            assert!(b.w > 0.0 && b.h > 0.0, "{kind:?} has empty bounds");
        }
    }

    #[test]
    fn every_tool_is_in_exactly_one_group_and_the_lists_agree() {
        for tool in Tool::ALL {
            let groups: Vec<_> = Group::ALL.into_iter().filter(|g| g.tools().contains(&tool)).collect();
            assert_eq!(groups.len(), 1, "{tool:?} is in {} groups", groups.len());
            assert_eq!(tool.group(), groups[0]);
            assert!(!tool.label().is_empty() && !tool.hint().is_empty() && !tool.icon().is_empty());
        }
        let in_groups: usize = Group::ALL.iter().map(|g| g.tools().len()).sum();
        assert_eq!(in_groups, Tool::ALL.len());
        // Shortcut keys are not shared.
        let keys: Vec<char> = Tool::ALL.iter().filter_map(|t| t.key()).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len());
    }

    #[test]
    fn rectangles_are_normalised() {
        let r = rect_between((50.0, 80.0), (10.0, 20.0));
        assert_eq!(r, Rect { x: 10.0, y: 20.0, w: 40.0, h: 60.0 });
    }

    #[test]
    fn arrow_has_a_shaft_and_a_head_and_a_double_arrow_has_two() {
        let p = prims(&shape(Kind::Arrow((0.0, 0.0), (100.0, 0.0))));
        assert_eq!(p.len(), 2);
        let Prim::Line { points, .. } = &p[1] else { panic!("head is a line") };
        // The wings sit behind the tip, on both sides.
        assert!(points[0].0 < 100.0 && points[2].0 < 100.0);
        assert!(points[0].1 * points[2].1 < 0.0);
        let d = prims(&shape(Kind::DoubleArrow((0.0, 0.0), (100.0, 0.0))));
        assert_eq!(d.len(), 3);
        let Prim::Line { points: second, .. } = &d[2] else { panic!() };
        assert!(second[0].0 > 0.0 && second[2].0 > 0.0, "the second head sits at the start, behind it");
    }

    #[test]
    fn zero_length_lines_and_arrows_draw_nothing() {
        assert!(prims(&shape(Kind::Arrow((5.0, 5.0), (5.2, 5.0)))).is_empty());
        assert!(prims(&shape(Kind::DoubleArrow((5.0, 5.0), (5.2, 5.0)))).is_empty());
        assert!(prims(&shape(Kind::Line((5.0, 5.0), (5.2, 5.0)))).is_empty());
    }

    #[test]
    fn a_pen_click_is_a_dot() {
        let p = prims(&shape(Kind::Pen(vec![(3.0, 3.0)])));
        let Prim::Line { points, .. } = &p[0] else { panic!() };
        assert_eq!(points.len(), 2);
    }

    #[test]
    fn highlights_and_the_marker_pen_let_the_page_show_through() {
        let p = prims(&shape(Kind::Highlight(Rect { x: 0.0, y: 0.0, w: 5.0, h: 5.0 })));
        assert!(matches!(&p[0], Prim::Fill { color, .. } if color[3] < 255));
        let p = prims(&shape(Kind::MarkerPen(vec![(0.0, 0.0), (10.0, 0.0)])));
        assert!(matches!(&p[0], Prim::Line { color, width, .. } if color[3] < 255 && *width >= 14.0));
        let p = prims(&shape(Kind::MarkerEllipse(Rect { x: 0.0, y: 0.0, w: 50.0, h: 30.0 })));
        assert!(matches!(&p[0], Prim::Poly { color, .. } if color[3] < 255));
        assert!(prims(&shape(Kind::Text { at: (0.0, 0.0), text: "  ".into() })).is_empty());
        assert!(prims(&shape(Kind::Callout { at: (0.0, 0.0), tip: (50.0, 50.0), text: " ".into(), arrow: true })).is_empty());
    }

    #[test]
    fn a_number_is_a_disc_with_its_digits_in_a_readable_colour() {
        let p = prims(&Shape { kind: Kind::Number { at: (10.0, 10.0), n: 7 }, color: [255, 255, 255], width: 4.0 });
        assert!(matches!(&p[0], Prim::Disc { radius, .. } if (*radius - number_radius(4.0)).abs() < 1e-9));
        // White disc: dark digits. Dark disc: white digits.
        assert!(matches!(&p[1], Prim::Text { color, center: true, text, .. } if color[0] < 60 && text == "7"));
        let p = prims(&Shape { kind: Kind::Number { at: (10.0, 10.0), n: 7 }, color: [20, 20, 120], width: 4.0 });
        assert!(matches!(&p[1], Prim::Text { color, .. } if color[0] > 200));
    }

    #[test]
    fn a_pointer_reaches_the_tip_and_a_close_tip_leaves_just_the_disc() {
        let far = prims(&shape(Kind::NumberPointer { at: (0.0, 0.0), tip: (100.0, 0.0), n: 1 }));
        let Prim::Poly { points, .. } = &far[0] else { panic!("the pointer comes first") };
        assert_eq!(points[0], (100.0, 0.0));
        let near = prims(&shape(Kind::NumberPointer { at: (0.0, 0.0), tip: (3.0, 0.0), n: 1 }));
        assert!(near.iter().all(|p| !matches!(p, Prim::Poly { .. })));
    }

    #[test]
    fn a_callout_has_a_pointer_or_an_arrow_towards_its_tip() {
        let pointer = prims(&shape(Kind::Callout { at: (0.0, 0.0), tip: (200.0, 100.0), text: "Look here".into(), arrow: false }));
        assert!(pointer.iter().any(|p| matches!(p, Prim::Fill { .. })) && pointer.iter().any(|p| matches!(p, Prim::Poly { points, .. } if points[0] == (200.0, 100.0))));
        let arrow = prims(&shape(Kind::Callout { at: (0.0, 0.0), tip: (200.0, 100.0), text: "Look here".into(), arrow: true }));
        assert!(arrow.iter().any(|p| matches!(p, Prim::Line { points, .. } if points.last() == Some(&(200.0, 100.0)))));
    }

    #[test]
    fn markup_can_be_found_with_the_pointer() {
        let line = shape(Kind::Line((0.0, 0.0), (100.0, 0.0)));
        assert!(line.hit((50.0, 3.0)));
        assert!(!line.hit((50.0, 30.0)));
        let boxed = shape(Kind::Highlight(Rect { x: 10.0, y: 10.0, w: 40.0, h: 20.0 }));
        assert!(boxed.hit((30.0, 20.0)));
        assert!(!boxed.hit((100.0, 100.0)));
        // An outline is hit on its edge, and its inside is empty space you can click through.
        let outline = shape(Kind::Rect(Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 }));
        assert!(outline.hit((0.0, 50.0)));
        assert!(!outline.hit((50.0, 50.0)));
        let num = shape(Kind::Number { at: (30.0, 30.0), n: 1 });
        assert!(num.hit((30.0, 30.0)) && !num.hit((90.0, 90.0)));
        let star = shape(Kind::Sticker { at: (50.0, 50.0), which: Sticker::Star });
        assert!(star.hit((50.0, 50.0)));
    }

    #[test]
    fn a_freehand_stroke_is_smoothed_but_keeps_its_ends_and_stays_close() {
        let raw = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (20.0, 10.0)];
        let smooth_points = smooth(&raw);
        assert_eq!(smooth_points.first(), raw.first());
        assert_eq!(smooth_points.last(), raw.last());
        assert!(smooth_points.len() > raw.len());
        // A corner is rounded: no point of the smooth stroke sits on the sharp corner, and none strays far from the path.
        assert!(!smooth_points.contains(&(10.0, 0.0)));
        assert!(smooth_points.iter().all(|p| p.0 >= 0.0 && p.0 <= 20.0 && p.1 >= 0.0 && p.1 <= 10.0));
        // Short strokes (a dot, a click and a short tick) are left alone.
        assert_eq!(smooth(&[(1.0, 1.0)]), vec![(1.0, 1.0)]);
        assert_eq!(smooth(&[(1.0, 1.0), (4.0, 4.0)]), vec![(1.0, 1.0), (4.0, 4.0)]);
    }

    #[test]
    fn thinning_skips_near_points() {
        let mut v = vec![(0.0, 0.0)];
        thin(&mut v, (0.5, 0.0), 2.0);
        thin(&mut v, (3.0, 0.0), 2.0);
        assert_eq!(v.len(), 2);
    }
}
