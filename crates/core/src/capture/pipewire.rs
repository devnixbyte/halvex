//! PipeWire screen streams.
//!
//! Each stream is connected exactly once per portal session: niri reuses the first
//! client's buffers on reconnection, which makes any later client fail. A [`Feed`]
//! holds that one connection and hands frames to whichever recording pipeline is
//! attached.

use anyhow::{anyhow, Context, Result};
use gst::prelude::*;
use std::{
    os::fd::RawFd,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

#[derive(Default)]
struct State {
    last: Option<gst::Sample>,
    target: Option<gst_app::AppSrc>,
    failed: Option<String>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Feed {
    pipeline: gst::Pipeline,
    shared: Arc<Shared>,
    size: (u32, u32),
}

impl std::fmt::Debug for Feed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Feed({}x{})", self.size.0, self.size.1)
    }
}

/// The frame without its timestamps, so the receiving pipeline stamps it.
fn untimed(sample: &gst::Sample) -> Option<gst::Sample> {
    let mut buffer = sample.buffer()?.copy();
    {
        let buffer = buffer.make_mut();
        buffer.set_pts(gst::ClockTime::NONE);
        buffer.set_dts(gst::ClockTime::NONE);
    }
    Some(
        gst::Sample::builder()
            .buffer(&buffer)
            .caps(&sample.caps_owned()?)
            .build(),
    )
}

fn push(target: &gst_app::AppSrc, sample: &gst::Sample) {
    if let Some(sample) = untimed(sample) {
        // Fails only while the receiving pipeline is shutting down.
        let _ = target.push_sample(&sample);
    }
}

impl Feed {
    /// Connects to `node` and waits for its first frame. `format` is the pixel
    /// format frames are converted to (`NV12`, or `BGRx` to keep full colour).
    pub fn connect(fd: RawFd, node: u32, format: &str) -> Result<Arc<Self>> {
        // The conversion also copies each frame out of the compositor's buffer pool.
        Self::from_source(
            &format!("pipewiresrc name=source fd={fd} path={node} do-timestamp=true"),
            format,
        )
    }

    /// GPU buffers are asked for first. A compositor that only hands out ordinary memory (KDE may, for
    /// instance) cannot negotiate that, so the second try takes the frames as plain pictures instead.
    fn from_source(source: &str, format: &str) -> Result<Arc<Self>> {
        match Self::open(source, format, true) {
            Ok(feed) => Ok(feed),
            Err(first) => {
                tracing::warn!("screen stream with GPU buffers failed ({first:#}); trying ordinary frames");
                Self::open(source, format, false).map_err(|second| anyhow!("{first:#}; without GPU buffers: {second:#}"))
            }
        }
    }

    fn open(source: &str, format: &str, gpu_buffers: bool) -> Result<Arc<Self>> {
        let drm = match format {
            "BGRx" => "XR24",
            _ => "NV12",
        };
        let caps = if gpu_buffers {
            format!("video/x-raw(memory:DMABuf),drm-format={drm};video/x-raw(memory:DMABuf)")
        } else {
            format!("video/x-raw,format={format}")
        };
        let pipeline = gst::parse::launch(&format!(
            "{source} ! vapostproc ! capsfilter caps=\"{caps}\" ! appsink name=sink sync=false max-buffers=2 drop=true"
        ))?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow!("not a pipeline"))?;
        let shared = Arc::new(Shared::default());
        let sink = pipeline
            .by_name("sink")
            .and_then(|e| e.downcast::<gst_app::AppSink>().ok())
            .context("feed has no sink")?;
        let on_sample = shared.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let mut state = on_sample.state();
                    if let Some(target) = &state.target {
                        push(target, &sample);
                    }
                    state.last = Some(sample);
                    on_sample.changed.notify_all();
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let bus = pipeline.bus().context("feed has no bus")?;
        let on_error = shared.clone();
        bus.set_sync_handler(move |_, message| {
            match message.view() {
                gst::MessageView::Error(e) => {
                    tracing::error!("screen stream: {} ({:?})", e.error(), e.debug());
                    on_error.state().failed = Some(e.error().to_string());
                    on_error.changed.notify_all();
                }
                // The compositor ended the stream (output unplugged, window closed).
                gst::MessageView::Eos(_) => {
                    on_error.state().failed = Some("the screen stream ended".into());
                    on_error.changed.notify_all();
                }
                _ => {}
            }
            gst::BusSyncReply::Drop
        });

        // A failure is explained by the error message handled above.
        let playing = pipeline.set_state(gst::State::Playing);
        let (state, _) = shared
            .changed
            .wait_timeout_while(shared.state(), Duration::from_secs(10), |s| {
                s.last.is_none() && s.failed.is_none() && playing.is_ok()
            })
            .unwrap_or_else(PoisonError::into_inner);
        let size = state.last.as_ref().and_then(|sample| {
            let s = sample.caps()?.structure(0)?;
            Some((
                u32::try_from(s.get::<i32>("width").ok()?).ok()?,
                u32::try_from(s.get::<i32>("height").ok()?).ok()?,
            ))
        });
        let failed = state.failed.clone();
        drop(state);
        match size {
            Some(size) => Ok(Arc::new(Self {
                pipeline,
                shared,
                size,
            })),
            None => {
                let _ = pipeline.set_state(gst::State::Null);
                Err(anyhow!(
                    "screen stream failed: {}",
                    failed.unwrap_or_else(|| "no frame arrived".into())
                ))
            }
        }
    }

    /// Frame size in pixels when the stream started.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn failure(&self) -> Option<String> {
        self.shared.state().failed.clone()
    }

    /// Sends frames to `target`, starting with the current one: an unchanging
    /// screen would otherwise send nothing.
    pub fn attach(&self, target: gst_app::AppSrc) {
        let mut state = self.shared.state();
        if let Some(sample) = &state.last {
            push(&target, sample);
        }
        state.target = Some(target);
    }

    pub fn detach(&self) {
        self.shared.state().target = None;
    }

    pub fn close(&self) {
        self.detach();
        let _ = self.pipeline.set_state(gst::State::Null);
        self.shared.state().last = None;
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a running PipeWire and a VA-API driver, so it only runs on request
    /// (`cargo test -p halvex-core -- --ignored`). A synthetic video node hands out frames in ordinary
    /// memory, the way a compositor without GPU buffers would, and the feed must still start.
    #[test]
    #[ignore]
    fn a_stream_in_ordinary_memory_is_accepted() {
        gst::init().unwrap();
        let provider = gst::parse::launch(
            "videotestsrc is-live=true ! video/x-raw,format=BGRx,width=1280,height=720,framerate=30/1 \
             ! pipewiresink mode=provide stream-properties=\"props,media.class=Video/Source,node.name=halvex-test-source\"",
        )
        .unwrap();
        provider.set_state(gst::State::Playing).unwrap();
        let mut node = None;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(250));
            let dump = std::process::Command::new("pw-dump").output().unwrap();
            let list: serde_json::Value = serde_json::from_slice(&dump.stdout).unwrap_or_default();
            node = list.as_array().and_then(|all| {
                all.iter()
                    .find(|o| o["info"]["props"]["node.name"] == "halvex-test-source")
                    .and_then(|o| o["id"].as_u64())
            });
            if node.is_some() {
                break;
            }
        }
        let node = node.expect("the test node did not appear in PipeWire");
        let feed = Feed::from_source(&format!("pipewiresrc path={node} do-timestamp=true"), "NV12");
        let _ = provider.set_state(gst::State::Null);
        assert_eq!(feed.expect("the feed did not start").size(), (1280, 720));
    }
}
