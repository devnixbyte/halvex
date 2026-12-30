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

/// How long sound takes to get from the computer to the listener through an output, in milliseconds.
///
/// Wireless earbuds report a few hundred. A player holds the picture back by this much so that picture and
/// sound arrive together, but a recording taken from the output's monitor hears the sound before that
/// delay, so it has to be added back (see `AudioInput::delay_ms`). Zero when PipeWire cannot say.
pub fn output_delay_ms(name: &str) -> u32 {
    std::process::Command::new("pw-dump")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| delay_in_dump(&String::from_utf8_lossy(&o.stdout), name))
        .unwrap_or(0)
}

/// The most that is ever compensated: more than this is a sign something else is being reported.
const MAX_OUTPUT_DELAY_MS: u32 = 1000;

/// Finds the playback latency of the node called `name` in the output of `pw-dump`.
fn delay_in_dump(dump: &str, name: &str) -> Option<u32> {
    let objects: serde_json::Value = serde_json::from_str(dump).ok()?;
    let node = objects.as_array()?.iter().find(|o| {
        o["info"]["props"]["node.name"].as_str() == Some(name)
    })?;
    let latencies = node["info"]["params"]["Latency"].as_array()?;
    let ns = latencies
        .iter()
        .filter(|l| l["direction"].as_str() == Some("Input"))
        .filter_map(|l| l["maxNs"].as_u64())
        .max()?;
    Some(u32::try_from((ns + 500_000) / 1_000_000).ok()?.min(MAX_OUTPUT_DELAY_MS))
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
    fn the_delay_of_an_output_is_read_from_its_reported_latency() {
        let dump = r#"[
            {"info":{"props":{"node.name":"speakers"},"params":{"Latency":[{"direction":"Input","maxNs":0}]}}},
            {"info":{"props":{"node.name":"earbuds"},"params":{"Latency":[
                {"direction":"Output","maxNs":9000000},
                {"direction":"Input","minNs":323999999,"maxNs":323999999}]}}},
            {"info":{"props":{"node.name":"far"},"params":{"Latency":[{"direction":"Input","maxNs":9000000000}]}}},
            {"info":{"props":{"node.name":"silent"},"params":{}}}
        ]"#;
        assert_eq!(delay_in_dump(dump, "earbuds"), Some(324));
        assert_eq!(delay_in_dump(dump, "speakers"), Some(0));
        assert_eq!(delay_in_dump(dump, "far"), Some(1000));
        assert_eq!(delay_in_dump(dump, "silent"), None);
        assert_eq!(delay_in_dump(dump, "missing"), None);
        assert_eq!(delay_in_dump("not json", "earbuds"), None);
    }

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
