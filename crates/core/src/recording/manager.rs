//! Turns settings into a running recording.

use super::{
    pipeline::{AudioInput, AudioKind, CameraInput, RecordingPlan, Rect, VideoInput},
    session::{Event, Recorder},
};
use crate::{
    audio::devices,
    capture::{self, Capture, Kind},
    config::{Quality, Settings, Source},
    encoder,
    niri::Output,
};
use anyhow::{anyhow, bail, Context, Result};
use std::os::fd::AsRawFd;

/// A selected rectangle, in logical pixels relative to its output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub output: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

fn even(v: u32) -> u32 {
    (v & !1).max(2)
}

/// Scales `native` to `height` (never up), keeping aspect and even dimensions.
fn output_size(native: (u32, u32), height: u32) -> (u32, u32) {
    let (w, h) = native;
    if height == 0 || height >= h {
        return (even(w), even(h));
    }
    let scaled = u64::from(w) * u64::from(height) / u64::from(h.max(1));
    (even(scaled as u32), even(height))
}

/// The audio inputs the settings ask for. A missing named device is an error.
pub fn audio_inputs(settings: &Settings) -> Result<Vec<AudioInput>> {
    if !settings.record_mic && !settings.record_system {
        return Ok(Vec::new());
    }
    let devices = devices::audio_devices()?;
    let mut inputs = Vec::new();
    // The default device must exist now; it is then followed if it changes.
    if settings.record_mic {
        devices::resolve(&devices.microphones, &settings.mic_device, "microphone")?;
        inputs.push(AudioInput {
            kind: AudioKind::Microphone,
            device: settings.mic_device.clone(),
        });
    }
    if settings.record_system {
        devices::resolve(&devices.outputs, &settings.system_device, "audio output")?;
        inputs.push(AudioInput {
            kind: AudioKind::System,
            device: settings.system_device.clone(),
        });
    }
    Ok(inputs)
}

fn matches_output(stream: &capture::CaptureStream, output: &Output) -> bool {
    stream.position.is_none_or(|p| p == (output.x, output.y))
        && stream
            .size
            .is_none_or(|s| s == (output.width as i32, output.height as i32))
}

/// Where the region lies within a `pixels`-sized frame of `output`.
fn region_crop(region: &Region, output: &Output, pixels: (u32, u32)) -> Result<Rect> {
    let sx = f64::from(pixels.0) / f64::from(output.width.max(1));
    let sy = f64::from(pixels.1) / f64::from(output.height.max(1));
    let x = (f64::from(region.x) * sx).round() as u32;
    let y = (f64::from(region.y) * sy).round() as u32;
    let width = (f64::from(region.width) * sx).round() as u32;
    let height = (f64::from(region.height) * sy).round() as u32;
    if x >= pixels.0 || y >= pixels.1 {
        bail!("the selected region is outside the monitor");
    }
    let width = even(width.min(pixels.0 - x));
    let height = even(height.min(pixels.1 - y));
    if width < 32 || height < 32 {
        bail!("the selected region is too small");
    }
    Ok(Rect {
        x,
        y,
        width,
        height,
    })
}

struct Video {
    inputs: Vec<VideoInput>,
    canvas: (u32, u32),
    crop: Option<Rect>,
}

/// The single stream of a capture, filling the canvas.
fn single(capture: &Capture, format: &str, crop_to: Option<(&Region, &Output)>) -> Result<Video> {
    let stream = capture.streams.first().context("no screen stream")?;
    let feed = capture::Feed::connect(capture.fd.as_raw_fd(), stream.node, format)?;
    let pixels = feed.size();
    let crop = crop_to
        .map(|(region, output)| region_crop(region, output, pixels))
        .transpose()?;
    Ok(Video {
        inputs: vec![VideoInput::Screen {
            feed,
            place: Rect {
                x: 0,
                y: 0,
                width: pixels.0,
                height: pixels.1,
            },
        }],
        canvas: pixels,
        crop,
    })
}

