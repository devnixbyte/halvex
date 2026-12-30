//! Video encoder catalogue, quality presets and runtime probing.

use crate::config::{Container, Quality};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    H265,
    Vp9,
    Av1,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Encoder {
    /// GStreamer element name, also the settings identifier.
    pub id: &'static str,
    pub label: &'static str,
    pub codec: Codec,
    pub hardware: bool,
}

/// Ordered by preference within each codec.
pub const ENCODERS: &[Encoder] = &[
    enc("vah264enc", "H.264 (VA-API)", Codec::H264, true),
    enc("nvh264enc", "H.264 (NVIDIA NVENC)", Codec::H264, true),
    enc("x264enc", "H.264 (software x264)", Codec::H264, false),
    enc("vah265enc", "H.265 (VA-API)", Codec::H265, true),
    enc("nvh265enc", "H.265 (NVIDIA NVENC)", Codec::H265, true),
    enc("x265enc", "H.265 (software x265)", Codec::H265, false),
    enc("vaav1enc", "AV1 (VA-API)", Codec::Av1, true),
    enc("nvav1enc", "AV1 (NVIDIA NVENC)", Codec::Av1, true),
    enc("svtav1enc", "AV1 (software SVT-AV1)", Codec::Av1, false),
    enc("vavp9enc", "VP9 (VA-API)", Codec::Vp9, true),
    enc("vp9enc", "VP9 (software libvpx)", Codec::Vp9, false),
];

const fn enc(id: &'static str, label: &'static str, codec: Codec, hardware: bool) -> Encoder {
    Encoder {
        id,
        label,
        codec,
        hardware,
    }
}

impl Codec {
    pub fn fits(self, container: Container) -> bool {
        match container {
            Container::Webm => matches!(self, Codec::Vp9 | Codec::Av1),
            // QuickTime and transport streams carry the H.264 and H.265 that players and editors expect.
            Container::Mov | Container::Ts => matches!(self, Codec::H264 | Codec::H265),
            Container::Mp4 | Container::Mkv => true,
        }
    }
}

impl Encoder {
    /// Whether frames stay on the GPU all the way into the encoder.
    pub fn on_gpu(&self) -> bool {
        self.id.starts_with("va")
    }

    /// Elements that scale raw video into this encoder's input format, letterboxing
    /// when the aspect differs (as happens when a recorded window is resized).
    pub fn convert_chain(&self, width: u32, height: u32, quality: Quality) -> String {
        format!(
            "{} add-borders=true ! {}",
            if self.on_gpu() {
                "vapostproc"
            } else {
                "videoconvertscale n-threads=4"
            },
            self.frame_caps(width, height, quality)
        )
    }

    /// Caps of one frame as this encoder takes it.
    pub fn frame_caps(&self, width: u32, height: u32, quality: Quality) -> String {
        let (memory, format) = match (self.id, quality) {
            _ if self.on_gpu() => ("(memory:VAMemory)", "NV12"),
            ("x264enc", Quality::Lossless) => ("", "Y444"),
            ("x264enc" | "x265enc" | "svtav1enc" | "vp9enc", _) => ("", "I420"),
            _ => ("", "NV12"),
        };
        format!(
            "video/x-raw{memory},format={format},width={width},height={height},\
             pixel-aspect-ratio=1/1"
        )
    }

    /// The encoder element with its preset, followed by the stream parser.
    pub fn encode_chain(&self, quality: Quality, fps: u32, width: u32, height: u32) -> String {
        use Quality::*;
        let gop = fps * 2;
        // Quantizer per preset (lower is better).
        let qp = match quality {
            Low => 32,
            Balanced => 25,
            High => 19,
            Lossless => 0,
        };
        let head = match self.id {
            "vah264enc" | "vah265enc" => {
                let qp = qp.max(1);
                format!("{} rate-control=cqp qpi={qp} qpp={qp} key-int-max={gop}", self.id)
            }
            "vaav1enc" | "vavp9enc" => format!("{} rate-control=cqp key-int-max={gop}", self.id),
            "nvh264enc" | "nvh265enc" | "nvav1enc" => {
                format!(
                    "{} preset=p4 tune=high-quality rc-mode=constqp qp-const={qp} gop-size={gop}",
                    self.id
                )
            }
            "x264enc" => format!(
                "x264enc pass=quant quantizer={qp} speed-preset={} key-int-max={gop} rc-lookahead=10 threads=6",
                if quality == High { "faster" } else { "veryfast" }
            ),
            "x265enc" => format!("x265enc qp={qp} speed-preset=ultrafast key-int-max={gop}"),
            "svtav1enc" => {
                let crf = match quality {
                    Low => 45,
                    Balanced => 35,
                    High | Lossless => 24,
                };
                format!(
                    "svtav1enc preset=10 crf={crf} intra-period-length={gop} parameters-string=lookahead=0"
                )
            }
            "vp9enc" => {
                let factor = match quality {
                    Low => 0.05,
                    Balanced => 0.09,
                    High | Lossless => 0.16,
                };
                let bitrate = (f64::from(width * height * fps) * factor) as u32;
                format!(
                    "vp9enc deadline=1 cpu-used=6 row-mt=true threads=8 end-usage=vbr \
                     target-bitrate={bitrate} keyframe-max-dist={gop}"
                )
            }
            other => other.to_string(),
        };
        let parser = match self.codec {
            Codec::H264 => " ! h264parse",
            Codec::H265 => " ! h265parse",
            Codec::Av1 => " ! av1parse",
            Codec::Vp9 => "",
        };
        format!("{head}{parser}")
    }

    pub fn supports(&self, quality: Quality) -> bool {
        // Only x264 keeps full 4:4:4 colour here; 4:2:0 at QP 0 is not lossless.
        quality != Quality::Lossless || self.id == "x264enc"
    }

