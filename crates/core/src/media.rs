//! Editing and exporting a finished recording with `ffmpeg`: cut a piece out, make a GIF, make a smaller
//! copy, or change the container. The original is never touched; every result is a new file next to it.

use crate::{config::Container, storage::MediaInfo};
use anyhow::{anyhow, bail, Context, Result};
use std::{
    ffi::OsString,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

/// How small a compressed copy should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Squeeze {
    Small,
    Balanced,
    High,
}

impl Squeeze {
    pub const ALL: [Squeeze; 3] = [Squeeze::Small, Squeeze::Balanced, Squeeze::High];

    pub fn label(self) -> &'static str {
        match self {
            Squeeze::Small => "Smallest file",
            Squeeze::Balanced => "Balanced",
            Squeeze::High => "Best quality",
        }
    }

    /// The constant-quality value (higher is smaller) for H.264/H.265 and for VP9.
    fn crf(self, webm: bool) -> u32 {
        match (self, webm) {
            (Squeeze::Small, false) => 31,
            (Squeeze::Balanced, false) => 26,
            (Squeeze::High, false) => 21,
            (Squeeze::Small, true) => 42,
            (Squeeze::Balanced, true) => 36,
            (Squeeze::High, true) => 30,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// Keep `start..end` (seconds). `exact` re-encodes so the cut is on the frame; otherwise the streams are
    /// copied, which is instant but starts at the nearest earlier key frame.
    Trim { start: f64, end: f64, exact: bool },
    Gif { start: f64, end: f64, fps: u32, width: u32 },
    /// A smaller copy; `max_height` 0 keeps the size, and a picture is never made larger.
    Compress { squeeze: Squeeze, max_height: u32, container: Container },
    /// The same picture in another container, copying the streams when the new one can hold them.
    Convert { container: Container },
}

impl Job {
    /// Words for the output file name: `Name (trimmed).mp4`.
    fn suffix(&self) -> &'static str {
        match self {
            Job::Trim { .. } => "trimmed",
            Job::Gif { .. } => "gif",
            Job::Compress { .. } => "compressed",
            Job::Convert { .. } => "converted",
        }
    }
}

/// What will be run: the arguments, the file that will appear, and the length of the result (for progress).
#[derive(Clone, Debug)]
pub struct Plan {
    pub args: Vec<OsString>,
    pub output: PathBuf,
    /// Where ffmpeg writes until it is done.
    pub working: PathBuf,
    pub seconds: f64,
}

fn arg(a: impl Into<OsString>) -> OsString {
    a.into()
}

