//! Audio and camera detection through PipeWire and V4L2.

use anyhow::{Context, Result};
use gst::prelude::*;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioDevice {
    /// PulseAudio node name.
    pub name: String,
    pub description: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AudioDevices {
    /// Real inputs (monitors excluded).
    pub microphones: Vec<AudioDevice>,
    /// Outputs, recordable through their monitor source.
    pub outputs: Vec<AudioDevice>,
}

fn property(device: &gst::Device, key: &str) -> Option<String> {
    let props = device.properties()?;
    props.get::<String>(key).ok()
}

fn flag(device: &gst::Device, key: &str) -> bool {
    device.properties().is_some_and(|p| {
        p.get::<bool>(key).unwrap_or_else(|_| p.get::<String>(key).is_ok_and(|v| v == "true"))
    })
}

/// Lists PipeWire audio nodes.
pub fn audio_devices() -> Result<AudioDevices> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Source"), None);
    monitor.add_filter(Some("Audio/Sink"), None);
    monitor.start().context("could not list PipeWire devices")?;
    let devices = monitor.devices();
    monitor.stop();

    let mut result = AudioDevices::default();
    for device in devices {
        let Some(name) = property(&device, "node.name") else {
            continue;
        };
        let entry = AudioDevice {
            description: device.display_name().to_string(),
            is_default: flag(&device, "is-default"),
            name,
        };
        let list = match device.device_class().as_str() {
            "Audio/Source" => &mut result.microphones,
            "Audio/Sink" => &mut result.outputs,
            _ => continue,
        };
        if !list.iter().any(|d| d.name == entry.name) {
            list.push(entry);
        }
    }
    Ok(result)
}

/// Picks the requested device, or the default one for an empty name.
/// A named device that is gone is an error: never silently record another one.
pub fn resolve<'a>(list: &'a [AudioDevice], wanted: &str, what: &str) -> Result<&'a AudioDevice> {
    if wanted.is_empty() {
        list.iter()
            .find(|d| d.is_default)
            .or_else(|| list.first())
            .with_context(|| format!("no {what} is available"))
    } else {
        list.iter().find(|d| d.name == wanted).with_context(|| {
            format!("the selected {what} is not connected; choose another in Audio settings")
        })
    }
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub path: PathBuf,
    pub name: String,
}

/// V4L2 capture devices (metadata nodes are skipped).
pub fn cameras() -> Vec<Camera> {
    let Ok(dir) = std::fs::read_dir("/sys/class/video4linux") else {
        return Vec::new();
    };
    let mut list: Vec<Camera> = dir
        .flatten()
        .filter(|e| {
            std::fs::read_to_string(e.path().join("index"))
                .is_ok_and(|index| index.trim() == "0")
        })
        .map(|e| Camera {
            path: PathBuf::from("/dev").join(e.file_name()),
            name: std::fs::read_to_string(e.path().join("name"))
                .unwrap_or_default()
                .trim()
                .to_string(),
        })
        .collect();
    list.sort_by(|a, b| a.path.cmp(&b.path));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution() {
        let list = vec![AudioDevice {
            name: "a".into(),
            description: "A".into(),
            is_default: true,
        }];
        assert!(resolve(&list, "", "microphone").is_ok_and(|d| d.name == "a"));
        assert!(resolve(&list, "gone", "microphone").is_err());
        assert!(resolve(&[], "", "microphone").is_err());
    }
}
