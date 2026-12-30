//! Recordings are written as Matroska next to their destination and remuxed when
//! done, so an interrupted recording is still on disk and can be finished later.

use crate::storage;
use anyhow::{anyhow, bail, Context, Result};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const SUFFIX: &str = ".partial.mkv";

/// `name.mp4` is recorded into `name.mp4.partial.mkv`.
pub fn partial_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_owned();
    name.push(SUFFIX);
    PathBuf::from(name)
}

#[derive(Debug, Clone)]
pub struct Leftover {
    pub partial: PathBuf,
    pub destination: PathBuf,
}

/// Recordings in `dir` that never finished. Don't call for one that is in progress.
pub fn leftovers(dir: &Path) -> Vec<Leftover> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let partial = e.path();
            let name = partial.file_name()?.to_str()?;
            let destination = partial.with_file_name(name.strip_suffix(SUFFIX)?);
            if name.contains(".writing.") {
                return None;
            }
            Some(Leftover {
                partial,
                destination,
            })
        })
        .collect()
}

/// Copies the streams into the final container without re-encoding, checks the
/// result, and only then removes the partial file. The result appears under its
/// final name only when complete.
pub fn finalize(partial: &Path, destination: &Path, expect_audio: Option<bool>) -> Result<()> {
    if destination.exists() {
        bail!("{} already exists", destination.display());
    }
    let extension = destination
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mkv");
    let mut temporary = destination.as_os_str().to_owned();
    temporary.push(format!(".writing.{extension}"));
    let temporary = PathBuf::from(temporary);
    let source = storage::probe(partial).ok();

    let mut command = Command::new("ffmpeg");
    command
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(partial)
        .args(["-map", "0", "-c", "copy"]);
    if extension == "mp4" || extension == "mov" {
        command.args(["-movflags", "+faststart"]);
        // Apple players reject the default hev1 tag.
        if source.as_ref().is_some_and(|i| i.video_codec == "hevc") {
            command.args(["-tag:v", "hvc1"]);
        }
    }
    let output = command
        .arg(&temporary)
        .output()
        .context("could not run ffmpeg (is it installed?)")?;
    let checked = if output.status.success() {
        storage::probe(&temporary).and_then(|info| {
            if info.width == 0 {
                Err(anyhow!("the file has no video"))
            } else if expect_audio == Some(true) && !info.has_audio {
                Err(anyhow!("the file has no audio although audio was requested"))
            } else {
                Ok(())
            }
        })
    } else {
        Err(anyhow!(
            "{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    };
    if let Err(e) = checked.and_then(|()| Ok(std::fs::rename(&temporary, destination)?)) {
        let _ = std::fs::remove_file(&temporary);
        bail!(
            "could not finish the recording ({e}); it is kept as {}",
            partial.display()
        );
    }
    std::fs::remove_file(partial)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn have_ffmpeg() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok()
    }

    /// A two-second Matroska file with H.264 and AAC, as a recording leaves behind.
    fn partial_recording(dir: &Path, name: &str) -> PathBuf {
        let destination = dir.join(name);
        let partial = partial_path(&destination);
        let made = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=320x180:rate=30:duration=2", "-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
            .arg(&partial)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        partial
    }

    #[test]
    fn a_finished_recording_becomes_every_offered_format_without_remaking_the_picture() {
        if !have_ffmpeg() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("halvex-finalize-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for extension in ["mp4", "mkv", "mov", "ts"] {
            let destination = dir.join(format!("Take.{extension}"));
            let partial = partial_recording(&dir, &format!("Take.{extension}"));
            finalize(&partial, &destination, Some(true)).unwrap_or_else(|e| panic!("{extension}: {e}"));
            let info = storage::probe(&destination).unwrap();
            assert_eq!((info.width, info.height, info.video_codec.as_str()), (320, 180, "h264"), "{extension}");
            assert!(info.has_audio, "{extension} has sound");
            assert!(!partial.exists(), "{extension}: the partial file is removed once the result is checked");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
