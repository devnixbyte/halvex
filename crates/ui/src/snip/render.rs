//! Bakes the annotations into the captured pixels.

use super::shape::{prims, Prim, Shape, BLUR_SIGMA, MOSAIC_CELL};
use crate::region::Rect;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::sync::OnceLock;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// One monitor as grim captured it.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// RGBA, 8 bits per channel, fully opaque.
    pub rgba: Vec<u8>,
    /// Size of the monitor in logical pixels; `width / logical.0` is the scale.
    pub logical: (f64, f64),
}

impl Frame {
    pub fn scale(&self) -> f64 {
        f64::from(self.width) / self.logical.0.max(1.0)
    }

    /// Just the pixels inside `crop` (logical pixels), as a frame of their own.
    pub fn cropped(&self, crop: Rect) -> Result<Frame, String> {
        let img = compose(self, crop, &[])?;
        let k = self.scale();
        let logical = (f64::from(img.width()) / k, f64::from(img.height()) / k);
        Ok(Frame { width: img.width(), height: img.height(), rgba: img.into_raw(), logical })
    }

    /// Binary PPM ("P6"), which is what `grim -t ppm` writes.
    pub fn from_ppm(bytes: &[u8], logical: (f64, f64)) -> Result<Self, String> {
        let bad = || "the capture was not a PPM picture".to_string();
        let mut pos = 0;
        let mut token = || -> Option<&[u8]> {
            while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
                pos += 1;
            }
            let start = pos;
            while bytes.get(pos).is_some_and(|b| !b.is_ascii_whitespace()) {
                pos += 1;
            }
            (pos > start).then(|| &bytes[start..pos])
        };
        let number = |t: Option<&[u8]>| -> Option<usize> { std::str::from_utf8(t?).ok()?.parse().ok() };
        if token() != Some(b"P6") {
            return Err(bad());
        }
        let width = number(token()).ok_or_else(bad)?;
        let height = number(token()).ok_or_else(bad)?;
        if number(token()) != Some(255) {
            return Err(bad());
        }
        // One whitespace byte separates the header from the pixels.
        let data = bytes.get(pos + 1..).ok_or_else(bad)?;
        if width == 0 || height == 0 || data.len() < width * height * 3 {
            return Err(bad());
        }
        let mut rgba = Vec::with_capacity(width * height * 4);
        for px in data[..width * height * 3].chunks_exact(3) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        Ok(Self { width: width as u32, height: height as u32, rgba, logical })
    }

    pub fn from_png(bytes: &[u8], logical: (f64, f64)) -> Result<Self, String> {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(|e| format!("could not read the capture: {e}"))?
            .to_rgba8();
        Ok(Self { width: img.width(), height: img.height(), rgba: img.into_raw(), logical })
    }
}

/// The bold sans-serif font used for text on screenshots, found among the fonts installed on this computer: the app's own
/// font first, then common ones, then any bold face, then any face at all. `None` only when no font is installed.
fn font() -> Option<&'static FontVec> {
    static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
    FONT.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let named = [crate::style::FAMILY, "Noto Sans", "DejaVu Sans", "Liberation Sans", "Cantarell", "Inter", "Roboto", "Ubuntu", "Arial"];
        let id = named
            .iter()
            .find_map(|name| {
                db.query(&fontdb::Query { families: &[fontdb::Family::Name(name)], weight: fontdb::Weight::BOLD, ..fontdb::Query::default() })
            })
            .or_else(|| db.faces().find(|f| f.weight >= fontdb::Weight::SEMIBOLD && !f.monospaced).map(|f| f.id))
            .or_else(|| db.faces().next().map(|f| f.id))?;
        db.with_face_data(id, |data, index| FontVec::try_from_vec_and_index(data.to_vec(), index).ok()).flatten()
    })
    .as_ref()
}

fn paint(color: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
    p.anti_alias = true;
    p
}