/// Several monitor streams arranged as in the compositor layout.
fn composed(capture: &Capture, format: &str, outputs: &[Output]) -> Result<Video> {
    if capture.streams.len() == 1 {
        return single(capture, format, None);
    }
    let fd = capture.fd.as_raw_fd();
    let mut placed = Vec::new();
    for stream in &capture.streams {
        let output = outputs
            .iter()
            .find(|o| stream.position == Some((o.x, o.y)))
            .context("could not place a shared monitor in the layout")?;
        placed.push((stream.node, output));
    }
    let scale = placed.iter().map(|(_, o)| o.scale).fold(1.0, f64::max);
    let min_x = placed.iter().map(|(_, o)| o.x).min().unwrap_or(0);
    let min_y = placed.iter().map(|(_, o)| o.y).min().unwrap_or(0);
    let px = |v: i64| (v as f64 * scale).round() as u32;
    let mut canvas = (0, 0);
    let inputs = placed
        .into_iter()
        .map(|(node, o)| {
            let place = Rect {
                x: px(i64::from(o.x - min_x)),
                y: px(i64::from(o.y - min_y)),
                width: px(i64::from(o.width)),
                height: px(i64::from(o.height)),
            };
            canvas.0 = u32::max(canvas.0, even(place.x + place.width));
            canvas.1 = u32::max(canvas.1, even(place.y + place.height));
            Ok(VideoInput::Screen {
                feed: capture::Feed::connect(fd, node, format)?,
                place,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Video {
        inputs,
        canvas,
        crop: None,
    })
}

/// Restore-token key for selections that always mean the same thing.
fn token_key(settings: &Settings, region: Option<&Region>, outputs: &[Output]) -> Option<String> {
    match settings.source {
        Source::Monitor if !settings.monitor.is_empty() => {
            Some(format!("monitor:{}", settings.monitor))
        }
        // With a single monitor there is nothing to choose.
        Source::Monitor if outputs.len() == 1 => Some(format!("monitor:{}", outputs[0].name)),
        Source::Region => region.map(|r| format!("monitor:{}", r.output)),
        Source::Display => Some("display".into()),
        Source::Monitor | Source::Window => None,
    }
}

/// A recording with its screen access granted and devices checked, ready to
/// begin. Dropping it releases the screen.
pub struct Prepared {
    plan: RecordingPlan,
    fallback: Option<&'static encoder::Encoder>,
    capture: Capture,
    source_name: &'static str,
}

impl Prepared {
    pub fn record(
        self,
        settings: &Settings,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Recorder> {
        // Named now, so the timestamp is the start of the recording.
        let destination = settings.new_file_path(self.source_name, self.plan.container.extension());
        Recorder::start(
            self.plan,
            self.fallback,
            destination,
            Some(self.capture),
            on_event,
        )
    }
}

/// [`prepare`] and record at once.
pub fn start(
    settings: &mut Settings,
    region: Option<Region>,
    on_event: impl Fn(Event) + Send + 'static,
) -> Result<Recorder> {
    prepare(settings, region)?.record(settings, on_event)
}

/// Asks for permission and sets up the screen streams. Blocks (the portal may show
/// a dialog), so run it off the UI thread. A new restore token may be stored in
/// `settings`.
pub fn prepare(settings: &mut Settings, region: Option<Region>) -> Result<Prepared> {
    settings.validate();
    // Finishing a recording needs these; learn that now, not after an hour.
    for tool in ["ffmpeg", "ffprobe"] {
        if std::process::Command::new(tool).arg("-version").output().is_err() {
            bail!("{tool} is not installed (package: ffmpeg)");
        }
    }
    // Fail on missing devices before bothering the user with a share dialog.
    let audio = audio_inputs(settings)?;
    let encoder = encoder::select(&settings.encoder, settings.container, settings.quality, settings.fps)?;

    let kind = match settings.source {
        Source::Window => Kind::Window,
        Source::Display => Kind::AllMonitors,
        Source::Monitor | Source::Region => Kind::Monitor,
    };
    let region = match settings.source {
        Source::Region => Some(region.context("select a region first")?),
        _ => None,
    };
    let outputs = match settings.source {
        Source::Window => Vec::new(),
        _ => crate::desktop::outputs()?,
    };
    let key = token_key(settings, region.as_ref(), &outputs);
    let token = key.as_ref().and_then(|k| settings.restore_tokens.get(k).cloned());
    let capture = capture::open(kind, settings.show_cursor, token)?;
    // Remember the grant even if recording then fails to start.
    if let (Some(key), Some(token)) = (&key, &capture.restore_token) {
        settings.restore_tokens.insert(key.clone(), token.clone());
    }

    let wanted = match (settings.source, &region) {
        (Source::Region, Some(r)) => Some(r.output.as_str()),
        (Source::Monitor, _) if !settings.monitor.is_empty() => Some(settings.monitor.as_str()),
        (Source::Monitor, _) if outputs.len() == 1 => Some(outputs[0].name.as_str()),
        _ => None,
    };
    let wanted = wanted
        .map(|name| {
            outputs
                .iter()
                .find(|o| o.name == name)
                .with_context(|| format!("monitor {name} is not connected"))
        })
        .transpose()?;
    if let (Some(output), Some(stream)) = (wanted, capture.streams.first()) {
        if !matches_output(stream, output) {
            if let Some(key) = &key {
                settings.restore_tokens.remove(key);
            }
            bail!(
                "a different monitor was shared; pick {} in the share dialog",
                output.name
            );
        }
    }

    if settings.source == Source::Display && capture.streams.len() != outputs.len() {
        if let Some(key) = &key {
            settings.restore_tokens.remove(key);
        }
        bail!(
            "only {} of {} monitors were shared; select all of them in the share dialog",
            capture.streams.len(),
            outputs.len()
        );
    }
    let format = if settings.quality == Quality::Lossless {
        "BGRx"
    } else {
        "NV12"
    };
    let video = match (settings.source, &region, wanted) {
        (Source::Region, Some(region), Some(output)) => {
            single(&capture, format, Some((region, output)))?
        }
        (Source::Display, ..) => composed(&capture, format, &outputs)?,
        _ => single(&capture, format, None)?,
    };
    let native = video
        .crop
        .map_or(video.canvas, |c| (c.width, c.height));
    let size = output_size(native, settings.height);

    let camera = if settings.camera {
        let cameras = devices::cameras();
        let wanted = std::path::Path::new(&settings.camera_device);
        let camera = cameras
            .iter()
            .find(|c| settings.camera_device.is_empty() || c.path == wanted)
            .ok_or_else(|| anyhow!("the camera is not connected"))?;
        Some(CameraInput {
            device: camera.path.clone(),
            corner: settings.camera_corner,
        })
    } else {
        None
    };

    let plan = RecordingPlan {
        video: video.inputs,
        canvas: video.canvas,
        crop: video.crop,
        size,
        fps: settings.fps,
        camera,
        audio,
        audio_offset_ms: settings.audio_offset_ms,
        encoder,
        quality: settings.quality,
        container: settings.container,
    };
    let source_name = match settings.source {
        Source::Display => "display",
        Source::Monitor => "monitor",
        Source::Window => "window",
        Source::Region => "region",
    };
    let fallback = encoder
        .hardware
        .then(|| encoder::software_fallback(settings.container, settings.quality))
        .flatten();
    Ok(Prepared {
        plan,
        fallback,
        capture,
        source_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output() -> Output {
        Output {
            name: "eDP-1".into(),
            description: String::new(),
            x: 0,
            y: 0,
            width: 1536,
            height: 864,
            scale: 1.25,
            refresh_hz: None,
        }
    }

    #[test]
    fn region_is_scaled_to_pixels() {
        let region = Region {
            output: "eDP-1".into(),
            x: 100,
            y: 80,
            width: 401,
            height: 200,
        };
        let crop = region_crop(&region, &output(), (1920, 1080)).map_err(|e| e.to_string());
        assert_eq!(
            crop,
            Ok(Rect {
                x: 125,
                y: 100,
                width: 500,
                height: 250
            })
        );
    }

    #[test]
    fn output_sizes_are_even_and_never_upscaled() {
        assert_eq!(output_size((1920, 1080), 720), (1280, 720));
        assert_eq!(output_size((1367, 769), 0), (1366, 768));
        assert_eq!(output_size((800, 600), 1080), (800, 600));
    }
}
