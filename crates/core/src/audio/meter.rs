//! A live reading of one audio input for the settings page's "test": how loud it is and where the
//! sound sits in the spectrum. It only listens; nothing is stored or recorded.

use anyhow::{anyhow, Context, Result};
use gst::prelude::*;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Bars in the spectrum, from low to high pitch.
pub const BANDS: usize = 28;
/// The quietest level shown, in dB.
pub const FLOOR_DB: f64 = -70.0;
/// Sampling rate of the test: plenty for speech and keeps the bars fine-grained.
const RATE: u32 = 16_000;
/// The spectrum element's fine bands, grouped into `BANDS` bars on a log scale.
const FINE: usize = 256;
const LOW_HZ: f64 = 60.0;
/// Above this the sound is a signal; below it the input counts as silent.
const SOUND_DB: f64 = -60.0;

#[derive(Clone, Debug)]
pub struct Reading {
    /// Loudest sample of the last moment, in dB (0 is the loudest there is).
    pub peak_db: f64,
    pub rms_db: f64,
    /// Strength of each bar, in dB from `FLOOR_DB` up to 0.
    pub bands: [f32; BANDS],
    /// How long nothing but silence has come in (since the start if nothing has).
    pub silent_for: Duration,
    /// True once the first measurement has arrived.
    pub live: bool,
}

struct State {
    peak_db: f64,
    rms_db: f64,
    bands: [f32; BANDS],
    started: Instant,
    last_sound: Option<Instant>,
    live: bool,
    failed: Option<String>,
}

pub struct Meter {
    pipeline: gst::Pipeline,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Microphone (`system` false) or what an output plays (`system` true). An empty `device` is the default.
pub fn start(device: &str, system: bool) -> Result<Meter> {
    Meter::with_source("pipewiresrc name=src do-timestamp=true", |pipeline| {
        let source = pipeline.by_name("src").context("the meter has no source")?;
        let mut properties = gst::Structure::builder("p").field("node.name", "halvex-audio-test");
        if !device.is_empty() {
            source.set_property("target-object", device);
            properties = properties
                .field("node.dont-fallback", "true")
                .field("node.dont-reconnect", "true")
                .field("node.dont-move", "true");
        }
        if system {
            properties = properties.field("stream.capture.sink", "true");
        }
        source.set_property("stream-properties", properties.build());
        Ok(())
    })
}

impl Meter {
    /// `source` is the start of the pipeline up to the audio source; `setup` can adjust it once built.
    pub fn with_source(source: &str, setup: impl FnOnce(&gst::Pipeline) -> Result<()>) -> Result<Self> {
        let description = format!(
            "{source} ! audio/x-raw ! audioconvert ! audioresample \
             ! audio/x-raw,format=F32LE,rate={RATE},channels=2 \
             ! level name=lvl interval=50000000 post-messages=true \
             ! spectrum name=spec bands={FINE} threshold=-90 interval=50000000 post-messages=true message-magnitude=true \
             ! fakesink sync=false"
        );
        let pipeline = gst::parse::launch(&description)
            .context("could not build the audio test")?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow!("not a pipeline"))?;
        setup(&pipeline)?;
        let state = Arc::new(Mutex::new(State {
            peak_db: FLOOR_DB,
            rms_db: FLOOR_DB,
            bands: [FLOOR_DB as f32; BANDS],
            started: Instant::now(),
            last_sound: None,
            live: false,
            failed: None,
        }));
        let shared = state.clone();
        pipeline.bus().context("the meter has no bus")?.set_sync_handler(move |_, message| {
            match message.view() {
                gst::MessageView::Element(element) => {
                    if let Some(s) = element.structure() {
                        update(&mut lock(&shared), s);
                    }
                }
                gst::MessageView::Error(e) => {
                    lock(&shared).failed = Some(e.error().to_string());
                }
                _ => {}
            }
            gst::BusSyncReply::Drop
        });
        pipeline.set_state(gst::State::Playing).context("could not start the audio test")?;
        Ok(Self { pipeline, state })
    }