fn mosaic(pixmap: &mut Pixmap, x0: f64, y0: f64, x1: f64, y1: f64, cell: f64) {
    let (w, h) = (pixmap.width() as i64, pixmap.height() as i64);
    let (x0, y0) = ((x0.round() as i64).clamp(0, w), (y0.round() as i64).clamp(0, h));
    let (x1, y1) = ((x1.round() as i64).clamp(0, w), (y1.round() as i64).clamp(0, h));
    let step = (cell.round() as i64).max(2);
    let data = pixmap.data_mut();
    let mut cy = y0;
    while cy < y1 {
        let ch = step.min(y1 - cy);
        let mut cx = x0;
        while cx < x1 {
            let cw = step.min(x1 - cx);
            let mut sum = [0u64; 4];
            for y in cy..cy + ch {
                for x in cx..cx + cw {
                    let i = ((y * w + x) * 4) as usize;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u64::from(data[i + c]);
                    }
                }
            }
            let n = (cw * ch) as u64;
            let avg = [0, 1, 2, 3].map(|c| (sum[c] / n) as u8);
            for y in cy..cy + ch {
                for x in cx..cx + cw {
                    let i = ((y * w + x) * 4) as usize;
                    data[i..i + 4].copy_from_slice(&avg);
                }
            }
            cx += step;
        }
        cy += step;
    }
}

/// One drawing step of a glyph outline, in logical pixels.
#[derive(Clone, Copy, Debug)]
pub enum Seg {
    Move((f32, f32)),
    Line((f32, f32)),
    Quad((f32, f32), (f32, f32)),
    Cubic((f32, f32), (f32, f32), (f32, f32)),
    Close,
}

/// Where each glyph of `text` goes: (glyph, x of its origin, baseline y), line by line.
fn layout(font: &FontVec, text: &str, at: (f64, f64), size: f64) -> Vec<(ab_glyph::GlyphId, f32, f32)> {
    let scaled = font.as_scaled(font.pt_to_px_scale(size as f32).unwrap_or(PxScale::from(size as f32)));
    let line_height = f64::from(scaled.height() + scaled.line_gap());
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let baseline = (at.1 + f64::from(scaled.ascent()) + n as f64 * line_height) as f32;
        let mut x = at.0 as f32;
        let mut previous = None;
        for ch in line.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = previous {
                x += scaled.kern(p, id);
            }
            out.push((id, x, baseline));
            x += scaled.h_advance(id);
            previous = Some(id);
        }
    }
    out
}

/// The outlines of `text`, for drawing it on the screen with exactly the shapes the export uses.
/// `None` when no font could be found.
pub fn text_outline(text: &str, at: (f64, f64), size: f64) -> Option<Vec<Seg>> {
    use ab_glyph::OutlineCurve;
    let font = font()?;
    let scaled = font.as_scaled(font.pt_to_px_scale(size as f32).unwrap_or(PxScale::from(size as f32)));
    let (kx, ky) = (scaled.h_scale_factor(), scaled.v_scale_factor());
    let mut segs = Vec::new();
    for (id, x, baseline) in layout(font, text, at, size) {
        let Some(outline) = font.outline(id) else { continue };
        let map = |p: ab_glyph::Point| (x + p.x * kx, baseline - p.y * ky);
        let mut end: Option<ab_glyph::Point> = None;
        for curve in &outline.curves {
            let start = match curve {
                OutlineCurve::Line(p0, _) | OutlineCurve::Quad(p0, ..) | OutlineCurve::Cubic(p0, ..) => *p0,
            };
            if end != Some(start) {
                if end.is_some() {
                    segs.push(Seg::Close);
                }
                segs.push(Seg::Move(map(start)));
            }
            end = Some(match curve {
                OutlineCurve::Line(_, p1) => {
                    segs.push(Seg::Line(map(*p1)));
                    *p1
                }
                OutlineCurve::Quad(_, c, p1) => {
                    segs.push(Seg::Quad(map(*c), map(*p1)));
                    *p1
                }
                OutlineCurve::Cubic(_, c1, c2, p1) => {
                    segs.push(Seg::Cubic(map(*c1), map(*c2), map(*p1)));
                    *p1
                }
            });
        }
        if end.is_some() {
            segs.push(Seg::Close);
        }
    }
    Some(segs)
}

/// Width and height of `text` at `size`, laid out as the renderers lay it out.
pub fn text_extent(text: &str, size: f64) -> (f64, f64) {
    let Some(font) = font() else {
        let lines = text.lines().count().max(1) as f64;
        return (text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * size * 0.56, lines * size * 1.25);
    };
    let scaled = font.as_scaled(font.pt_to_px_scale(size as f32).unwrap_or(PxScale::from(size as f32)));
    let line_height = f64::from(scaled.height() + scaled.line_gap());
    let mut widest = 0.0f32;
    for line in text.lines() {
        let mut x = 0.0f32;
        let mut previous = None;
        for ch in line.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = previous {
                x += scaled.kern(p, id);
            }
            x += scaled.h_advance(id);
            previous = Some(id);
        }
        widest = widest.max(x);
    }
    (f64::from(widest), text.lines().count().max(1) as f64 * line_height)
}

