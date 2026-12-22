//! The audio test on the Audio settings page: a level bar with a peak marker, and a spectrum below it.

use crate::{app::Message, style::{mix, Look}};
use halvex_core::audio::meter::{Reading, BANDS, FLOOR_DB};
use iced::{
    mouse,
    widget::canvas::{self, Canvas, Frame, Geometry, Path, Text},
    Color, Element, Length, Point, Rectangle, Renderer, Size, Theme,
};

/// Height of the whole picture.
pub const HEIGHT: f32 = 124.0;
const LEVEL_H: f32 = 12.0;

/// What the picture shows; copied out of the app so the canvas owns it.
pub struct Visual {
    pub look: Look,
    pub reading: Option<Reading>,
    /// The highest recent peak, in dB, drawn as a marker.
    pub hold_db: f64,
}

pub fn view<'a>(look: &Look, reading: Option<Reading>, hold_db: f64) -> Element<'a, Message> {
    Canvas::new(Visual { look: *look, reading, hold_db }).width(Length::Fill).height(HEIGHT).into()
}

/// 0 at the floor, 1 at full scale.
fn fraction(db: f64) -> f32 {
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0) as f32
}

impl Visual {
    /// Green while healthy, amber when loud, red close to clipping.
    fn zone(&self, db: f64) -> Color {
        if db > -3.0 {
            self.look.error
        } else if db > -12.0 {
            self.look.warning
        } else {
            self.look.accent
        }
    }
}

impl canvas::Program<Message> for Visual {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let l = &self.look;
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        frame.fill(&Path::rounded_rectangle(Point::ORIGIN, Size::new(w, h), l.radius.into()), l.sidebar);
        let pad = 12.0;
        let inner = w - 2.0 * pad;

        // Level bar.
        let track = Path::rounded_rectangle(Point::new(pad, pad), Size::new(inner, LEVEL_H), (LEVEL_H / 2.0).into());
        frame.fill(&track, mix(l.sidebar, l.text, 0.1));
        let Some(reading) = &self.reading else {
            frame.fill_text(Text {
                content: "Press Start test, then speak".into(),
                position: Point::new(pad, pad + LEVEL_H + 18.0),
                color: l.muted,
                size: 13.0.into(),
                ..Text::default()
            });
            return vec![frame.into_geometry()];
        };
        let level = fraction(reading.rms_db.max(reading.peak_db - 12.0)) * inner;
        if level > 1.0 {
            // The bar is cut into zones so it shows where the sound is getting too loud.
            let zones = [(FLOOR_DB, -12.0), (-12.0, -3.0), (-3.0, 0.0)];
            for (from, to) in zones {
                let (x0, x1) = (fraction(from) * inner, (fraction(to) * inner).min(level));
                if x1 > x0 {
                    let color = self.zone(to - 0.1);
                    frame.fill(&Path::rounded_rectangle(Point::new(pad + x0, pad), Size::new(x1 - x0, LEVEL_H), 3.0.into()), color);
                }
            }
        }
        // Peak marker.
        let hold_x = pad + fraction(self.hold_db.max(reading.peak_db)) * inner;
        frame.fill(&Path::rectangle(Point::new(hold_x - 1.0, pad - 2.0), Size::new(2.0, LEVEL_H + 4.0)), l.text);

        // Spectrum.
        let top = pad + LEVEL_H + 14.0;
        let height = h - top - pad;
        let slot = inner / BANDS as f32;
        let bar = (slot * 0.5).max(2.0);
        for (i, db) in reading.bands.iter().enumerate() {
            let f = fraction(f64::from(*db));
            let bar_h = (f * height).max(2.0);
            let x = pad + i as f32 * slot + (slot - bar) / 2.0;
            // Quiet bars fade into the background; loud ones take the accent.
            let color = mix(mix(l.sidebar, l.text, 0.12), l.accent, (f * 1.8).min(1.0));
            frame.fill(&Path::rounded_rectangle(Point::new(x, top + height - bar_h), Size::new(bar, bar_h), (bar / 2.0).into()), color);
        }
        vec![frame.into_geometry()]
    }
}

/// What to tell the user about the reading, in words.
pub fn verdict(reading: &Result<Reading, String>, what: &str) -> (String, bool) {
    match reading {
        Err(e) => (format!("Could not listen: {e}"), true),
        Ok(r) if !r.live => ("Starting…".into(), false),
        // Bluetooth microphones take a few seconds to wake up, so silence is only a verdict after a while.
        Ok(r) if r.silent_for.as_secs() >= 6 => (format!("No sound from the {what}. Is it muted, or the wrong device?"), true),
        Ok(r) if r.peak_db > -1.0 => ("Too loud, it may distort. Lower the input volume.".into(), true),
        Ok(r) if r.silent_for.as_millis() > 800 => ("Quiet right now. Say something.".into(), false),
        Ok(_) => (format!("The {what} is working."), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn reading(peak: f64, silent_ms: u64, live: bool) -> Result<Reading, String> {
        Ok(Reading { peak_db: peak, rms_db: peak - 8.0, bands: [FLOOR_DB as f32; BANDS], silent_for: Duration::from_millis(silent_ms), live })
    }

    #[test]
    fn the_scale_runs_from_the_floor_to_full() {
        assert_eq!(fraction(FLOOR_DB), 0.0);
        assert_eq!(fraction(0.0), 1.0);
        assert_eq!(fraction(-200.0), 0.0);
        assert!((fraction(FLOOR_DB / 2.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_verdict_says_what_is_wrong() {
        assert!(verdict(&reading(-20.0, 0, true), "microphone").0.contains("working"));
        assert!(verdict(&reading(-80.0, 7000, true), "microphone").0.contains("muted"));
        assert!(verdict(&reading(-0.2, 0, true), "microphone").0.contains("Too loud"));
        assert!(verdict(&reading(-80.0, 100, false), "microphone").0.contains("Starting"));
        assert!(verdict(&Err("target not found".into()), "microphone").0.contains("target not found"));
        assert!(verdict(&reading(-70.0, 1500, true), "microphone").0.contains("Quiet"));
        // Still waking up (a Bluetooth mic): not yet called silent.
        assert!(verdict(&reading(-80.0, 4000, true), "microphone").0.contains("Quiet"));
    }
}