    /// The latest reading, or the reason the input could not be opened.
    pub fn reading(&self) -> Result<Reading, String> {
        let s = lock(&self.state);
        if let Some(e) = &s.failed {
            return Err(e.clone());
        }
        let since = s.last_sound.unwrap_or(s.started);
        Ok(Reading { peak_db: s.peak_db, rms_db: s.rms_db, bands: s.bands, silent_for: since.elapsed(), live: s.live })
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

fn loudest(values: &gst::glib::ValueArray) -> f64 {
    values.iter().filter_map(|v| v.get::<f64>().ok()).fold(f64::NEG_INFINITY, f64::max)
}

fn update(state: &mut State, s: &gst::StructureRef) {
    match s.name().as_str() {
        "level" => {
            let (Ok(peak), Ok(rms)) = (s.get::<gst::glib::ValueArray>("peak"), s.get::<gst::glib::ValueArray>("rms")) else {
                return;
            };
            state.live = true;
            // A little ease-out so the bar falls instead of flickering.
            let (p, r) = (loudest(&peak).max(FLOOR_DB), loudest(&rms).max(FLOOR_DB));
            state.peak_db = if p > state.peak_db { p } else { state.peak_db - (state.peak_db - p).min(2.5) };
            state.rms_db = r;
            if p > SOUND_DB {
                state.last_sound = Some(Instant::now());
            }
        }
        "spectrum" => {
            let Ok(list) = s.get::<gst::List>("magnitude") else { return };
            let fine: Vec<f32> = list.iter().filter_map(|v| v.get::<f32>().ok()).collect();
            let bars = group(&fine);
            for (slot, new) in state.bands.iter_mut().zip(bars) {
                *slot = if new > *slot { new } else { *slot - (*slot - new).min(3.0) };
            }
        }
        _ => {}
    }
}

/// Groups the fine, evenly spaced bands into bars that are even to the ear: low pitches get as much room
/// as high ones. Each bar shows its strongest fine band, as dB above `FLOOR_DB` clamped to 0.
pub fn group(fine: &[f32]) -> [f32; BANDS] {
    let mut bars = [FLOOR_DB as f32; BANDS];
    if fine.is_empty() {
        return bars;
    }
    let nyquist = f64::from(RATE) / 2.0;
    let per_band = nyquist / fine.len() as f64;
    let ratio = (nyquist / LOW_HZ).powf(1.0 / BANDS as f64);
    for (i, bar) in bars.iter_mut().enumerate() {
        let (lo, hi) = (LOW_HZ * ratio.powi(i as i32), LOW_HZ * ratio.powi(i as i32 + 1));
        let first = ((lo / per_band) as usize).min(fine.len() - 1);
        let last = ((hi / per_band).ceil() as usize).clamp(first + 1, fine.len());
        let top = fine[first..last].iter().copied().fold(f32::NEG_INFINITY, f32::max);
        *bar = top.clamp(FLOOR_DB as f32, 0.0);
    }
    bars
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: u32, volume: f64) -> Meter {
        gst::init().unwrap();
        let source = format!("audiotestsrc is-live=true wave=sine freq={frequency} volume={volume}");
        Meter::with_source(&source, |_| Ok(())).unwrap()
    }

    fn settled(meter: &Meter) -> Reading {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(50));
            if meter.reading().is_ok_and(|r| r.live) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(600));
        meter.reading().unwrap()
    }

    #[test]
    fn a_tone_shows_in_the_level_and_in_the_right_bar() {
        let reading = settled(&tone(1000, 0.5));
        // A sine at volume 0.5 peaks near -6 dB.
        assert!((-9.0..=-3.0).contains(&reading.peak_db), "peak {}", reading.peak_db);
        assert!(reading.rms_db < reading.peak_db);
        assert!(reading.silent_for < Duration::from_millis(500));
        // 1 kHz sits in this bar of the log-spaced groups.
        let expected = {
            let ratio = (f64::from(RATE) / 2.0 / LOW_HZ).powf(1.0 / BANDS as f64);
            ((1000.0_f64 / LOW_HZ).ln() / ratio.ln()) as usize
        };
        let loudest = (0..BANDS).max_by(|a, b| reading.bands[*a].total_cmp(&reading.bands[*b])).unwrap();
        assert!(loudest.abs_diff(expected) <= 1, "loudest bar {loudest}, expected about {expected}");
        assert!(reading.bands[loudest] > -30.0);
        // Far-away bars stay quiet.
        assert!(reading.bands[0] < reading.bands[loudest] - 25.0);
    }

    #[test]
    fn silence_is_noticed() {
        let reading = settled(&tone(1000, 0.0));
        assert!(reading.peak_db <= FLOOR_DB + 0.5, "peak {}", reading.peak_db);
        assert!(reading.silent_for >= Duration::from_millis(500));
    }

    #[test]
    fn pitch_groups_cover_the_range_in_order() {
        let mut fine = vec![-90.0_f32; FINE];
        // Energy only near 4 kHz (fine band 128 of 256 across 0..8 kHz).
        fine[128] = -10.0;
        let bars = group(&fine);
        let hot: Vec<usize> = (0..BANDS).filter(|i| bars[*i] > -20.0).collect();
        assert_eq!(hot.len(), 1, "{bars:?}");
        assert!(hot[0] > BANDS / 2);
        assert_eq!(group(&[]), [FLOOR_DB as f32; BANDS]);
    }
}