/// Where the top-left of `text` goes. With `center`, `at` is the middle of the letters (the middle of a capital's
/// height, not of the line, which would sit low).
pub fn text_origin(at: (f64, f64), text: &str, size: f64, center: bool) -> (f64, f64) {
    if !center {
        return at;
    }
    let (w, _) = text_extent(text, size);
    let Some(f) = font() else { return (at.0 - w / 2.0, at.1 - size * 0.6) };
    let scale = f.pt_to_px_scale(size as f32).unwrap_or(PxScale::from(size as f32));
    let ascent = f64::from(f.as_scaled(scale).ascent());
    // The middle of a capital letter, measured from the font, above the baseline (a negative number).
    let cap_middle = f
        .outline_glyph(f.glyph_id('H').with_scale_and_position(scale, ab_glyph::point(0.0, 0.0)))
        .map_or(-size * 0.4, |o| {
            let b = o.px_bounds();
            f64::from(b.min.y + b.max.y) / 2.0
        });
    (at.0 - w / 2.0, at.1 - cap_middle - ascent)
}

/// Blurs the part of `pixmap` inside the box with a Gaussian of `sigma` pixels.
fn gaussian(pixmap: &mut Pixmap, x0: f64, y0: f64, x1: f64, y1: f64, sigma: f32) {
    let (w, h) = (pixmap.width() as i64, pixmap.height() as i64);
    let (x0, y0) = ((x0.round() as i64).clamp(0, w), (y0.round() as i64).clamp(0, h));
    let (x1, y1) = ((x1.round() as i64).clamp(0, w), (y1.round() as i64).clamp(0, h));
    if x1 - x0 < 2 || y1 - y0 < 2 {
        return;
    }
    let (bw, bh) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut part = image::RgbaImage::new(bw, bh);
    for row in 0..bh as usize {
        let src = (((y0 as usize + row) * w as usize) + x0 as usize) * 4;
        let dst = row * bw as usize * 4;
        part.as_mut()[dst..dst + bw as usize * 4].copy_from_slice(&pixmap.data()[src..src + bw as usize * 4]);
    }
    let blurred = image::imageops::blur(&part, sigma);
    for row in 0..bh as usize {
        let dst = (((y0 as usize + row) * w as usize) + x0 as usize) * 4;
        let src = row * bw as usize * 4;
        pixmap.data_mut()[dst..dst + bw as usize * 4].copy_from_slice(&blurred.as_raw()[src..src + bw as usize * 4]);
    }
}

fn draw_text(pixmap: &mut Pixmap, at: (f64, f64), text: &str, size: f64, color: [u8; 4]) {
    let Some(font) = font() else { return };
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    let scale = font.pt_to_px_scale(size as f32).unwrap_or(PxScale::from(size as f32));
    let data = pixmap.data_mut();
    for (id, x, baseline) in layout(font, text, at, size) {
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(x, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let b = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px < 0 || py < 0 || px >= w || py >= h {
                    return;
                }
                let i = ((py * w + px) * 4) as usize;
                let a = coverage * f32::from(color[3]) / 255.0;
                for c in 0..3 {
                    let d = f32::from(data[i + c]);
                    data[i + c] = (f32::from(color[c]) * a + d * (1.0 - a)).round() as u8;
                }
            });
        }
    }
}