/// A file name next to `source` that does not exist yet: `Name (suffix).ext`, then `Name (suffix 2).ext`.
pub fn unique_output(source: &Path, suffix: &str, extension: &str) -> PathBuf {
    let stem = source.file_stem().map_or_else(|| "recording".to_string(), |s| s.to_string_lossy().into_owned());
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let mut n = 1;
    loop {
        let tag = if n == 1 { suffix.to_string() } else { format!("{suffix} {n}") };
        let candidate = dir.join(format!("{stem} ({tag}).{extension}"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

fn container_of(path: &Path) -> Container {
    path.extension().and_then(|e| e.to_str()).and_then(Container::from_extension).unwrap_or(Container::Mp4)
}

/// Whether a video codec can be copied into a container as it is.
fn can_copy(codec: &str, container: Container) -> bool {
    match container {
        Container::Mkv => true,
        Container::Mp4 | Container::Mov => matches!(codec, "h264" | "hevc" | "av1"),
        Container::Ts => matches!(codec, "h264" | "hevc"),
        Container::Webm => matches!(codec, "vp9" | "av1" | "vp8"),
    }
}

/// The codecs a container is encoded with when the picture has to be made again.
fn codecs(container: Container, crf: u32) -> Vec<OsString> {
    match container {
        Container::Webm => ["-c:v", "libvpx-vp9", "-b:v", "0", "-row-mt", "1", "-cpu-used", "4", "-crf"]
            .iter()
            .map(|s| arg(*s))
            .chain([arg(crf.to_string()), arg("-c:a"), arg("libopus"), arg("-b:a"), arg("96k")])
            .collect(),
        Container::Mp4 | Container::Mkv | Container::Mov | Container::Ts => ["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-crf"]
            .iter()
            .map(|s| arg(*s))
            .chain([arg(crf.to_string()), arg("-c:a"), arg("aac"), arg("-b:a"), arg("128k")])
            .collect(),
    }
}

fn clamp_range(start: f64, end: f64, total: f64) -> Result<(f64, f64)> {
    let start = start.max(0.0);
    let end = if total > 0.0 { end.min(total) } else { end };
    if end - start < 0.2 {
        bail!("the piece to keep is too short; move the end marker after the start");
    }
    Ok((start, end))
}

pub fn plan(source: &Path, job: &Job, info: &MediaInfo) -> Result<Plan> {
    let mut args: Vec<OsString> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-progress", "pipe:1", "-nostats"]
        .iter()
        .map(|s| arg(*s))
        .collect();
    let input = |start: Option<f64>, length: Option<f64>, args: &mut Vec<OsString>| {
        if let Some(start) = start {
            args.extend([arg("-ss"), arg(format!("{start:.3}"))]);
        }
        args.extend([arg("-i"), source.as_os_str().to_owned()]);
        if let Some(length) = length {
            args.extend([arg("-t"), arg(format!("{length:.3}"))]);
        }
    };
    let (output, seconds) = match job {
        Job::Trim { start, end, exact } => {
            let (start, end) = clamp_range(*start, *end, info.seconds)?;
            let container = container_of(source);
            input(Some(start), Some(end - start), &mut args);
            if *exact {
                args.extend(codecs(container, Squeeze::High.crf(container == Container::Webm)));
            } else {
                args.extend([arg("-c"), arg("copy"), arg("-avoid_negative_ts"), arg("make_zero")]);
            }
            (unique_output(source, job.suffix(), container.extension()), end - start)
        }
        Job::Gif { start, end, fps, width } => {
            let (start, end) = clamp_range(*start, *end, info.seconds)?;
            input(Some(start), Some(end - start), &mut args);
            // One palette made from the whole clip gives a far better picture than the default colours.
            let filter = format!(
                "fps={fps},scale={width}:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5"
            );
            args.extend([arg("-an"), arg("-vf"), arg(filter), arg("-loop"), arg("0")]);
            (unique_output(source, job.suffix(), "gif"), end - start)
        }
        Job::Compress { squeeze, max_height, container } => {
            input(None, None, &mut args);
            if *max_height > 0 && (info.height == 0 || info.height > *max_height) {
                args.extend([arg("-vf"), arg(format!("scale=-2:'min({max_height},ih)'"))]);
            }
            args.extend(codecs(*container, squeeze.crf(*container == Container::Webm)));
            if matches!(*container, Container::Mp4 | Container::Mov) {
                args.extend([arg("-movflags"), arg("+faststart")]);
            }
            (unique_output(source, job.suffix(), container.extension()), info.seconds)
        }
        Job::Convert { container } => {
            input(None, None, &mut args);
            if can_copy(&info.video_codec, *container) && *container != Container::Webm {
                args.extend([arg("-c"), arg("copy")]);
                // Apple players reject the default hev1 tag.
                if info.video_codec == "hevc" && matches!(*container, Container::Mp4 | Container::Mov) {
                    args.extend([arg("-tag:v"), arg("hvc1")]);
                }
            } else {
                args.extend(codecs(*container, Squeeze::High.crf(*container == Container::Webm)));
            }
            if matches!(*container, Container::Mp4 | Container::Mov) {
                args.extend([arg("-movflags"), arg("+faststart")]);
            }
            (unique_output(source, job.suffix(), container.extension()), info.seconds)
        }
    };
    let extension = output.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let working = output.with_file_name(format!(
        "{}.writing.{extension}",
        output.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned())
    ));
    args.push(working.as_os_str().to_owned());
    Ok(Plan { args, output, working, seconds })
}

/// One frame of `path` at `at` seconds, as a small picture kept in the cache folder.
pub fn frame_at(path: &Path, at: f64) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let dir = dirs::cache_dir()?.join("halvex/frames");
    std::fs::create_dir_all(&dir).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (path, (at * 1000.0) as i64, std::fs::metadata(path).ok()?.len()).hash(&mut hasher);
    let target = dir.join(format!("{:016x}.jpg", hasher.finish()));
    if target.exists() {
        return Some(target);
    }
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss", &format!("{at:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=320:180:force_original_aspect_ratio=decrease"])
        .arg(&target)
        .status()
        .ok()?
        .success();
    (ok && target.exists()).then_some(target)
}

/// How far along ffmpeg is, from one line of its `-progress` output (`out_time_us=1234567`).
pub fn progress_from(line: &str, seconds: f64) -> Option<f32> {
    let value = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms="))?;
    let micros: f64 = value.trim().parse().ok()?;
    (seconds > 0.0).then(|| (micros / 1_000_000.0 / seconds).clamp(0.0, 1.0) as f32)
}

/// Runs the plan. `progress` is called with 0..1; setting `cancel` stops it and removes the partial file.
pub fn run(plan: &Plan, mut progress: impl FnMut(f32), cancel: &AtomicBool) -> Result<PathBuf> {
    let mut child = Command::new("ffmpeg")
        .args(&plan.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run ffmpeg (is it installed?)")?;
    let stdout = child.stdout.take().context("no output from ffmpeg")?;
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut e) = stderr {
            let _ = std::io::Read::read_to_string(&mut e, &mut text);
        }
        text
    });
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&plan.working);
            bail!("cancelled");
        }
        if let Some(p) = progress_from(&line, plan.seconds) {
            progress(p);
        }
    }
    let status = child.wait()?;
    let errors = errors.join().unwrap_or_default();
    if !status.success() || !plan.working.metadata().is_ok_and(|m| m.len() > 0) {
        let _ = std::fs::remove_file(&plan.working);
        return Err(anyhow!("ffmpeg failed: {}", errors.trim().lines().last().unwrap_or("no message")));
    }
    std::fs::rename(&plan.working, &plan.output).context("could not save the result")?;
    progress(1.0);
    Ok(plan.output.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::probe;
    use std::sync::atomic::AtomicBool;

    fn have_ffmpeg() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success())
    }

    /// A 6 second test clip with a key frame every second, so cuts land where they are expected.
    fn clip(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=duration=6:size=640x360:rate=30", "-f", "lavfi", "-i", "sine=duration=6"])
            .args(["-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        path
    }

    fn make(source: &Path, job: &Job) -> PathBuf {
        let info = probe(source).unwrap();
        let plan = plan(source, job, &info).unwrap();
        run(&plan, |_| {}, &AtomicBool::new(false)).unwrap()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("halvex-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_never_overwrite() {
        let dir = scratch("names");
        let source = dir.join("Take.mp4");
        assert_eq!(unique_output(&source, "trimmed", "mp4"), dir.join("Take (trimmed).mp4"));
        std::fs::write(dir.join("Take (trimmed).mp4"), b"x").unwrap();
        assert_eq!(unique_output(&source, "trimmed", "mp4"), dir.join("Take (trimmed 2).mp4"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn progress_lines_become_fractions() {
        assert_eq!(progress_from("out_time_us=2500000", 10.0), Some(0.25));
        assert_eq!(progress_from("out_time_us=99000000", 10.0), Some(1.0));
        assert_eq!(progress_from("frame=12", 10.0), None);
        assert_eq!(progress_from("out_time_us=1", 0.0), None);
    }

    #[test]
    fn a_bad_range_is_refused_before_anything_runs() {
        let info = MediaInfo { seconds: 6.0, ..Default::default() };
        let job = Job::Trim { start: 3.0, end: 3.05, exact: false };
        assert!(plan(Path::new("a.mp4"), &job, &info).is_err());
        let job = Job::Trim { start: 5.0, end: 99.0, exact: false };
        let p = plan(Path::new("a.mp4"), &job, &info).unwrap();
        assert!((p.seconds - 1.0).abs() < 1e-9, "the end is held to the length of the clip");
    }

    #[test]
    fn a_frame_is_cut_out_and_reused() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("frame");
        let source = clip(&dir, "Take.mp4");
        let a = frame_at(&source, 2.0).expect("a frame");
        assert!(a.metadata().unwrap().len() > 500);
        assert_eq!(frame_at(&source, 2.0), Some(a.clone()), "the same frame is kept, not made again");
        assert_ne!(frame_at(&source, 4.0), Some(a));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_fast_trim_keeps_the_piece_and_leaves_the_original() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("trim");
        let source = clip(&dir, "Take.mp4");
        let before = std::fs::metadata(&source).unwrap().len();
        let out = make(&source, &Job::Trim { start: 1.0, end: 4.0, exact: false });
        assert_eq!(out, dir.join("Take (trimmed).mp4"));
        let seconds = probe(&out).unwrap().seconds;
        assert!((2.5..=3.6).contains(&seconds), "got {seconds}");
        assert_eq!(std::fs::metadata(&source).unwrap().len(), before);
        assert!(!dir.join("Take (trimmed).writing.mp4").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_exact_trim_is_on_the_frame() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("exact");
        let source = clip(&dir, "Take.mp4");
        let out = make(&source, &Job::Trim { start: 1.5, end: 3.0, exact: true });
        let seconds = probe(&out).unwrap().seconds;
        assert!((1.35..=1.7).contains(&seconds), "got {seconds}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_gif_is_made_at_the_asked_width() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("gif");
        let source = clip(&dir, "Take.mp4");
        let out = make(&source, &Job::Gif { start: 0.0, end: 2.0, fps: 10, width: 320 });
        assert_eq!(out.extension().unwrap(), "gif");
        let info = probe(&out).unwrap();
        assert_eq!((info.width, info.height), (320, 180));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_compressed_copy_is_smaller_and_never_bigger_in_size_than_asked() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("squeeze");
        let source = clip(&dir, "Take.mp4");
        let out = make(&source, &Job::Compress { squeeze: Squeeze::Small, max_height: 180, container: Container::Mp4 });
        let info = probe(&out).unwrap();
        assert_eq!(info.height, 180);
        assert!(info.has_audio);
        // Asking for more than the picture has never enlarges it.
        let same = make(&source, &Job::Compress { squeeze: Squeeze::Balanced, max_height: 1080, container: Container::Mkv });
        assert_eq!(probe(&same).unwrap().height, 360);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn converting_copies_when_it_can_and_remakes_when_it_must() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("convert");
        let source = clip(&dir, "Take.mp4");
        let mkv = make(&source, &Job::Convert { container: Container::Mkv });
        assert_eq!(probe(&mkv).unwrap().video_codec, "h264", "the picture was copied, not remade");
        let webm = make(&source, &Job::Convert { container: Container::Webm });
        assert_eq!(probe(&webm).unwrap().video_codec, "vp9");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_quicktime_and_transport_stream_copies_keep_the_picture_and_play() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("mov-ts");
        let source = clip(&dir, "Take.mp4");
        for (container, name) in [(Container::Mov, "mov"), (Container::Ts, "ts")] {
            let out = make(&source, &Job::Convert { container });
            assert_eq!(out.extension().unwrap(), name);
            let info = probe(&out).unwrap();
            assert_eq!(info.video_codec, "h264", "{name}: the picture was copied");
            assert!(info.has_audio, "{name}: the sound came along");
            assert_eq!((info.width, info.height), (640, 360));
            // A smaller copy in the same format is remade and still plays.
            let small = make(&source, &Job::Compress { squeeze: Squeeze::Small, max_height: 180, container });
            assert_eq!(probe(&small).unwrap().height, 180, "{name}");
        }
        // The file's ending says which format it is.
        assert_eq!(container_of(Path::new("a/B.MOV")), Container::Mov);
        assert_eq!(container_of(Path::new("a/b.ts")), Container::Ts);
        assert_eq!(container_of(Path::new("a/b.unknown")), Container::Mp4);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cancelling_stops_the_work_and_leaves_nothing() {
        if !have_ffmpeg() {
            return;
        }
        let dir = scratch("cancel");
        let source = clip(&dir, "Take.mp4");
        let info = probe(&source).unwrap();
        let plan = plan(&source, &Job::Compress { squeeze: Squeeze::High, max_height: 0, container: Container::Mp4 }, &info).unwrap();
        let cancel = AtomicBool::new(true);
        assert!(run(&plan, |_| {}, &cancel).is_err());
        assert!(!plan.working.exists() && !plan.output.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
