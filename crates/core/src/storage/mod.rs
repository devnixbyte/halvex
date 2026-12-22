//! The recording library on disk, and disk space.

use anyhow::{bail, Context, Result};
use std::{
    collections::hash_map::DefaultHasher,
    ffi::CString,
    hash::{Hash, Hasher},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

/// Recording stops below this.
pub const MIN_FREE_BYTES: u64 = 300 * 1024 * 1024;

const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "mkv", "webm"];

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub video_codec: String,
}

pub fn free_bytes(dir: &Path) -> Option<u64> {
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: `path` is a NUL-terminated string and `stat` is valid for writes;
    // it is only read after statvfs reports success.
    unsafe {
        let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return None;
        }
        let stat = stat.assume_init();
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    }
}

/// Finished recordings in `dir`, newest first.
pub fn scan(dir: &Path) -> Vec<Entry> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list: Vec<Entry> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let extension = path.extension()?.to_str()?.to_ascii_lowercase();
            let name = path.file_name()?.to_str()?;
            if !VIDEO_EXTENSIONS.contains(&extension.as_str())
                || name.ends_with(".partial.mkv")
                || name.contains(".writing.")
            {
                return None;
            }
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| Entry {
                size: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                path,
            })
        })
        .collect();
    list.sort_by(|a, b| b.modified.cmp(&a.modified));
    list
}

fn parse_probe(json: &str) -> Result<MediaInfo> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let mut info = MediaInfo {
        seconds: v["format"]["duration"]
            .as_str()
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0),
        ..Default::default()
    };
    for stream in v["streams"].as_array().into_iter().flatten() {
        match stream["codec_type"].as_str() {
            Some("video") => {
                info.video_codec = stream["codec_name"].as_str().unwrap_or_default().to_string();
                info.width = stream["width"].as_u64().unwrap_or(0) as u32;
                info.height = stream["height"].as_u64().unwrap_or(0) as u32;
            }
            Some("audio") => info.has_audio = true,
            _ => {}
        }
    }
    Ok(info)
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,codec_name,width,height",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .context("could not run ffprobe")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    parse_probe(&String::from_utf8_lossy(&out.stdout))
}

/// A cached JPEG frame for `entry`.
pub fn thumbnail(entry: &Entry) -> Result<PathBuf> {
    let dir = dirs::cache_dir()
        .context("no cache directory")?
        .join("halvex/thumbnails");
    std::fs::create_dir_all(&dir)?;
    let mut hasher = DefaultHasher::new();
    // The "v2" is part of the name so thumbnails made before they were cropped to 16:9 are made again.
    ("v2", &entry.path, entry.size, entry.modified).hash(&mut hasher);
    let target = dir.join(format!("{:016x}.jpg", hasher.finish()));
    if target.exists() {
        return Ok(target);
    }
    for seek in ["1", "0"] {
        let ok = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-ss", seek, "-i"])
            .arg(&entry.path)
            .args(["-frames:v", "1", "-vf", "scale=384:216:force_original_aspect_ratio=increase,crop=384:216"])
            .arg(&target)
            .status()
            .context("could not run ffmpeg")?
            .success();
        if ok && target.exists() {
            return Ok(target);
        }
    }
    bail!("no frame could be read from {}", entry.path.display())
}

/// Renames a recording, keeping its extension and never overwriting.
pub fn rename(path: &Path, new_stem: &str) -> Result<PathBuf> {
    let stem = new_stem.trim();
    if stem.is_empty() || stem.contains('/') || stem.starts_with('.') {
        bail!("that is not a valid file name");
    }
    let mut name = stem.to_string();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        name = format!("{name}.{extension}");
    }
    let target = path.with_file_name(name);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        bail!("a file with that name already exists");
    }
    std::fs::rename(path, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_output() {
        let json = r#"{"streams":[{"codec_type":"video","width":4,"height":2},{"codec_type":"audio"}],
                       "format":{"duration":"2.5"}}"#;
        let info = parse_probe(json).unwrap_or_default();
        assert_eq!(
            info,
            MediaInfo {
                seconds: 2.5,
                width: 4,
                height: 2,
                has_audio: true,
                video_codec: String::new()
            }
        );
    }

    #[test]
    fn rename_validates() {
        let dir = std::env::temp_dir().join(format!("halvex-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.mp4");
        std::fs::write(&a, "x").unwrap();
        std::fs::write(dir.join("b.mp4"), "y").unwrap();
        assert!(rename(&a, "../c").is_err());
        assert!(rename(&a, "b").is_err());
        assert_eq!(rename(&a, "c").unwrap(), dir.join("c.mp4"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
