//! Builds the GStreamer graph for one recording.

use crate::{
    capture::Feed,
    config::{Container, Corner, Quality},
    encoder::Encoder,
};
use anyhow::{anyhow, Context, Result};
use gst::prelude::*;
use std::{path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub enum VideoInput {
    Screen {
        feed: Arc<Feed>,
        /// Where this stream lands on the canvas.
        place: Rect,
    },
    /// Synthetic picture, for tests.
    Test { place: Rect },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioKind {
    Microphone,
    System,
    /// Synthetic tone, for tests.
    Test,
}

#[derive(Clone, Debug)]
pub struct AudioInput {
    pub kind: AudioKind,
    /// PipeWire `node.name`.
    pub device: String,
    /// Milliseconds to hold this sound back so it lines up with the picture. An output's monitor hears the
    /// sound before the output (wireless earbuds, say) has played it, while the screen shows it after.
    pub delay_ms: u32,
}

#[derive(Clone, Debug)]
pub struct CameraInput {
    pub device: std::path::PathBuf,
    pub corner: Corner,
}

#[derive(Clone, Debug)]
pub struct RecordingPlan {
    pub video: Vec<VideoInput>,
    /// Native pixel size of the composed picture.
    pub canvas: (u32, u32),
    /// Part of the canvas to keep.
    pub crop: Option<Rect>,
    pub size: (u32, u32),
    pub fps: u32,
    pub camera: Option<CameraInput>,
    pub audio: Vec<AudioInput>,
    /// Shifts audio earlier (positive) or later (negative).
    pub audio_offset_ms: i32,
    pub encoder: &'static Encoder,
    pub quality: Quality,
    pub container: Container,
}

fn audio_bitrate(quality: Quality) -> u32 {
    match quality {
        Quality::Low => 96_000,
        Quality::Balanced => 160_000,
        Quality::High => 256_000,
        Quality::Lossless => 320_000,
    }
}

impl RecordingPlan {
    /// Where input `i` lands in the output picture.
    fn placement(&self, i: usize) -> Rect {
        let (width, height) = self.size;
        let full = Rect {
            x: 0,
            y: 0,
            width,
            height,
        };
        match self.video.get(i) {
            // A crop always fills the output (region recording has one input).
            _ if self.crop.is_some() => full,
            Some(VideoInput::Screen { place, .. } | VideoInput::Test { place }) => {
                let (cw, ch) = self.canvas;
                let sx = |v: u32| (u64::from(v) * u64::from(width) / u64::from(cw.max(1))) as u32;
                let sy = |v: u32| (u64::from(v) * u64::from(height) / u64::from(ch.max(1))) as u32;
                Rect {
                    x: sx(place.x),
                    y: sy(place.y),
                    width: (sx(place.width) & !1).max(2),
                    height: (sy(place.height) & !1).max(2),
                }
            }
            None => full,
        }
    }

    fn description(&self) -> Result<String> {
        let fps = self.fps;
        let (width, height) = self.size;
        let (canvas_w, canvas_h) = self.canvas;
        let crop = self.crop.map_or_else(String::new, |c| {
            format!(
                "videocrop left={} top={} right={} bottom={} ! ",
                c.x,
                c.y,
                canvas_w.saturating_sub(c.x + c.width),
                canvas_h.saturating_sub(c.y + c.height)
            )
        });
        let small_queue = "queue max-size-buffers=4 max-size-bytes=0 max-size-time=0";
        let leaky_queue =
            "queue max-size-buffers=2 max-size-bytes=0 max-size-time=0 leaky=downstream";

        // The compositor sets the frame rate from the clock and repeats the last
        // frame of a screen that isn't changing.
        let compositor = if self.encoder.on_gpu() {
            "vacompositor name=comp"
        } else {
            "compositor name=comp background=black ignore-inactive-pads=true"
        };
        let output = self.encoder.frame_caps(width, height, self.quality);
        let mut d = format!(
            "matroskamux name=mux offset-to-zero=true ! filesink name=out \
             {compositor} force-live=true latency=50000000 \
             ! {output},framerate={fps}/1 ! {small_queue} ! identity name=vgate ! {small_queue} \
             ! {} ! queue name=vq max-size-buffers=0 max-size-bytes=0 max-size-time=10000000000 \
             ! mux. ",
            self.encoder.encode_chain(self.quality, fps, width, height),
        );

        for (i, input) in self.video.iter().enumerate() {
            let source = match input {
                VideoInput::Screen { .. } => format!(
                    "appsrc name=v{i} is-live=true format=time do-timestamp=true \
                     max-buffers=2 leaky-type=downstream"
                ),
                VideoInput::Test { place } => format!(
                    "videotestsrc name=v{i} is-live=true \
                     ! video/x-raw,width={},height={},framerate={fps}/1",
                    place.width, place.height
                ),
            };
            // Screen frames are GPU buffers; software encoders need them downloaded.
            let import = match input {
                VideoInput::Screen { .. } if !self.encoder.on_gpu() => {
                    let format = if self.quality == Quality::Lossless {
                        "BGRx"
                    } else {
                        "NV12"
                    };
                    format!("vapostproc ! video/x-raw,format={format} ! ")
                }
                _ => String::new(),
            };
            let place = self.placement(i);
            d.push_str(&format!(
                "{source} ! {leaky_queue} ! {crop}{import}{} ! comp.sink_{i} ",
                self.encoder
                    .convert_chain(place.width, place.height, self.quality)
            ));
        }

        if let Some(camera) = &self.camera {
            if !camera
                .device
                .to_str()
                .is_some_and(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || c == '/'))
            {
                return Err(anyhow!("unsupported camera device path"));
            }
            let place = self.camera_placement(camera);
            d.push_str(&format!(
                "v4l2src name=camera device={} ! decodebin ! videoconvert ! {leaky_queue} \
                 ! {} ! comp.sink_{} ",
                camera.device.display(),
                self.encoder
                    .convert_chain(place.width, place.height, self.quality),
                self.video.len()
            ));
        }

        if !self.audio.is_empty() {
            let bitrate = audio_bitrate(self.quality);
            let encode = match self.container {
                Container::Mp4 | Container::Mov | Container::Ts => format!("avenc_aac bitrate={bitrate} ! aacparse"),
                Container::Mkv | Container::Webm => format!("opusenc bitrate={bitrate}"),
            };
            d.push_str(&format!(
                "audiomixer name=mix latency=100000000 ! audio/x-raw,rate=48000,channels=2 \
                 ! identity name=agate ! audioconvert ! {encode} \
                 ! queue max-size-buffers=0 max-size-bytes=0 max-size-time=10000000000 ! mux. "
            ));
            for (i, input) in self.audio.iter().enumerate() {
                let source = match input.kind {
                    AudioKind::Test => {
                        format!("audiotestsrc name=a{i} is-live=true volume=0.3")
                    }
                    _ => format!("pipewiresrc name=a{i} do-timestamp=true ! audio/x-raw"),
                };
                d.push_str(&format!(
                    "{source} ! queue ! audioconvert ! audioresample \
                     ! audio/x-raw,format=F32LE,rate=48000,channels=2 ! volume name=vol{i} \
                     ! level name=level{i} interval=100000000 ! mix. "
                ));
            }
        }
        Ok(d)
    }

    /// Creates the pipeline, writing Matroska to `output`.
    pub fn build(&self, output: &Path) -> Result<gst::Pipeline> {
        let description = self.description()?;
        tracing::debug!("pipeline: {description}");
        let pipeline = gst::parse::launch(&description)
            .context("could not build the recording pipeline")?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow!("not a pipeline"))?;
        let element = |name: &str| {
            pipeline
                .by_name(name)
                .with_context(|| format!("pipeline element {name} is missing"))
        };
        element("out")?.set_property(
            "location",
            output.to_str().context("the output path is not valid UTF-8")?,
        );

        // Device names are set as properties, never spliced into the description.
        for (i, input) in self.audio.iter().enumerate() {
            if input.kind == AudioKind::Test {
                continue;
            }
            let source = element(&format!("a{i}"))?;
            let mut properties = gst::Structure::builder("p")
                .field("node.name", format!("halvex-audio-{i}"));
            // A named device is pinned and its absence is an error. An empty name
            // means "the default", which should follow the user's choice.
            if !input.device.is_empty() {
                source.set_property("target-object", &input.device);
                properties = properties
                    .field("node.dont-fallback", "true")
                    .field("node.dont-reconnect", "true")
                    .field("node.dont-move", "true");
            }
            if input.kind == AudioKind::System {
                properties = properties.field("stream.capture.sink", "true");
            }
            source.set_property("stream-properties", properties.build());
        }

        self.layout(&element("comp")?)?;
        for (i, input) in self.video.iter().enumerate() {
            if let VideoInput::Screen { feed, .. } = input {
                let source = element(&format!("v{i}"))?
                    .downcast::<gst_app::AppSrc>()
                    .map_err(|_| anyhow!("video source {i} is not an appsrc"))?;
                feed.attach(source);
            }
        }
        // pipewiresrc would otherwise provide a clock that stalls if its device goes away.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        Ok(pipeline)
    }

    fn camera_placement(&self, camera: &CameraInput) -> Rect {
        let (width, height) = self.size;
        let area = Rect {
            x: 0,
            y: 0,
            width,
            height,
        };
        camera_rect(area, camera.corner)
    }

    fn layout(&self, compositor: &gst::Element) -> Result<()> {
        let inputs = self.video.len() + usize::from(self.camera.is_some());
        for i in 0..inputs {
            let pad = compositor
                .static_pad(&format!("sink_{i}"))
                .with_context(|| format!("compositor pad {i} is missing"))?;
            let place = match &self.camera {
                Some(camera) if i == self.video.len() => {
                    pad.set_property("zorder", 10u32);
                    self.camera_placement(camera)
                }
                _ => self.placement(i),
            };
            pad.set_property("xpos", place.x as i32);
            pad.set_property("ypos", place.y as i32);
            pad.set_property("width", place.width as i32);
            pad.set_property("height", place.height as i32);
        }
        Ok(())
    }
}

/// A quarter-width 16:9 box inset from the chosen corner of `area`.
pub fn camera_rect(area: Rect, corner: Corner) -> Rect {
    let width = (area.width / 4).max(16) & !1;
    let height = (width * 9 / 16).min(area.height) & !1;
    let margin = area.width / 60;
    let left = area.x + margin;
    let top = area.y + margin;
    let right = (area.x + area.width).saturating_sub(width + margin);
    let bottom = (area.y + area.height).saturating_sub(height + margin);
    let (x, y) = match corner {
        Corner::TopLeft => (left, top),
        Corner::TopRight => (right, top),
        Corner::BottomLeft => (left, bottom),
        Corner::BottomRight => (right, bottom),
    };
    Rect {
        x,
        y,
        width,
        height,
    }
}
