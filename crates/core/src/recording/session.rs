//! A running recording: startup checks, supervision, pause, mute and shutdown.

use super::{
    pause::PauseLog,
    pipeline::{AudioKind, RecordingPlan, VideoInput},
    recovery,
};
use crate::{
    capture::{Capture, Feed},
    encoder::Encoder,
    storage,
};
use anyhow::{anyhow, bail, Context, Result};
use gst::prelude::*;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    },
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub enum Event {
    /// Peak level of one audio input, in dB (at most 0).
    Level { kind: AudioKind, peak: f64 },
    Warning(String),
    /// Stopping; the file is being written out.
    Finishing,
    Finished {
        path: PathBuf,
        warnings: Vec<String>,
    },
    Failed {
        message: String,
        partial: Option<PathBuf>,
    },
}

#[derive(Default)]
struct Shared {
    pauses: Mutex<PauseLog>,
    stop: AtomicBool,
    video_frames: AtomicU64,
    /// Capture time of the first video frame: where the file begins.
    first_frame: OnceLock<u64>,
    audio_buffers: Vec<AtomicU64>,
    /// Capture time of each screen source's first frame.
    sources: Vec<OnceLock<u64>>,
    frames_kept: AtomicU64,
    /// Running time when stopping began, so draining is not counted as recording.
    ended_at: OnceLock<u64>,
}

impl Shared {
    fn pauses(&self) -> MutexGuard<'_, PauseLog> {
        self.pauses.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Recorder {
    pipeline: gst::Pipeline,
    shared: Arc<Shared>,
    plan: RecordingPlan,
    destination: PathBuf,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn running_time(pipeline: &gst::Pipeline) -> u64 {
    match (pipeline.clock(), pipeline.base_time()) {
        (Some(clock), Some(base)) => clock.time().saturating_sub(base).nseconds(),
        _ => 0,
    }
}

fn buffer_time(pad: &gst::Pad, pts: gst::ClockTime) -> u64 {
    pad.sticky_event::<gst::event::Segment>(0)
        .and_then(|e| {
            e.segment()
                .downcast_ref::<gst::ClockTime>()
                .and_then(|s| s.to_running_time(pts))
        })
        .unwrap_or(pts)
        .nseconds()
}

/// Applies the pause log to every buffer entering `element`, and drops what
/// precedes the first real picture (the compositor starts out black).
fn gate(element: &gst::Element, shared: &Arc<Shared>, video: bool, shift_ns: i64) -> Result<()> {
    let pad = element.static_pad("sink").context("gate has no pad")?;
    let shared = shared.clone();
    pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
        let Some(buffer) = info.buffer_mut() else {
            return gst::PadProbeReturn::Ok;
        };
        let Some(pts) = buffer.pts() else {
            return gst::PadProbeReturn::Ok;
        };
        let time = buffer_time(pad, pts);
        // Nothing after the moment recording ended belongs in the file, even if a
        // source that has failed keeps the rest of the pipeline from finishing.
        if shared.ended_at.get().is_some_and(|&end| time > end) {
            return gst::PadProbeReturn::Drop;
        }
        if video {
            let ready = shared
                .sources
                .iter()
                .all(|s| s.get().is_some_and(|&first| time >= first));
            if !ready {
                return gst::PadProbeReturn::Drop;
            }
            shared.first_frame.get_or_init(|| time);
        } else if !shared.first_frame.get().is_some_and(|&first| time >= first) {
            return gst::PadProbeReturn::Drop;
        }
        let offset = shared.pauses().offset(time);
        let Some(offset) = offset else {
            return gst::PadProbeReturn::Drop;
        };
        if video {
            shared.frames_kept.fetch_add(1, Ordering::Relaxed);
        }
        let first = shared.first_frame.get().copied().unwrap_or(0);
        let moved = i128::from(pts.nseconds()) - i128::from(offset) - i128::from(shift_ns);
        // Audio moved before the start of the file is trimmed.
        if moved < i128::from(first) && !video {
            return gst::PadProbeReturn::Drop;
        }
        if moved != i128::from(pts.nseconds()) {
            let buffer = buffer.make_mut();
            buffer.set_pts(gst::ClockTime::from_nseconds(moved.max(0) as u64));
        }
        gst::PadProbeReturn::Ok
    });
    Ok(())
}

