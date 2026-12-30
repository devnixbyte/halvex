//! In-app video playback: GStreamer decodes the file, the newest frame is shown as an image.

use gst::prelude::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Grows with every frame, so the GPU side knows when to upload.
    pub serial: u64,
}

pub struct Player {
    pipeline: gst::Element,
    latest: Arc<Mutex<Option<Frame>>>,
    pub frame: Option<std::sync::Arc<Frame>>,
    pub playing: bool,
    pub ended: bool,
    pub position: f64,
    pub duration: f64,
    /// While the slider is held, the position follows it rather than the video.
    pub scrubbing: bool,
    pub fullscreen: bool,
    serial: u64,
}

impl Player {
    pub fn open(path: &Path, duration: f64) -> Result<Self, String> {
        let uri = gst::glib::filename_to_uri(path, None).map_err(|e| e.to_string())?;
        let sink = gst::ElementFactory::make("appsink")
            .property("sync", true)
            .property("max-buffers", 1u32)
            .property("drop", true)
            .property("caps", gst::Caps::builder("video/x-raw").field("format", "RGBA").build())
            .build()
            .map_err(|e| e.to_string())?;
        let pipeline = gst::ElementFactory::make("playbin3")
            .property("uri", uri.as_str())
            .property("video-sink", &sink)
            .build()
            .map_err(|e| format!("playbin3: {e}"))?;

        let latest = Arc::new(Mutex::new(None));
        let slot = latest.clone();
        let appsink = sink.downcast::<gst_app::AppSink>().map_err(|_| "appsink".to_string())?;
        appsink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |s| {
                    let sample = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else { return Ok(gst::FlowSuccess::Ok) };
                    let Ok(info) = gst_video::VideoInfo::from_caps(caps) else { return Ok(gst::FlowSuccess::Ok) };
                    let Ok(map) = buffer.map_readable() else { return Ok(gst::FlowSuccess::Ok) };
                    let (w, h) = (info.width() as usize, info.height() as usize);
                    let stride = info.stride()[0] as usize;
                    let data = map.as_slice();
                    let mut pixels = Vec::with_capacity(w * h * 4);
                    for y in 0..h {
                        let Some(row) = data.get(y * stride..y * stride + w * 4) else { break };
                        pixels.extend_from_slice(row);
                    }
                    if pixels.len() == w * h * 4 {
                        *slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(Frame { width: w as u32, height: h as u32, pixels, serial: 0 });
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );

        pipeline.set_state(gst::State::Playing).map_err(|e| format!("could not start playback: {e}"))?;
        Ok(Self { pipeline, latest, frame: None, playing: true, ended: false, position: 0.0, duration, scrubbing: false, fullscreen: false, serial: 0 })
    }

    /// Takes in the newest frame, the position, and the end of the stream.
    pub fn tick(&mut self) {
        if let Some(f) = self.latest.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            self.serial += 1;
            self.frame = Some(std::sync::Arc::new(Frame { serial: self.serial, ..f }));
        }
        if let Some(bus) = self.pipeline.bus() {
            while let Some(msg) = bus.pop() {
                match msg.view() {
                    gst::MessageView::Eos(_) => {
                        self.playing = false;
                        self.ended = true;
                        let _ = self.pipeline.set_state(gst::State::Paused);
                    }
                    gst::MessageView::Error(e) => {
                        tracing::warn!("playback error: {}", e.error());
                        self.playing = false;
                        let _ = self.pipeline.set_state(gst::State::Paused);
                    }
                    _ => {}
                }
            }
        }
        if !self.scrubbing && !self.ended {
            if let Some(p) = self.pipeline.query_position::<gst::ClockTime>() {
                self.position = p.nseconds() as f64 / 1e9;
            }
        }
        if self.duration <= 0.0 {
            if let Some(d) = self.pipeline.query_duration::<gst::ClockTime>() {
                self.duration = d.nseconds() as f64 / 1e9;
            }
        }
        if self.ended {
            self.position = self.duration;
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        layershellev::request_toplevel(layershellev::ToplevelRequest::SetFullscreen(on));
    }

    pub fn toggle(&mut self) {
        if self.ended {
            self.seek(0.0);
            return;
        }
        self.playing = !self.playing;
        let _ = self.pipeline.set_state(if self.playing { gst::State::Playing } else { gst::State::Paused });
    }

    pub fn seek(&mut self, seconds: f64) {
        let seconds = seconds.clamp(0.0, self.duration.max(0.0));
        let to = gst::ClockTime::from_nseconds((seconds * 1e9) as u64);
        let _ = self.pipeline.seek_simple(gst::SeekFlags::FLUSH, to);
        self.position = seconds;
        if self.ended {
            self.ended = false;
            self.playing = true;
            let _ = self.pipeline.set_state(gst::State::Playing);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if self.fullscreen {
            layershellev::request_toplevel(layershellev::ToplevelRequest::SetFullscreen(false));
        }
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_a_file_and_reaches_the_end() {
        let Some(path) = std::env::var_os("HALVEX_TEST_VIDEO") else { return };
        gst::init().unwrap();
        let mut p = Player::open(Path::new(&path), 0.0).unwrap();
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(33));
            p.tick();
            if p.ended {
                break;
            }
        }
        assert!(p.frame.is_some(), "no frame decoded");
        assert!(p.ended, "never reached the end");
        assert!(p.duration > 0.0);
    }
}