/// The part of `frame` inside `crop` (logical pixels) with `shapes` drawn on top, at full resolution.
pub fn compose(frame: &Frame, crop: Rect, shapes: &[Shape]) -> Result<image::RgbaImage, String> {
    let k = frame.scale();
    let x0 = ((crop.x * k).round() as i64).clamp(0, i64::from(frame.width) - 1);
    let y0 = ((crop.y * k).round() as i64).clamp(0, i64::from(frame.height) - 1);
    let x1 = (((crop.x + crop.w) * k).round() as i64).clamp(x0 + 1, i64::from(frame.width));
    let y1 = (((crop.y + crop.h) * k).round() as i64).clamp(y0 + 1, i64::from(frame.height));
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut pixmap = Pixmap::new(w, h).ok_or("the selection is empty")?;
    let stride = frame.width as usize * 4;
    for row in 0..h as usize {
        let src = (y0 as usize + row) * stride + x0 as usize * 4;
        let dst = row * w as usize * 4;
        pixmap.data_mut()[dst..dst + w as usize * 4].copy_from_slice(&frame.rgba[src..src + w as usize * 4]);
    }
    let to_px = |p: (f64, f64)| (p.0 * k - x0 as f64, p.1 * k - y0 as f64);
    for shape in shapes {
        for prim in prims(shape) {
            match prim {
                Prim::Line { points, closed, width, color } => {
                    let mut pb = PathBuilder::new();
                    for (i, p) in points.iter().enumerate() {
                        let (x, y) = to_px(*p);
                        if i == 0 {
                            pb.move_to(x as f32, y as f32);
                        } else {
                            pb.line_to(x as f32, y as f32);
                        }
                    }
                    if closed {
                        pb.close();
                    }
                    if let Some(path) = pb.finish() {
                        let stroke = Stroke {
                            width: (width * k) as f32,
                            line_cap: LineCap::Round,
                            line_join: LineJoin::Round,
                            ..Stroke::default()
                        };
                        pixmap.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
                    }
                }
                Prim::Fill { rect, color } => {
                    let (x, y) = to_px((rect.x, rect.y));
                    if let Some(r) = tiny_skia::Rect::from_xywh(x as f32, y as f32, (rect.w * k) as f32, (rect.h * k) as f32) {
                        pixmap.fill_path(&PathBuilder::from_rect(r), &paint(color), FillRule::Winding, Transform::identity(), None);
                    }
                }
                Prim::Mosaic { rect } => {
                    let (ax, ay) = to_px((rect.x, rect.y));
                    mosaic(&mut pixmap, ax, ay, ax + rect.w * k, ay + rect.h * k, MOSAIC_CELL * k);
                }
                Prim::Blur { rect } => {
                    let (ax, ay) = to_px((rect.x, rect.y));
                    gaussian(&mut pixmap, ax, ay, ax + rect.w * k, ay + rect.h * k, ((BLUR_SIGMA * k) as f32).max(4.0));
                }
                Prim::Poly { points, color } => {
                    let mut pb = PathBuilder::new();
                    for (i, p) in points.iter().enumerate() {
                        let (x, y) = to_px(*p);
                        if i == 0 {
                            pb.move_to(x as f32, y as f32);
                        } else {
                            pb.line_to(x as f32, y as f32);
                        }
                    }
                    pb.close();
                    if let Some(path) = pb.finish() {
                        pixmap.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
                    }
                }
                Prim::Disc { center, radius, color } => {
                    let (x, y) = to_px(center);
                    if let Some(path) = PathBuilder::from_circle(x as f32, y as f32, (radius * k) as f32) {
                        pixmap.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
                    }
                }
                Prim::Text { at, text, size, color, center } => {
                    draw_text(&mut pixmap, to_px(text_origin(at, &text, size, center)), &text, size * k, color)
                }
            }
        }
    }
    image::RgbaImage::from_raw(w, h, pixmap.take()).ok_or_else(|| "could not build the image".to_string())
}