/// Moves every buffer entering `element` later by `shift_ns`.
fn delay(element: &gst::Element, shift_ns: i64) -> Result<()> {
    let pad = element.static_pad("sink").context("element has no sink pad")?;
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(buffer) = info.buffer_mut() {
            if let Some(pts) = buffer.pts() {
                let buffer = buffer.make_mut();
                buffer.set_pts(pts + gst::ClockTime::from_nseconds(shift_ns.unsigned_abs()));
            }
        }
        gst::PadProbeReturn::Ok
    });
    Ok(())
}

fn count(element: &gst::Element, pad: &str, f: impl Fn() + Send + Sync + 'static) -> Result<()> {
    element
        .static_pad(pad)
        .context("element has no pad")?
        .add_probe(gst::PadProbeType::BUFFER, move |_, _| {
            f();
            gst::PadProbeReturn::Ok
        });
    Ok(())
}

fn instrument(pipeline: &gst::Pipeline, plan: &RecordingPlan, shared: &Arc<Shared>) -> Result<()> {
    let element = |name: &str| {
        pipeline
            .by_name(name)
            .with_context(|| format!("pipeline element {name} is missing"))
    };
    gate(&element("vgate")?, shared, true, 0)?;
    if !plan.audio.is_empty() {
        gate(&element("agate")?, shared, false, i64::from(plan.audio_offset_ms) * 1_000_000)?;
    }
    for (i, input) in plan.audio.iter().enumerate() {
        if input.delay_ms > 0 {
            delay(&element(&format!("vol{i}"))?, i64::from(input.delay_ms) * 1_000_000)?;
        }
    }
    let s = shared.clone();
    count(&element("vq")?, "sink", move || {
        s.video_frames.fetch_add(1, Ordering::Relaxed);
    })?;
    for i in 0..plan.audio.len() {
        let s = shared.clone();
        count(&element(&format!("a{i}"))?, "src", move || {
            s.audio_buffers[i].fetch_add(1, Ordering::Relaxed);
        })?;
    }
    let inputs = (0..plan.video.len())
        .map(|i| format!("v{i}"))
        .chain(plan.camera.as_ref().map(|_| "camera".to_string()));
    for (i, name) in inputs.enumerate() {
        let s = shared.clone();
        let pad = element(&name)?
            .static_pad("src")
            .context("video source has no pad")?;
        pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
            if let Some(pts) = info.buffer().and_then(|b| b.pts()) {
                s.sources[i].get_or_init(|| buffer_time(pad, pts));
            }
            gst::PadProbeReturn::Ok
        });
    }
    Ok(())
}

fn error_text(error: &gst::message::Error) -> String {
    let source = error
        .src()
        .map(|s| s.name().to_string())
        .unwrap_or_default();
    tracing::error!(
        "{source}: {} ({:?})",
        error.error(),
        error.debug().unwrap_or_default()
    );
    let what = match source.chars().next() {
        Some('a') if source.len() == 2 => "audio device",
        Some('v') if source.len() == 2 => "screen stream",
        Some('v') if source.starts_with("v4l2") => "camera",
        _ => return format!("{} [{source}]", error.error()),
    };
    format!("{what}: {}", error.error())
}

/// Starts the pipeline and waits until video and every requested audio input
/// deliver data, so a recording never begins with a missing track.
fn launch(plan: &RecordingPlan, partial: &Path) -> Result<(gst::Pipeline, Arc<Shared>)> {
    let pipeline = plan.build(partial)?;
    let shared = Arc::new(Shared {
        audio_buffers: plan.audio.iter().map(|_| AtomicU64::new(0)).collect(),
        sources: (0..plan.video.len() + usize::from(plan.camera.is_some()))
            .map(|_| OnceLock::new())
            .collect(),
        ..Default::default()
    });
    instrument(&pipeline, plan, &shared)?;
    let bus = pipeline.bus().context("pipeline has no bus")?;
    let result = (|| {
        let playing = pipeline.set_state(gst::State::Playing);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(message) =
                bus.timed_pop_filtered(gst::ClockTime::from_mseconds(50), &[gst::MessageType::Error])
            {
                if let gst::MessageView::Error(e) = message.view() {
                    bail!("{}", error_text(e));
                }
            }
            playing.map_err(|_| anyhow!("the recording pipeline refused to start"))?;
            let video = shared.video_frames.load(Ordering::Relaxed) > 0;
            let silent: Vec<&str> = plan
                .audio
                .iter()
                .zip(&shared.audio_buffers)
                .filter(|(_, n)| n.load(Ordering::Relaxed) == 0)
                .map(|(a, _)| a.device.as_str())
                .collect();
            if video && silent.is_empty() {
                return Ok(());
            }
            if Instant::now() > deadline {
                if !video {
                    bail!("no video arrived from the screen");
                }
                bail!("no audio arrived from {}", silent.join(", "));
            }
        }
    })();
    match result {
        Ok(()) => Ok((pipeline, shared)),
        Err(e) => {
            let _ = pipeline.set_state(gst::State::Null);
            let _ = std::fs::remove_file(partial);
            Err(e)
        }
    }
}

