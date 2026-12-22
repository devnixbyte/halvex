//! Requests over `$NIRI_SOCKET` (one JSON line each way).

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub description: String,
    /// Position and size in logical pixels.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    /// Refresh rate of the current mode in hertz, if niri reports one.
    pub refresh_hz: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub focused: bool,
}

fn request(body: Value) -> Result<Value> {
    request_within(body, Duration::from_secs(3))
}

fn request_within(body: Value, wait: Duration) -> Result<Value> {
    let path = std::env::var_os("NIRI_SOCKET").context("niri is not running (no NIRI_SOCKET)")?;
    let mut stream = UnixStream::connect(path).context("could not connect to niri")?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    writeln!(stream, "{body}")?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    let mut reply: Value = serde_json::from_str(&line)?;
    if let Some(e) = reply.get("Err") {
        bail!("niri: {e}");
    }
    reply
        .get_mut("Ok")
        .map(Value::take)
        .ok_or_else(|| anyhow!("unexpected reply from niri"))
}

fn parse_outputs(reply: &Value) -> Vec<Output> {
    let Some(map) = reply["Outputs"].as_object() else {
        return Vec::new();
    };
    let mut list: Vec<Output> = map
        .values()
        .filter_map(|o| {
            let logical = &o["logical"];
            Some(Output {
                name: o["name"].as_str()?.to_string(),
                description: format!(
                    "{} {}",
                    o["make"].as_str().unwrap_or_default(),
                    o["model"].as_str().unwrap_or_default()
                ),
                x: i32::try_from(logical["x"].as_i64()?).ok()?,
                y: i32::try_from(logical["y"].as_i64()?).ok()?,
                width: u32::try_from(logical["width"].as_u64()?).ok()?,
                height: u32::try_from(logical["height"].as_u64()?).ok()?,
                scale: logical["scale"].as_f64().unwrap_or(1.0),
                refresh_hz: o["current_mode"]
                    .as_u64()
                    .and_then(|i| o["modes"].get(usize::try_from(i).ok()?))
                    .and_then(|m| m["refresh_rate"].as_f64())
                    .map(|mhz| mhz / 1000.0),
            })
        })
        .collect();
    list.sort_by_key(|o| (o.x, o.y));
    list
}

/// Enabled outputs, left to right.
pub fn outputs() -> Result<Vec<Output>> {
    Ok(parse_outputs(&request(json!("Outputs"))?))
}

pub fn windows() -> Result<Vec<Window>> {
    let reply = request(json!("Windows"))?;
    let list = reply["Windows"].as_array().cloned().unwrap_or_default();
    Ok(list
        .iter()
        .filter_map(|w| {
            Some(Window {
                id: w["id"].as_u64()?,
                title: w["title"].as_str().unwrap_or_default().to_string(),
                app_id: w["app_id"].as_str().unwrap_or_default().to_string(),
                focused: w["is_focused"].as_bool().unwrap_or(false),
            })
        })
        .collect())
}

pub fn focused_window_id() -> Result<u64> {
    windows()?
        .into_iter()
        .find(|w| w.focused)
        .map(|w| w.id)
        .context("no window is focused")
}

pub fn version() -> Result<String> {
    request(json!("Version"))?["Version"]
        .as_str()
        .map(str::to_string)
        .context("niri did not report a version")
}

/// Waits for the user to click a window. `None` if they cancelled.
pub fn pick_window() -> Result<Option<u64>> {
    let reply = request_within(json!("PickWindow"), Duration::from_secs(120))?;
    Ok(reply["PickedWindow"]["id"].as_u64())
}

pub fn screenshot_window(id: u64, path: &Path) -> Result<()> {
    request(json!({"Action": {"ScreenshotWindow": {
        "id": id,
        "write_to_disk": true,
        "show_pointer": false,
        "path": path,
    }}}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_outputs_are_skipped() {
        let reply = json!({"Outputs": {
            "B": {"name":"B","make":"m","model":"n","logical":{"x":0,"y":0,"width":10,"height":10,"scale":2.0}},
            "A": {"name":"A","make":"m","model":"n","logical":{"x":-20,"y":0,"width":20,"height":10,"scale":1.0}},
            "C": {"name":"C","make":"m","model":"n","logical":null},
        }});
        let names: Vec<String> = parse_outputs(&reply).into_iter().map(|o| o.name).collect();
        assert_eq!(names, ["A", "B"]);
    }
}