pub fn png(image: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| format!("could not encode the PNG: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snip::shape::Kind;

    /// A 100×100 frame for a 50×50 logical monitor (scale 2); the left half is white, the right black.
    fn frame() -> Frame {
        let mut rgba = Vec::new();
        for _y in 0..100 {
            for x in 0..100 {
                let v = if x < 50 { 255 } else { 0 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Frame { width: 100, height: 100, rgba, logical: (50.0, 50.0) }
    }

    fn px(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
        img.get_pixel(x, y).0
    }

    /// A 200×200 frame at scale 1 with a hard black and white check pattern, for judging blur.
    fn checks() -> Frame {
        let mut rgba = Vec::new();
        for y in 0..200u32 {
            for x in 0..200u32 {
                let v = if (x / 4 + y / 4) % 2 == 0 { 255 } else { 0 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Frame { width: 200, height: 200, rgba, logical: (200.0, 200.0) }
    }

    /// How much neighbouring pixels differ, summed: a sharp pattern has a lot, a blurred one little.
    fn roughness(img: &image::RgbaImage, x0: u32, y0: u32, w: u32, h: u32) -> u64 {
        let mut sum = 0u64;
        for y in y0..y0 + h {
            for x in x0..x0 + w - 1 {
                sum += u64::from(img.get_pixel(x, y)[0].abs_diff(img.get_pixel(x + 1, y)[0]));
            }
        }
        sum
    }

    #[test]
    fn the_smooth_blur_hides_detail_inside_its_box_and_leaves_the_rest() {
        let whole = Rect { x: 0.0, y: 0.0, w: 200.0, h: 200.0 };
        let blur = Shape { kind: Kind::GaussBlur(Rect { x: 20.0, y: 20.0, w: 80.0, h: 80.0 }), color: [255, 0, 0], width: 3.0 };
        let plain = compose(&checks(), whole, &[]).unwrap();
        let blurred = compose(&checks(), whole, &[blur]).unwrap();
        assert!(roughness(&blurred, 30, 30, 60, 60) * 5 < roughness(&plain, 30, 30, 60, 60), "the box is still sharp");
        // Outside the box nothing changed.
        assert_eq!(roughness(&blurred, 120, 120, 60, 60), roughness(&plain, 120, 120, 60, 60));
        assert_eq!(px(&blurred, 150, 150), px(&plain, 150, 150));
    }

    #[test]
    fn a_number_is_a_coloured_disc_with_its_digits_in_the_middle() {
        let at = (100.0, 100.0);
        let shape = Shape { kind: Kind::Number { at, n: 8 }, color: [20, 60, 200], width: 4.0 };
        let img = compose(&checks(), Rect { x: 0.0, y: 0.0, w: 200.0, h: 200.0 }, &[shape]).unwrap();
        let radius = crate::snip::shape::number_radius(4.0);
        // The disc covers the checks right at its edge, and not beyond it.
        let near_edge = px(&img, (100.0 + radius - 2.5) as u32, 100);
        assert!(near_edge[2] > 150 && near_edge[0] < 80, "disc edge was {near_edge:?}");
        assert!(matches!(px(&img, 100 + radius as u32 + 4, 100), [0, 0, 0, 255] | [255, 255, 255, 255]));
        // The white digit marks, found by their colour, are centred on the disc.
        let (mut sx, mut sy, mut n) = (0u64, 0u64, 0u64);
        for y in 0..200u32 {
            for x in 0..200u32 {
                let p = px(&img, x, y);
                let inside = f64::from(x).hypot(f64::from(y)) > 0.0 && (f64::from(x) - 100.0).hypot(f64::from(y) - 100.0) < radius - 2.0;
                if inside && p[0] > 200 && p[1] > 200 && p[2] > 200 {
                    sx += u64::from(x);
                    sy += u64::from(y);
                    n += 1;
                }
            }
        }
        assert!(n > 20, "no digit was drawn");
        let (cx, cy) = (sx as f64 / n as f64, sy as f64 / n as f64);
        assert!((cx - 100.0).abs() < 2.5 && (cy - 100.0).abs() < 2.5, "digit centre ({cx:.1}, {cy:.1}) is off the disc centre");
    }

    #[test]
    fn the_marker_pen_and_the_oval_highlight_let_the_page_through() {
        let whole = Rect { x: 0.0, y: 0.0, w: 200.0, h: 200.0 };
        let oval = Shape { kind: Kind::MarkerEllipse(Rect { x: 20.0, y: 20.0, w: 100.0, h: 60.0 }), color: [255, 220, 0], width: 3.0 };
        let img = compose(&checks(), whole, &[oval]).unwrap();
        // (72, 50) is in a white square of the pattern and (76, 50) in a black one.
        let white = px(&img, 72, 50);
        let black = px(&img, 76, 50);
        // Both the white and the black squares under it are still told apart, and both are tinted yellow.
        assert!(white[0] != black[0] || white[2] != black[2]);
        assert!(white[0] > 200 && black[0] > 60 && black[2] < 60, "{white:?} {black:?}");
        // Outside the oval: untouched.
        assert_eq!(px(&img, 160, 160), px(&compose(&checks(), whole, &[]).unwrap(), 160, 160));
        let pen = Shape { kind: Kind::MarkerPen(vec![(10.0, 150.0), (190.0, 150.0)]), color: [0, 200, 255], width: 3.0 };
        let img = compose(&checks(), whole, &[pen]).unwrap();
        let (a, b) = (px(&img, 40, 150), px(&img, 44, 150));
        assert_ne!(a, b, "the page shows through the marker");
    }

    #[test]
    fn a_font_is_found_among_the_installed_ones() {
        // Only checkable on a computer that has font files in the usual place.
        let has_fonts = std::fs::read_dir("/usr/share/fonts").is_ok_and(|mut d| d.next().is_some());
        if has_fonts {
            assert!(font().is_some(), "fonts are installed but none could be loaded");
        }
    }

    #[test]
    fn crop_uses_the_physical_scale() {
        let img = compose(&frame(), Rect { x: 10.0, y: 10.0, w: 20.0, h: 5.0 }, &[]).unwrap();
        assert_eq!((img.width(), img.height()), (40, 10));
    }

    #[test]
    fn crop_is_clamped_to_the_frame() {
        let img = compose(&frame(), Rect { x: 40.0, y: 40.0, w: 500.0, h: 500.0 }, &[]).unwrap();
        assert_eq!((img.width(), img.height()), (20, 20));
    }

    #[test]
    fn a_rectangle_is_drawn_in_the_crop() {
        let shape = Shape {
            kind: Kind::Rect(Rect { x: 12.0, y: 12.0, w: 10.0, h: 10.0 }),
            color: [255, 0, 0],
            width: 2.0,
        };
        let img = compose(&frame(), Rect { x: 10.0, y: 10.0, w: 20.0, h: 20.0 }, &[shape]).unwrap();
        // The left edge of the rectangle is at logical x 12 → pixel (12-10)*2 = 4.
        let edge = px(&img, 4, 10);
        assert!(edge[0] > 200 && edge[1] < 80, "edge pixel was {edge:?}");
        // Inside stays untouched white.
        assert_eq!(px(&img, 12, 12), [255, 255, 255, 255]);
    }

    #[test]
    fn highlight_tints_without_hiding() {
        let shape = Shape {
            kind: Kind::Highlight(Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }),
            color: [255, 220, 0],
            width: 4.0,
        };
        let img = compose(&frame(), Rect { x: 0.0, y: 0.0, w: 20.0, h: 20.0 }, &[shape]).unwrap();
        let p = px(&img, 5, 5);
        assert!(p[2] < 255 && p[0] > 200, "tinted pixel was {p:?}");
    }

    #[test]
    fn mosaic_averages_a_block() {
        // Straddles the white/black edge at logical x = 25.
        let shape = Shape {
            kind: Kind::Blur(Rect { x: 20.0, y: 0.0, w: 10.0, h: 10.0 }),
            color: [0, 0, 0],
            width: 4.0,
        };
        let before = compose(&frame(), Rect { x: 0.0, y: 0.0, w: 50.0, h: 50.0 }, &[]).unwrap();
        let after = compose(&frame(), Rect { x: 0.0, y: 0.0, w: 50.0, h: 50.0 }, &[shape]).unwrap();
        assert_eq!(px(&before, 49, 5), [255, 255, 255, 255]);
        assert_eq!(px(&before, 51, 5), [0, 0, 0, 255]);
        // The sharp edge is gone: neighbouring pixels in one block now match.
        assert_eq!(px(&after, 49, 5), px(&after, 51, 5));
        // Outside the mosaic nothing changed.
        assert_eq!(px(&after, 10, 5), [255, 255, 255, 255]);
    }

    #[test]
    fn text_marks_the_image_when_a_font_exists() {
        if font().is_none() {
            return;
        }
        let shape = Shape {
            kind: Kind::Text { at: (30.0, 10.0), text: "Hi".into() },
            color: [255, 0, 0],
            width: 4.0,
        };
        let before = compose(&frame(), Rect { x: 0.0, y: 0.0, w: 50.0, h: 50.0 }, &[]).unwrap();
        let after = compose(&frame(), Rect { x: 0.0, y: 0.0, w: 50.0, h: 50.0 }, &[shape]).unwrap();
        assert_ne!(before.as_raw(), after.as_raw());
    }

    #[test]
    fn ppm_is_read_with_its_header() {
        let mut bytes = b"P6\n2 1\n255\n".to_vec();
        bytes.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        let f = Frame::from_ppm(&bytes, (2.0, 1.0)).unwrap();
        assert_eq!((f.width, f.height), (2, 1));
        assert_eq!(f.rgba, vec![10, 20, 30, 255, 40, 50, 60, 255]);
        assert!(Frame::from_ppm(b"P6\n2 1\n255\n\x01", (2.0, 1.0)).is_err());
        assert!(Frame::from_ppm(b"P5\n2 1\n255\n", (2.0, 1.0)).is_err());
    }

    #[test]
    fn png_round_trips() {
        let img = compose(&frame(), Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }, &[]).unwrap();
        let bytes = png(&img).unwrap();
        let back = Frame::from_png(&bytes, (10.0, 10.0)).unwrap();
        assert_eq!((back.width, back.height), (20, 20));
    }
}