impl Recorder {
    /// Records `plan` into `destination`. `on_event` is called from a worker thread.
    /// `fallback` is tried if the plan's hardware encoder fails to start.
    pub fn start(
        plan: RecordingPlan,
        fallback: Option<&'static Encoder>,
        destination: PathBuf,
        capture: Option<Capture>,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Self> {
        let mut plan = plan;
        let mut capture = capture;
        let result = Self::start_with(&mut plan, fallback, destination, &mut capture, on_event);
        if result.is_err() {
            // Stream connections must go before the portal session that granted them.
            for feed in feeds(&plan) {
                feed.close();
            }
            drop(capture);
        }
        result
    }

    fn start_with(
        plan: &mut RecordingPlan,
        fallback: Option<&'static Encoder>,
        destination: PathBuf,
        capture: &mut Option<Capture>,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Self> {
        let dir = destination.parent().context("invalid output path")?;
        std::fs::create_dir_all(dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        if storage::free_bytes(dir).is_some_and(|b| b < storage::MIN_FREE_BYTES) {
            bail!("not enough free disk space in {}", dir.display());
        }
        let partial = recovery::partial_path(&destination);
        let mut startup_warning = None;
        let (pipeline, shared) = match launch(plan, &partial) {
            Ok(launched) => launched,
            Err(e) => {
                let blames_encoder = e.to_string().contains(plan.encoder.id);
                let Some(fallback) = fallback.filter(|_| blames_encoder) else {
                    return Err(e);
                };
                tracing::warn!("{} failed to start: {e}", plan.encoder.id);
                startup_warning = Some(format!(
                    "{} failed, using {} instead",
                    plan.encoder.label, fallback.label
                ));
                plan.encoder = fallback;
                launch(plan, &partial)?
            }
        };
        let supervisor = Supervisor {
            pipeline: pipeline.clone(),
            shared: shared.clone(),
            plan: plan.clone(),
            partial,
            destination: destination.clone(),
            capture: capture.take(),
        };
        let thread = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || {
                if let Some(warning) = startup_warning {
                    on_event(Event::Warning(warning));
                }
                supervisor.run(on_event);
            })?;
        Ok(Self {
            pipeline,
            shared,
            plan: plan.clone(),
            destination,
            thread: Some(thread),
        })
    }

    pub fn plan(&self) -> &RecordingPlan {
        &self.plan
    }

    pub fn destination(&self) -> &Path {
        &self.destination
    }

    pub fn pause(&self) {
        let now = running_time(&self.pipeline);
        self.shared.pauses().pause(now);
    }

    pub fn resume(&self) {
        let now = running_time(&self.pipeline);
        self.shared.pauses().resume(now);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.pauses().is_paused()
    }

    /// Length of the recording so far, excluding pauses.
    pub fn elapsed(&self) -> Duration {
        let now = running_time(&self.pipeline);
        let paused = self.shared.pauses().total(now);
        let start = self.shared.first_frame.get().copied().unwrap_or(now);
        Duration::from_nanos(now.saturating_sub(start).saturating_sub(paused))
    }

    /// Mutes one input in the recording. Returns false if it isn't being recorded.
    pub fn set_muted(&self, kind: AudioKind, muted: bool) -> bool {
        let mut found = false;
        for (i, input) in self.plan.audio.iter().enumerate() {
            if input.kind == kind {
                if let Some(volume) = self.pipeline.by_name(&format!("vol{i}")) {
                    volume.set_property("mute", muted);
                    found = true;
                }
            }
        }
        found
    }

    /// Asks the recording to finish; `Event::Finished` follows.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }

    /// Blocks until the file is written. Used when the application quits.
    pub fn wait(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
        self.wait();
    }
}

fn feeds(plan: &RecordingPlan) -> impl Iterator<Item = &Feed> {
    plan.video.iter().filter_map(|v| match v {
        VideoInput::Screen { feed, .. } => Some(feed.as_ref()),
        VideoInput::Test { .. } => None,
    })
}

struct Supervisor {
    pipeline: gst::Pipeline,
    shared: Arc<Shared>,
    plan: RecordingPlan,
    partial: PathBuf,
    destination: PathBuf,
    capture: Option<Capture>,
}

/// Per-input health bookkeeping.
struct Health {
    buffers: u64,
    seen: Instant,
    heard: bool,
    warned_stalled: bool,
    warned_silent: bool,
}

impl Supervisor {
    fn run(self, on_event: impl Fn(Event)) {
        let mut warnings = Vec::new();
        let failure = self.watch(&on_event, &mut warnings);
        let recorded = self.recorded_nanos();
        on_event(Event::Finishing);
        let _ = self.pipeline.set_state(gst::State::Null);
        // Stream connections go before the portal session that granted them.
        for feed in feeds(&self.plan) {
            feed.close();
        }
        drop(self.capture);
        let frames = self.shared.frames_kept.load(Ordering::Relaxed);
        let expected = recorded.saturating_mul(u64::from(self.plan.fps)) / 1_000_000_000;
        if frames < expected.saturating_mul(9) / 10 {
            warnings.push(format!(
                "Only {frames} of about {expected} frames were recorded; \
                 try a lower frame rate or resolution"
            ));
        }
        if let Some(failure) = &failure {
            warnings.push(format!("The recording ended early: {failure}"));
        }
        let expect_audio = Some(!self.plan.audio.is_empty());
        match recovery::finalize(&self.partial, &self.destination, expect_audio) {
            Ok(()) => on_event(Event::Finished {
                path: self.destination,
                warnings,
            }),
            Err(e) => on_event(Event::Failed {
                message: failure.map_or_else(|| e.to_string(), |f| format!("{f}. {e}")),
                partial: self.partial.exists().then_some(self.partial),
            }),
        }
    }

    /// Length of the file as it should be.
    fn recorded_nanos(&self) -> u64 {
        let now = self
            .shared
            .ended_at
            .get()
            .copied()
            .unwrap_or_else(|| running_time(&self.pipeline));
        let paused = self.shared.pauses().total(now);
        let start = self.shared.first_frame.get().copied().unwrap_or(now);
        now.saturating_sub(start).saturating_sub(paused)
    }

    /// Pumps the bus until end of stream. Returns the reason if it ended badly.
    fn watch(&self, on_event: &impl Fn(Event), warnings: &mut Vec<String>) -> Option<String> {
        let Some(bus) = self.pipeline.bus() else {
            return Some("the pipeline has no message bus".into());
        };
        let start = Instant::now();
        let mut health: Vec<Health> = self
            .plan
            .audio
            .iter()
            .map(|_| Health {
                buffers: 0,
                seen: Instant::now(),
                heard: false,
                warned_stalled: false,
                warned_silent: false,
            })
            .collect();
        let mut stop_deadline = None;
        let mut failure: Option<String> = None;
        let mut next_check = Instant::now();
        // Audio devices can vanish for a moment, e.g. a Bluetooth headset changing mode when
        // its microphone opens. A failed audio source is restarted a few times before
        // the recording gives up on it.
        let mut retries = vec![0u32; self.plan.audio.len()];
        let mut restarts: Vec<(String, Instant)> = Vec::new();
        let mut warn = |text: String| {
            tracing::warn!("{text}");
            on_event(Event::Warning(text.clone()));
            warnings.push(text);
        };
        loop {
            if stop_deadline.is_none() && self.shared.stop.load(Ordering::SeqCst) {
                let _ = self.shared.ended_at.set(running_time(&self.pipeline));
                self.pipeline.send_event(gst::event::Eos::new());
                stop_deadline = Some(Instant::now() + Duration::from_secs(15));
            }
            if stop_deadline.is_some_and(|d| Instant::now() > d) {
                return failure.or_else(|| Some("the encoder did not finish in time".into()));
            }
            let due: Vec<String> = restarts
                .iter()
                .filter(|(_, at)| Instant::now() >= *at)
                .map(|(name, _)| name.clone())
                .collect();
            restarts.retain(|(_, at)| Instant::now() < *at);
            for name in due {
                if let Some(element) = self.pipeline.by_name(&name) {
                    // A source that cannot start again reports through the bus, which counts as another try.
                    let _ = element.sync_state_with_parent();
                }
            }
            if let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(50)) {
                match message.view() {
                    gst::MessageView::Eos(_) => return failure,
                    gst::MessageView::Error(e) => {
                        let text = error_text(e);
                        let source = message.src().map(|s| s.name().to_string()).unwrap_or_default();
                        let audio_index = source
                            .strip_prefix('a')
                            .and_then(|n| n.parse::<usize>().ok())
                            .filter(|i| *i < retries.len());
                        if let Some(i) = audio_index.filter(|&i| stop_deadline.is_none() && retries[i] < 8) {
                            retries[i] += 1;
                            tracing::warn!("audio source {source} failed ({text}); restart {} of 8", retries[i]);
                            if retries[i] == 1 {
                                warn(format!(
                                    "The {} was interrupted. Trying to reconnect.",
                                    match self.plan.audio[i].kind {
                                        AudioKind::Microphone => "microphone",
                                        _ => "system audio",
                                    }
                                ));
                            }
                            if let Some(element) = self.pipeline.by_name(&source) {
                                let _ = element.set_state(gst::State::Null);
                                restarts.push((source, Instant::now() + Duration::from_millis(1000)));
                            }
                            continue;
                        }
                        // Without the muxer or file there is nothing left to drain into.
                        let fatal = ["out", "mux", "vq"].contains(&source.as_str())
                            || source.starts_with("matroska")
                            || source.starts_with("filesink");
                        if fatal || stop_deadline.is_some() {
                            return Some(failure.unwrap_or(text));
                        }
                        // Any other source failing: keep what was encoded so far.
                        failure = Some(text);
                        let _ = self.shared.ended_at.set(running_time(&self.pipeline));
                        self.pipeline.send_event(gst::event::Eos::new());
                        stop_deadline = Some(Instant::now() + Duration::from_secs(3));
                    }
                    gst::MessageView::Warning(w) => tracing::debug!("{}", w.error()),
                    gst::MessageView::Element(element) => {
                        let index = message
                            .src()
                            .and_then(|s| s.name().strip_prefix("level")?.parse::<usize>().ok());
                        if let Some((i, peak)) = index.zip(element.structure().and_then(level)) {
                            if let (Some(input), Some(h)) = (self.plan.audio.get(i), health.get_mut(i))
                            {
                                h.heard |= peak > -90.0;
                                on_event(Event::Level {
                                    kind: input.kind,
                                    peak,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
            if Instant::now() < next_check || stop_deadline.is_some() {
                continue;
            }
            next_check = Instant::now() + Duration::from_secs(1);
            if let Some(failure) = feeds(&self.plan).find_map(|f| f.failure()) {
                warn(format!("The screen stream was lost: {failure}"));
                self.shared.stop.store(true, Ordering::SeqCst);
            }
            if self.capture.as_ref().is_some_and(Capture::has_ended) {
                warn("Screen sharing was stopped by the system".into());
                self.shared.stop.store(true, Ordering::SeqCst);
            }
            // The remux needs about as much room as the recording itself.
            let written = std::fs::metadata(&self.partial).map_or(0, |m| m.len());
            if self
                .destination
                .parent()
                .and_then(storage::free_bytes)
                .is_some_and(|b| b < storage::MIN_FREE_BYTES + written + written / 10)
            {
                warn("Disk is almost full; stopping".into());
                self.shared.stop.store(true, Ordering::SeqCst);
            }
            for (i, (input, h)) in self.plan.audio.iter().zip(&mut health).enumerate() {
                let name = match input.kind {
                    AudioKind::Microphone => "The microphone",
                    AudioKind::System => "System audio",
                    AudioKind::Test => "The test tone",
                };
                let buffers = self.shared.audio_buffers[i].load(Ordering::Relaxed);
                if buffers != h.buffers {
                    h.buffers = buffers;
                    h.seen = Instant::now();
                } else if h.seen.elapsed() > Duration::from_secs(3) && !h.warned_stalled {
                    h.warned_stalled = true;
                    warn(format!("{name} stopped delivering audio"));
                }
                // A silent microphone usually means a mute switch; silent system
                // audio is normal when nothing plays.
                if input.kind == AudioKind::Microphone
                    && !h.heard
                    && !h.warned_silent
                    && start.elapsed() > Duration::from_secs(4)
                {
                    h.warned_silent = true;
                    warn(format!("{name} is completely silent. Is it muted?"));
                }
            }
        }
    }
}

/// Loudest channel from a `level` element message.
fn level(structure: &gst::StructureRef) -> Option<f64> {
    if structure.name() != "level" {
        return None;
    }
    let peaks = structure.get::<gst::glib::ValueArray>("peak").ok()?;
    Some(
        peaks
            .iter()
            .filter_map(|v| v.get::<f64>().ok())
            .fold(f64::NEG_INFINITY, f64::max),
    )
}
