//! Command-line harness for the recording engine.
//!
//! rec <test|monitor|window|region|display> <seconds> <out-dir> [options]
//!   --mic --system --no-audio --tone --tone-delay MS  --pause A:B  --mute A:B  --format mp4|mkv|webm
//!   --encoder ID --quality low|balanced|high|lossless --fps N --height N
//!   --region OUTPUT,X,Y,W,H --mic-device NAME --system-device NAME --camera
//!   --token-file PATH

use halvex_core::{
    config::{Container, Quality, Settings, Source},
    encoder,
    recording::{self, AudioInput, AudioKind, Event, RecordingPlan, Recorder, Rect, VideoInput},
};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

fn range(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    gst::init()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "test".into());
    let seconds: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(3.0);
    let mut s = Settings {
        output_dir: PathBuf::from(args.get(2).cloned().unwrap_or_else(|| "/tmp/halvex".into())),
        record_system: false,
        filename_template: "{source} {time}".into(),
        ..Default::default()
    };
    let (mut pause, mut mute, mut region, mut tone, mut token_file, mut tone_delay) = (None, None, None, false, None, 0u32);
    let mut rest = args.iter().skip(3);
    while let Some(flag) = rest.next() {
        let mut value = || rest.next().cloned().unwrap_or_default();
        match flag.as_str() {
            "--mic" => s.record_mic = true,
            "--system" => s.record_system = true,
            "--tone" => tone = true,
            "--tone-delay" => tone_delay = value().parse()?,
            "--camera" => s.camera = true,
            "--pause" => pause = range(&value()),
            "--mute" => mute = range(&value()),
            "--audio-offset" => s.audio_offset_ms = value().parse()?,
            "--fps" => s.fps = value().parse()?,
            "--height" => s.height = value().parse()?,
            "--encoder" => s.encoder = value(),
            "--mic-device" => s.mic_device = value(),
            "--system-device" => s.system_device = value(),
            "--monitor" => s.monitor = value(),
            "--token-file" => token_file = Some(PathBuf::from(value())),
            "--format" => {
                s.container = match value().as_str() {
                    "mkv" => Container::Mkv,
                    "webm" => Container::Webm,
                    _ => Container::Mp4,
                }
            }
            "--quality" => {
                s.quality = match value().as_str() {
                    "low" => Quality::Low,
                    "high" => Quality::High,
                    "lossless" => Quality::Lossless,
                    _ => Quality::Balanced,
                }
            }
            "--region" => {
                let v = value();
                let p: Vec<&str> = v.split(',').collect();
                anyhow::ensure!(p.len() == 5, "--region OUTPUT,X,Y,W,H");
                region = Some(recording::Region {
                    output: p[0].into(),
                    x: p[1].parse()?,
                    y: p[2].parse()?,
                    width: p[3].parse()?,
                    height: p[4].parse()?,
                });
            }
            other => anyhow::bail!("unknown option {other}"),
        }
    }
    s.source = match mode.as_str() {
        "window" => Source::Window,
        "region" => Source::Region,
        "display" => Source::Display,
        _ => Source::Monitor,
    };
    if let Some(path) = &token_file {
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    s.restore_tokens.insert(k.into(), v.into());
                }
            }
        }
    }

    let (tx, rx) = mpsc::channel();
    let on_event = move |e| {
        let _ = tx.send(e);
    };
    let started = Instant::now();
    let recorder = if mode == "test" {
        let encoder = encoder::select(&s.encoder, s.container, s.quality, s.fps)?;
        let mut audio = recording::audio_inputs(&s)?;
        if tone {
            audio.push(AudioInput {
                kind: AudioKind::Test,
                device: "tone".into(),
                delay_ms: tone_delay,
            });
        }
        let place = Rect {
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
        };
        let plan = RecordingPlan {
            video: vec![VideoInput::Test { place }],
            canvas: (1280, 720),
            crop: None,
            size: (1280, 720),
            fps: s.fps,
            camera: None,
            audio,
            audio_offset_ms: s.audio_offset_ms,
            encoder,
            quality: s.quality,
            container: s.container,
        };
        let destination = s.new_file_path("test", s.container.extension());
        Recorder::start(plan, None, destination, None, on_event)?
    } else {
        let result = recording::start(&mut s, region, on_event);
        if let Some(path) = &token_file {
            let text: String = s
                .restore_tokens
                .iter()
                .map(|(k, v)| format!("{k}={v}\n"))
                .collect();
            std::fs::write(path, text)?;
        }
        result?
    };
    let plan = recorder.plan();
    println!(
        "started in {:.1}s: {} {}x{} canvas {:?} crop {:?} audio {:?}",
        started.elapsed().as_secs_f32(),
        plan.encoder.id,
        plan.size.0,
        plan.size.1,
        plan.canvas,
        plan.crop,
        plan.audio.iter().map(|a| &a.device).collect::<Vec<_>>()
    );

    let begin = Instant::now();
    let mut peaks = std::collections::BTreeMap::new();
    let mut stopped = false;
    let mut elapsed = Duration::ZERO;
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(Event::Level { kind, peak }) => {
                let best = peaks.entry(format!("{kind:?}")).or_insert(f64::NEG_INFINITY);
                *best = best.max(peak);
            }
            Ok(Event::Warning(w)) => println!("warning: {w}"),
            Ok(Event::Finishing) => {}
            Ok(Event::Finished { path, warnings }) => {
                println!("finished: {}", path.display());
                println!("recorded length {:.2}s, peaks(dB) {peaks:?}", elapsed.as_secs_f64());
                println!("warnings: {warnings:?}");
                return Ok(());
            }
            Ok(Event::Failed { message, partial }) => {
                anyhow::bail!("failed: {message} (partial: {partial:?})")
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(e) => return Err(e.into()),
        }
        let t = begin.elapsed().as_secs_f64();
        if let Some((a, b)) = pause {
            if t >= a && t < b && !recorder.is_paused() {
                recorder.pause();
            } else if t >= b && recorder.is_paused() {
                recorder.resume();
            }
        }
        if let Some((a, b)) = mute {
            recorder.set_muted(AudioKind::System, t >= a && t < b);
            recorder.set_muted(AudioKind::Test, t >= a && t < b);
        }
        if t >= seconds && !stopped {
            stopped = true;
            elapsed = recorder.elapsed();
            recorder.stop();
        }
    }
}