    /// Encodes a few real frames. Being installed does not mean the hardware works.
    fn probe(&self) -> bool {
        if gst::ElementFactory::find(self.id).is_none() {
            return false;
        }
        let description = format!(
            "videotestsrc num-buffers=5 ! video/x-raw,width=640,height=360,framerate=30/1 ! \
             {} ! {} ! fakesink",
            self.convert_chain(640, 360, Quality::Balanced),
            self.encode_chain(Quality::Balanced, 30, 640, 360)
        );
        let Ok(pipeline) = gst::parse::launch(&description) else {
            tracing::debug!("{}: cannot build probe pipeline", self.id);
            return false;
        };
        let ok = pipeline.set_state(gst::State::Playing).is_ok()
            && pipeline.bus().is_some_and(|bus| {
                bus.timed_pop_filtered(
                    gst::ClockTime::from_seconds(8),
                    &[gst::MessageType::Eos, gst::MessageType::Error],
                )
                .is_some_and(|m| m.type_() == gst::MessageType::Eos)
            });
        let _ = pipeline.set_state(gst::State::Null);
        ok
    }
}

/// Encoders that actually work on this machine (probed once).
pub fn available() -> &'static [&'static Encoder] {
    static AVAILABLE: OnceLock<Vec<&'static Encoder>> = OnceLock::new();
    AVAILABLE.get_or_init(|| ENCODERS.iter().filter(|e| e.probe()).collect())
}

/// The encoder to use for the chosen settings.
pub fn select(
    wanted: &str,
    container: Container,
    quality: Quality,
    fps: u32,
) -> Result<&'static Encoder> {
    pick(available(), wanted, container, quality, fps)
}

/// Above this, "Automatic" prefers other encoders over the VA-API ones. It is a cautious default from one AMD iGPU,
/// where the VA video compositor delivered 60 fps when 120 was asked for and stalled at 144; a faster GPU may do better,
/// so choosing a VA-API encoder by hand is always respected.
const VA_PATH_MAX_FPS: u32 = 60;

fn pick(
    list: &[&'static Encoder],
    wanted: &str,
    container: Container,
    quality: Quality,
    fps: u32,
) -> Result<&'static Encoder> {
    let fits = |e: &&&Encoder| e.codec.fits(container) && e.supports(quality);
    // Prefer encoders that can sustain the frame rate; use the rest only if nothing else works.
    let fast = |e: &&&Encoder| fits(e) && (fps <= VA_PATH_MAX_FPS || !e.on_gpu());
    if wanted != "auto" {
        // A choice made by hand is used whenever it fits the format and quality, whatever the frame rate.
        if let Some(e) = list.iter().filter(fits).find(|e| e.id == wanted) {
            if e.on_gpu() && fps > VA_PATH_MAX_FPS {
                tracing::info!("{wanted} was chosen by hand at {fps} fps; Automatic would have avoided it above {VA_PATH_MAX_FPS}");
            }
            return Ok(e);
        }
        tracing::warn!("encoder {wanted} is unusable with these settings; choosing automatically");
    }
    list.iter()
        .find(fast)
        .or_else(|| list.iter().find(fits))
        .copied()
        .ok_or_else(|| anyhow!("no working encoder for {container:?} at {quality:?} quality"))
}

/// A software encoder to retry with after a hardware failure.
pub fn software_fallback(container: Container, quality: Quality) -> Option<&'static Encoder> {
    available()
        .iter()
        .find(|e| !e.hardware && e.codec.fits(container) && e.supports(quality))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encoder_chosen_by_hand_is_used_even_where_automatic_would_avoid_it() {
        let all: Vec<&'static Encoder> = ENCODERS.iter().collect();
        // Automatic keeps the VA-API encoders for 60 fps and below.
        assert!(!pick(&all, "auto", Container::Mp4, Quality::Balanced, 144).unwrap().on_gpu());
        // Asked for by name, it is used at any rate, as long as it fits the format.
        assert_eq!(pick(&all, "vah264enc", Container::Mp4, Quality::Balanced, 144).unwrap().id, "vah264enc");
        assert_eq!(pick(&all, "nvh265enc", Container::Mov, Quality::High, 240).unwrap().id, "nvh265enc");
        // One that does not fit the format is replaced by one that does.
        assert!(pick(&all, "vah264enc", Container::Webm, Quality::Balanced, 60).unwrap().codec.fits(Container::Webm));
        assert!(pick(&all, "vah264enc", Container::Ts, Quality::Balanced, 60).unwrap().codec.fits(Container::Ts));
        assert!(pick(&all, "vp9enc", Container::Mov, Quality::Balanced, 60).unwrap().codec.fits(Container::Mov));
    }

    #[test]
    fn selection_respects_container_and_quality() {
        let all: Vec<&'static Encoder> = ENCODERS.iter().collect();
        assert_eq!(
            pick(&all, "auto", Container::Mp4, Quality::Balanced, 60).unwrap().id,
            "vah264enc"
        );
        assert!(!pick(&all, "auto", Container::Mp4, Quality::Balanced, 144).unwrap().on_gpu());
        assert_eq!(
            pick(&all, "auto", Container::Webm, Quality::Balanced, 60).unwrap().codec,
            Codec::Av1
        );
        assert!(pick(&all, "vah264enc", Container::Webm, Quality::Low, 60)
            .unwrap()
            .codec
            .fits(Container::Webm));
        assert_eq!(
            pick(&all, "auto", Container::Mkv, Quality::Lossless, 60).unwrap().id,
            "x264enc"
        );
        assert!(pick(&all, "auto", Container::Webm, Quality::Lossless, 60).is_err());
    }
}
