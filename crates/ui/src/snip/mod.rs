//! The screenshot editor: freeze the screen, pick an area, mark it up, then copy, save, pin it
//! or read its text or QR code.
//!
//! This module holds the state and the actions; `view` draws it. Heavy work (capturing, encoding,
//! text recognition) runs on a thread and reports back through `Msg::Finished`.

pub mod pin;
pub mod render;
pub mod shape;
pub mod view;

use crate::{
    app::{Message, Shared},
    ext,
    region::Rect,
    screenshot,
    style::ToastKind,
};
use iced::{widget::image, Task};
use halvex_core::{
    config::Settings,
    desktop::{self, Desktop},
    niri::Output,
};
use render::Frame;
use shape::{Group, Kind, Pt, Rgb, Shape, Tool};
use std::{collections::HashMap, io::Write, path::PathBuf, process::{Command, Stdio}, sync::Arc};

/// The colours offered in the toolbar.
pub const COLORS: [Rgb; 6] = [
    [239, 68, 68],
    [249, 115, 22],
    [250, 204, 21],
    [34, 197, 94],
    [59, 130, 246],
    [255, 255, 255],
];

/// Stroke widths offered in the toolbar, in logical pixels.
pub const WIDTHS: [f64; 3] = [3.0, 5.0, 8.0];

#[derive(Clone, Debug, PartialEq)]
pub struct PinImage {
    pub output: String,
    /// Where the selection was, in logical pixels of the monitor.
    pub at: (f64, f64),
    pub size: (f64, f64),
    pub handle: image::Handle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Finished {
    Copied,
    Saved(PathBuf),
    Read { what: &'static str, text: String },
    Pinned(PinImage),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Captured(Shared<Result<Vec<(String, Frame)>, String>>),
    Select(String, Option<Rect>),
    SelectAll,
    /// Choose a tool (and remember it for its group).
    Tool(Tool),
    /// A group button: choose its last-used tool, or, if it is already chosen, open or close the rest of its tools.
    Group(Group),
    Color(Rgb),
    Width(f64),
    Commit(Shape),
    Undo,
    Redo,
    TextAt(Pt),
    /// Text for a callout: it is typed at the first point and points at the second (`true`: with an arrow).
    CalloutAt(Pt, Pt, bool),
    /// The markup under the pointer was chosen (or none).
    Pick(Option<usize>),
    /// Start moving the chosen markup, then move it by this much from where it was, then let go.
    MoveBegin(usize),
    MoveBy(f64, f64),
    MoveEnd,
    Delete,
    Duplicate,
    TextInput(String),
    TextCommit,
    TextCancel,
    Copy,
    Save,
    Pin,
    EditWindow,
    /// Zoom steps and presets for the editor window.
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomActual,
    /// The toolbar was dragged: its new top-left corner on the screen.
    BarTo(f64, f64),
    ReadText,
    ReadQr,
    Finished(Result<Finished, String>),
}

/// What the app has to do after a message.
pub enum Outcome {
    None,
    /// Close the editor and show a message.
    CloseWith(String, ToastKind),
    CloseSaved(PathBuf),
    CloseAndPin(PinImage),
    Failed(String),
    /// Move the editor into a window of its own.
    Detach,
}

pub struct Snip {
    /// Monitors and their logical sizes, in the order niri lists them.
    pub outputs: Vec<(String, (f64, f64))>,
    pub frames: HashMap<String, Arc<Frame>>,
    pub handles: HashMap<String, image::Handle>,
    /// The monitor the selection is on.
    pub active: Option<String>,
    pub sel: Option<Rect>,
    pub tool: Tool,
    pub color: Rgb,
    pub width: f64,
    pub shapes: Vec<Shape>,
    /// Earlier and later states of the markup, for undo and redo. Whole lists are kept, so moving, copying and
    /// deleting markup can be undone as easily as drawing it.
    past: Vec<Vec<Shape>>,
    future: Vec<Vec<Shape>>,
    /// The markup chosen with the Pick tool, and the original of it while it is being moved.
    pub picked: Option<usize>,
    moving: Option<(usize, Shape)>,
    /// A text box being typed: where it sits and what it says.
    pub text: Option<(Pt, String)>,
    /// When the text is for a callout: the point it points at, and whether with an arrow.
    callout: Option<(Pt, bool)>,
    /// The tool last used in each group, and the group whose other tools are showing.
    group_tools: Vec<(Group, Tool)>,
    pub open_group: Option<Group>,
    /// What the editor is busy with, shown instead of the toolbar.
    pub busy: Option<&'static str>,
    /// Editing in a window of its own (one picture, no selection to adjust) instead of over the screen.
    pub windowed: bool,
    /// Editor window: the zoom chosen (`None` fits the picture to the window), what was last done, and the
    /// zoom the last frame was laid out with, so a step starts from what is on screen.
    pub zoom: Option<f32>,
    pub note: Option<String>,
    /// Where the user dragged the toolbar to (top-left, on the active monitor); `None` keeps it by the selection.
    pub bar: Option<(f64, f64)>,
    pub shown_zoom: std::cell::Cell<f32>,
    settings: Settings,
    /// For the timing log: when the command arrived, and which stages were already reported.
    started: std::time::Instant,
    pub stages: std::cell::Cell<u8>,
}

pub fn text_input_id() -> iced::widget::Id {
    iced::widget::Id::new("snip-text")
}

impl Snip {
    pub fn new(settings: Settings, outputs: &[Output]) -> Self {
        Self {
            outputs: outputs.iter().map(|o| (o.name.clone(), (f64::from(o.width), f64::from(o.height)))).collect(),
            frames: HashMap::new(),
            handles: HashMap::new(),
            active: None,
            sel: None,
            tool: Tool::Select,
            color: COLORS[0],
            width: WIDTHS[0],
            shapes: Vec::new(),
            past: Vec::new(),
            future: Vec::new(),
            picked: None,
            moving: None,
            text: None,
            callout: None,
            group_tools: Group::ALL.iter().map(|g| (*g, g.tools()[0])).collect(),
            open_group: None,
            busy: None,
            windowed: false,
            zoom: None,
            note: None,
            bar: None,
            shown_zoom: std::cell::Cell::new(1.0),
            settings,
            started: std::time::Instant::now(),
            stages: std::cell::Cell::new(0),
        }
    }

    /// The name the picture goes by when it is edited in a window.
    pub const WINDOW: &'static str = "edit";

    /// An editor for one picture in a window of its own.
    pub fn for_picture(settings: Settings, frame: Frame, shapes: Vec<Shape>, like: Option<&Snip>) -> Snip {
        let (w, h) = frame.logical;
        let mut snip = Snip::new(settings, &[]);
        snip.outputs = vec![(Self::WINDOW.to_string(), (w, h))];
        snip.handles.insert(Self::WINDOW.to_string(), image::Handle::from_rgba(frame.width, frame.height, frame.rgba.clone()));
        snip.frames.insert(Self::WINDOW.to_string(), Arc::new(frame));
        snip.active = Some(Self::WINDOW.to_string());
        snip.sel = Some(Rect { x: 0.0, y: 0.0, w, h });
        // Each shape can still be undone, one by one, as when it was drawn.
        snip.past = (0..shapes.len()).map(|i| shapes[..i].to_vec()).collect();
        snip.shapes = shapes;
        snip.windowed = true;
        snip.tool = Tool::Pen;
        if let Some(from) = like {
            snip.color = from.color;
            snip.width = from.width;
        }
        snip
    }

    /// The selected area with its markup, as an editor in a window; every shape stays editable.
    pub fn detached(&mut self) -> Option<Snip> {
        let (frame, crop, shapes) = self.job()?;
        let cropped = frame.cropped(crop).ok()?;
        let shapes = shapes.iter().map(|s| s.shifted(-crop.x, -crop.y)).collect();
        Some(Snip::for_picture(self.settings.clone(), cropped, shapes, Some(self)))
    }

    /// Logs how long the editor took to reach a stage, once per stage (`HALVEX_LOG=info`).
    pub fn stage(&self, bit: u8, what: &str) {
        if self.stages.get() & bit == 0 {
            self.stages.set(self.stages.get() | bit);
            tracing::info!(target: "timing", "{:>4} ms  {what}", self.started.elapsed().as_millis());
        }
    }

    pub fn ready(&self) -> bool {
        !self.frames.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Remembers the markup as it is, before a change.
    fn record(&mut self) {
        self.past.push(self.shapes.clone());
        if self.past.len() > 200 {
            self.past.remove(0);
        }
        self.future.clear();
    }

    /// The tool a group button chooses.
    pub fn tool_of(&self, group: Group) -> Tool {
        self.group_tools.iter().find(|(g, _)| *g == group).map_or(group.tools()[0], |(_, t)| *t)
    }

    /// The number the next number marker gets.
    pub fn next_number(&self) -> u32 {
        self.shapes
            .iter()
            .filter_map(|s| match &s.kind {
                Kind::Number { n, .. } | Kind::NumberPointer { n, .. } | Kind::NumberArrow { n, .. } => Some(*n),
                _ => None,
            })
            .max()
            .map_or(1, |n| n + 1)
    }

    /// Grabs every monitor on a thread. The result arrives as `Msg::Captured`.
    /// `settle` is how long to wait for a window that was just closed to leave the screen.
    pub fn capture(outputs: Vec<(String, (f64, f64))>, settle: std::time::Duration) {
        std::thread::spawn(move || {
            std::thread::sleep(settle);
            // KDE's compositor has no per-monitor capture protocol: its own tool takes the whole desktop
            // in one go and the monitors are cut out of that. (A test picture bypasses it.)
            let kde = desktop::current() == Desktop::Kde && !(cfg!(debug_assertions) && std::env::var_os("HALVEX_TEST_IMAGE").is_some());
            let result = if kde {
                grab_kde(&outputs)
            } else {
                let jobs: Vec<_> = outputs
                    .into_iter()
                    .map(|(name, logical)| {
                        std::thread::spawn(move || grab(&name, logical).map(|frame| (name, frame)))
                    })
                    .collect();
                jobs.into_iter()
                    .map(|j| j.join().unwrap_or_else(|_| Err("the capture thread crashed".to_string())))
                    .collect()
            };
            ext::emit(Message::Snip(Msg::Captured(Shared::new(result))));
        });
    }

    fn commit_text(&mut self) {
        let callout = self.callout.take();
        if let Some((at, text)) = self.text.take() {
            if !text.trim().is_empty() {
                self.record();
                let kind = match callout {
                    Some((tip, arrow)) => Kind::Callout { at, tip, text, arrow },
                    None => Kind::Text { at, text },
                };
                self.shapes.push(Shape { kind, color: self.color, width: self.width });
            }
        }
    }

    /// What the actions work on: the frame of the selected monitor, the area, the shapes.
    fn job(&mut self) -> Option<(Arc<Frame>, Rect, Vec<Shape>)> {
        self.commit_text();
        let frame = self.frames.get(self.active.as_ref()?)?.clone();
        Some((frame, self.sel?, self.shapes.clone()))
    }

    pub fn update(&mut self, msg: Msg) -> (Task<Message>, Outcome) {
        let none = |t: Task<Message>| (t, Outcome::None);
        match msg {
            Msg::Captured(shared) => match shared.take() {
                Some(Ok(frames)) => {
                    for (name, frame) in frames {
                        self.handles
                            .insert(name.clone(), image::Handle::from_rgba(frame.width, frame.height, frame.rgba.clone()));
                        self.frames.insert(name, Arc::new(frame));
                    }
                    none(Task::none())
                }
                Some(Err(e)) => (Task::none(), Outcome::Failed(e)),
                None => none(Task::none()),
            },
            Msg::Select(output, rect) => {
                self.commit_text();
                if self.active.as_ref() != Some(&output) {
                    self.shapes.clear();
                    self.past.clear();
                    self.future.clear();
                    self.picked = None;
                    self.text = None;
                    self.callout = None;
                }
                self.active = Some(output);
                self.sel = rect;
                none(Task::none())
            }
            Msg::SelectAll => {
                let target = self.active.clone().or_else(|| self.outputs.first().map(|(n, _)| n.clone()));
                if let Some(name) = target {
                    if let Some((_, (w, h))) = self.outputs.iter().find(|(n, _)| *n == name) {
                        self.sel = Some(Rect { x: 0.0, y: 0.0, w: *w, h: *h });
                        self.active = Some(name);
                    }
                }
                none(Task::none())
            }
            Msg::Tool(tool) => {
                self.commit_text();
                self.tool = tool;
                self.open_group = None;
                if tool != Tool::Pick {
                    self.picked = None;
                }
                let group = tool.group();
                if let Some(entry) = self.group_tools.iter_mut().find(|(g, _)| *g == group) {
                    entry.1 = tool;
                }
                none(Task::none())
            }
            Msg::Group(group) => {
                self.commit_text();
                if self.tool.group() == group {
                    // Already chosen: a second press shows or hides the other tools of the group.
                    self.open_group = if self.open_group == Some(group) || group.tools().len() < 2 { None } else { Some(group) };
                } else {
                    self.tool = self.tool_of(group);
                    self.open_group = None;
                    if self.tool != Tool::Pick {
                        self.picked = None;
                    }
                }
                none(Task::none())
            }
            Msg::Color(c) => {
                self.color = c;
                none(Task::none())
            }
            Msg::Width(w) => {
                self.width = w;
                none(Task::none())
            }
            Msg::Commit(shape) => {
                self.commit_text();
                self.record();
                self.shapes.push(shape);
                none(Task::none())
            }
            Msg::Undo => {
                if self.text.take().is_some() {
                    self.callout = None;
                } else if let Some(before) = self.past.pop() {
                    self.future.push(std::mem::replace(&mut self.shapes, before));
                    self.picked = None;
                }
                none(Task::none())
            }
            Msg::Redo => {
                if let Some(after) = self.future.pop() {
                    self.past.push(std::mem::replace(&mut self.shapes, after));
                    self.picked = None;
                }
                none(Task::none())
            }
            Msg::Pick(index) => {
                self.picked = index.filter(|i| *i < self.shapes.len());
                none(Task::none())
            }
            Msg::MoveBegin(i) => {
                if let Some(shape) = self.shapes.get(i).cloned() {
                    self.record();
                    self.picked = Some(i);
                    self.moving = Some((i, shape));
                }
                none(Task::none())
            }
            Msg::MoveBy(dx, dy) => {
                if let Some((i, original)) = &self.moving {
                    if let Some(slot) = self.shapes.get_mut(*i) {
                        *slot = original.shifted(dx, dy);
                    }
                }
                none(Task::none())
            }
            Msg::MoveEnd => {
                if self.moving.take().is_some() && self.past.last() == Some(&self.shapes) {
                    // It was only a click: there is nothing to undo.
                    self.past.pop();
                }
                none(Task::none())
            }
            Msg::Delete => {
                if let Some(i) = self.picked.filter(|i| *i < self.shapes.len()) {
                    self.record();
                    self.shapes.remove(i);
                    self.picked = None;
                }
                none(Task::none())
            }
            Msg::Duplicate => {
                if let Some(i) = self.picked.filter(|i| *i < self.shapes.len()) {
                    self.record();
                    let copy = self.shapes[i].shifted(18.0, 18.0);
                    self.shapes.push(copy);
                    self.picked = Some(self.shapes.len() - 1);
                }
                none(Task::none())
            }
            Msg::CalloutAt(at, tip, arrow) => {
                self.commit_text();
                self.text = Some((at, String::new()));
                self.callout = Some((tip, arrow));
                none(iced::widget::operation::focus(text_input_id()))
            }
            Msg::TextAt(at) => {
                self.commit_text();
                self.text = Some((at, String::new()));
                none(iced::widget::operation::focus(text_input_id()))
            }
            Msg::TextInput(value) => {
                if let Some((_, text)) = &mut self.text {
                    *text = value;
                }
                none(Task::none())
            }
            Msg::TextCommit => {
                self.commit_text();
                none(Task::none())
            }
            Msg::TextCancel => {
                self.text = None;
                self.callout = None;
                none(Task::none())
            }
            Msg::Copy => self.start("Copying…", |frame, crop, shapes| {
                let png = render::png(&render::compose(&frame, crop, &shapes)?)?;
                clipboard_image(&png)?;
                Ok(Finished::Copied)
            }),
            Msg::Save => {
                let settings = self.settings.clone();
                self.start("Saving…", move |frame, crop, shapes| {
                    let png = render::png(&render::compose(&frame, crop, &shapes)?)?;
                    let path = screenshot::next_path(&settings).map_err(|e| format!("{e:#}"))?;
                    std::fs::write(&path, png).map_err(|e| format!("could not save {}: {e}", path.display()))?;
                    Ok(Finished::Saved(path))
                })
            }
            Msg::Pin => {
                let output = self.active.clone().unwrap_or_default();
                self.start("Pinning…", move |frame, crop, shapes| {
                    let img = render::compose(&frame, crop, &shapes)?;
                    let handle = image::Handle::from_rgba(img.width(), img.height(), img.into_raw());
                    Ok(Finished::Pinned(PinImage { output, at: (crop.x, crop.y), size: (crop.w, crop.h), handle }))
                })
            }
            Msg::EditWindow => {
                if self.busy.is_some() || self.windowed {
                    return none(Task::none());
                }
                (Task::none(), Outcome::Detach)
            }
            Msg::ZoomIn | Msg::ZoomOut => {
                let step = if msg == Msg::ZoomIn { 1.25 } else { 0.8 };
                self.zoom = Some((self.shown_zoom.get() * step).clamp(0.1, 8.0));
                none(Task::none())
            }
            Msg::ZoomFit => {
                self.zoom = None;
                none(Task::none())
            }
            Msg::BarTo(x, y) => {
                self.bar = Some((x, y));
                none(Task::none())
            }
            Msg::ZoomActual => {
                self.zoom = Some(1.0);
                none(Task::none())
            }
            Msg::ReadText => self.start("Reading text…", |frame, crop, _| read(&frame, crop, "text")),
            Msg::ReadQr => self.start("Looking for a QR code…", |frame, crop, _| read(&frame, crop, "QR code")),
            Msg::Finished(result) => {
                self.busy = None;
                match result {
                    Ok(Finished::Copied) => (Task::none(), Outcome::CloseWith("Copied to the clipboard".into(), ToastKind::Info)),
                    Ok(Finished::Saved(path)) => (Task::none(), Outcome::CloseSaved(path)),
                    Ok(Finished::Read { what, text }) => {
                        let text = text.trim().to_string();
                        if text.is_empty() {
                            let msg = format!("No {what} found in that area");
                            (Task::none(), Outcome::CloseWith(msg, ToastKind::Info))
                        } else {
                            let preview: String = text.chars().take(70).collect();
                            let dots = if text.chars().count() > 70 { "…" } else { "" };
                            let msg = format!("Copied {what}: {}{dots}", preview.replace('\n', " "));
                            (Task::none(), Outcome::CloseWith(msg, ToastKind::Info))
                        }
                    }
                    Ok(Finished::Pinned(pin)) => (Task::none(), Outcome::CloseAndPin(pin)),
                    Err(e) => (Task::none(), Outcome::Failed(e)),
                }
            }
        }
    }

    /// Runs `work` on a thread against the current selection.
    fn start(
        &mut self,
        label: &'static str,
        work: impl FnOnce(Arc<Frame>, Rect, Vec<Shape>) -> Result<Finished, String> + Send + 'static,
    ) -> (Task<Message>, Outcome) {
        if self.busy.is_some() {
            return (Task::none(), Outcome::None);
        }
        let Some((frame, crop, shapes)) = self.job() else { return (Task::none(), Outcome::None) };
        self.busy = Some(label);
        std::thread::spawn(move || {
            let result = work(frame, crop, shapes);
            ext::emit(Message::Snip(Msg::Finished(result)));
        });
        (Task::none(), Outcome::None)
    }
}

/// One monitor, frozen. A debug build can use `HALVEX_TEST_IMAGE` instead of the real screen.
fn grab(name: &str, logical: (f64, f64)) -> Result<Frame, String> {
    if cfg!(debug_assertions) {
        if let Some(path) = std::env::var_os("HALVEX_TEST_IMAGE") {
            let bytes = std::fs::read(&path).map_err(|e| format!("test image: {e}"))?;
            return Frame::from_png(&bytes, logical);
        }
    }
    // Raw pixels: no encoding on grim's side and no decoding on ours.
    let out = Command::new("grim")
        .args(["-o", name, "-t", "ppm", "-"])
        .output()
        .map_err(|e| format!("screenshots need the 'grim' package ({e})"))?;
    if !out.status.success() {
        return Err(format!("grim failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Frame::from_ppm(&out.stdout, logical)
}

/// Where each monitor sits inside a picture of the whole desktop, as `(x, y, width, height)` in picture
/// pixels. `layout` is `(name, x, y, logical width, logical height)`. The picture covers the box around all
/// monitors; its pixels per logical pixel are worked out from its width, so any one scale works.
fn workspace_crops(picture: (u32, u32), layout: &[(String, i32, i32, f64, f64)]) -> Vec<(String, (u32, u32, u32, u32))> {
    let left = layout.iter().map(|o| o.1).min().unwrap_or(0);
    let top = layout.iter().map(|o| o.2).min().unwrap_or(0);
    let right = layout.iter().map(|o| f64::from(o.1) + o.3).fold(0.0, f64::max);
    let bottom = layout.iter().map(|o| f64::from(o.2) + o.4).fold(0.0, f64::max);
    let k = f64::from(picture.0) / (right - f64::from(left)).max(1.0);
    let k_y = f64::from(picture.1) / (bottom - f64::from(top)).max(1.0);
    let k = if (k - k_y).abs() < 0.05 { k } else { k.min(k_y) };
    layout
        .iter()
        .map(|(name, x, y, w, h)| {
            let px = (f64::from(x - left) * k).round() as u32;
            let py = (f64::from(y - top) * k).round() as u32;
            let pw = ((w * k).round() as u32).min(picture.0.saturating_sub(px)).max(1);
            let ph = ((h * k).round() as u32).min(picture.1.saturating_sub(py)).max(1);
            (name.clone(), (px, py, pw, ph))
        })
        .collect()
}

/// KDE Plasma: spectacle (KWin's own screenshot tool) takes the whole desktop with no window or dialog,
/// and each monitor is cut out of the picture.
fn grab_kde(outputs: &[(String, (f64, f64))]) -> Result<Vec<(String, Frame)>, String> {
    let dir = crate::cli::runtime_dir().unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("capture-{}.png", std::process::id()));
    let out = Command::new("spectacle")
        .args(["--background", "--nonotify", "--fullscreen", "--output"])
        .arg(&path)
        .output()
        .map_err(|e| format!("screenshots on KDE need the 'spectacle' package ({e})"))?;
    let picture = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    let picture = picture.map_err(|_| {
        format!("spectacle did not take a picture: {}", String::from_utf8_lossy(&out.stderr).trim())
    })?;
    let img = ::image::load_from_memory(&picture).map_err(|e| format!("could not read the capture: {e}"))?.to_rgba8();
    // Where the monitors are; if that cannot be read, one monitor is the whole picture.
    let layout: Vec<_> = match desktop::outputs() {
        Ok(list) => list
            .iter()
            .filter(|o| outputs.iter().any(|(n, _)| n == &o.name))
            .map(|o| (o.name.clone(), o.x, o.y, f64::from(o.width), f64::from(o.height)))
            .collect(),
        Err(_) if outputs.len() == 1 => vec![(outputs[0].0.clone(), 0, 0, outputs[0].1 .0, outputs[0].1 .1)],
        Err(e) => return Err(format!("could not tell where the monitors are: {e}")),
    };
    workspace_crops((img.width(), img.height()), &layout)
        .into_iter()
        .map(|(name, (x, y, w, h))| {
            let logical = outputs.iter().find(|(n, _)| *n == name).map_or((f64::from(w), f64::from(h)), |(_, l)| *l);
            let piece = ::image::imageops::crop_imm(&img, x, y, w, h).to_image();
            Ok((name, Frame { width: piece.width(), height: piece.height(), rgba: piece.into_raw(), logical }))
        })
        .collect()
}

fn pipe(command: &mut Command, data: &[u8]) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("copying needs the 'wl-clipboard' package ({e})"))?;
    child
        .stdin
        .take()
        .ok_or("no pipe to wl-copy")?
        .write_all(data)
        .map_err(|e| format!("could not copy: {e}"))?;
    let status = child.wait().map_err(|e| format!("could not copy: {e}"))?;
    status.success().then_some(()).ok_or_else(|| "wl-copy failed".to_string())
}

/// Puts files on the clipboard (a list of `file://` addresses), so they can be pasted into a chat or a folder.
pub fn clipboard_files(uris: &str) -> Result<(), String> {
    pipe(Command::new("wl-copy").args(["--type", "text/uri-list"]), uris.as_bytes())
}

pub fn clipboard_image(png: &[u8]) -> Result<(), String> {
    pipe(Command::new("wl-copy").args(["--type", "image/png"]), png)
}

fn clipboard_text(text: &str) -> Result<(), String> {
    pipe(&mut Command::new("wl-copy"), text.as_bytes())
}

/// Text (tesseract) or a QR code (zbar) in the area, copied to the clipboard.
fn read(frame: &Frame, crop: Rect, what: &'static str) -> Result<Finished, String> {
    let img = render::compose(frame, crop, &[])?;
    let dir = crate::cli::runtime_dir().unwrap_or_else(|| std::env::temp_dir().join("halvex"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("snip-read-{}.png", std::process::id()));
    std::fs::write(&file, render::png(&img)?).map_err(|e| e.to_string())?;
    let output = if what == "text" {
        Command::new("tesseract").arg(&file).arg("stdout").output().map_err(|e| format!("reading text needs the 'tesseract' package ({e})"))
    } else {
        Command::new("zbarimg").args(["--quiet", "--raw"]).arg(&file).output().map_err(|e| format!("reading QR codes needs the 'zbar' package ({e})"))
    };
    let _ = std::fs::remove_file(&file);
    let output = output?;
    // zbarimg exits with 4 when it simply finds no code.
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() && !(what == "QR code" && output.status.code() == Some(4)) {
        return Err(format!("could not read the {what}: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    if !text.is_empty() {
        clipboard_text(&text)?;
    }
    Ok(Finished::Read { what, text })
}

/// Debug builds only: scripted input for screenshots and tests, since nothing here can type or click.
/// `HALVEX_SNIP_SELECT=x,y,w,h` picks the area, `HALVEX_SNIP_DEMO=1` adds one of each shape and
/// `HALVEX_SNIP_ACTION=copy|save|pin|edit|text|qr` runs an action after two seconds.
pub fn debug_script(first_output: &str) -> Vec<(u64, Msg)> {
    let mut script = Vec::new();
    if !cfg!(debug_assertions) {
        return script;
    }
    let mut area = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    if let Ok(v) = std::env::var("HALVEX_SNIP_SELECT") {
        let n: Vec<f64> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if n.len() == 4 {
            area = Rect { x: n[0], y: n[1], w: n[2], h: n[3] };
            script.push((0, Msg::Select(first_output.to_string(), Some(area))));
        }
    }
    // `HALVEX_SNIP_BAR=x,y` puts the toolbar where a drag would have left it.
    if let Ok(v) = std::env::var("HALVEX_SNIP_BAR") {
        let n: Vec<f64> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if n.len() == 2 {
            script.push((0, Msg::BarTo(n[0], n[1])));
        }
    }
    if std::env::var_os("HALVEX_SNIP_DEMO").is_some() && area.w > 0.0 {
        let (x, y, w, h) = (area.x, area.y, area.w, area.h);
        let red = COLORS[0];
        let shapes = [
            (Kind::Rect(Rect { x: x + w * 0.05, y: y + h * 0.1, w: w * 0.4, h: h * 0.3 }), red, 4.0),
            (Kind::Arrow((x + w * 0.9, y + h * 0.15), (x + w * 0.5, y + h * 0.3)), COLORS[1], 5.0),
            (Kind::Ellipse(Rect { x: x + w * 0.1, y: y + h * 0.5, w: w * 0.3, h: h * 0.3 }), COLORS[4], 4.0),
            (Kind::Highlight(Rect { x: x + w * 0.5, y: y + h * 0.5, w: w * 0.4, h: h * 0.1 }), COLORS[2], 4.0),
            (Kind::Blur(Rect { x: x + w * 0.02, y: y + h * 0.26, w: w * 0.5, h: h * 0.08 }), COLORS[0], 4.0),
            (Kind::Text { at: (x + w * 0.08, y + h * 0.85), text: "Marked up".into() }, COLORS[3], 5.0),
            (Kind::Pen(vec![(x + w * 0.5, y + h * 0.05), (x + w * 0.6, y + h * 0.09), (x + w * 0.7, y + h * 0.04), (x + w * 0.8, y + h * 0.08)]), COLORS[5], 3.0),
        ];
        for (kind, color, width) in shapes {
            script.push((1, Msg::Commit(Shape { kind, color, width })));
        }
        // `HALVEX_SNIP_DEMO=2` adds one of each of the other kinds.
        if std::env::var("HALVEX_SNIP_DEMO").as_deref() == Ok("2") {
            use shape::Sticker;
            let more = [
                (Kind::Line((x + w * 0.05, y + h * 0.92), (x + w * 0.3, y + h * 0.92)), COLORS[4], 4.0),
                (Kind::DoubleArrow((x + w * 0.35, y + h * 0.92), (x + w * 0.6, y + h * 0.92)), COLORS[1], 4.0),
                (Kind::MarkerPen(vec![(x + w * 0.55, y + h * 0.7), (x + w * 0.7, y + h * 0.72), (x + w * 0.85, y + h * 0.68)]), COLORS[2], 3.0),
                (Kind::MarkerEllipse(Rect { x: x + w * 0.62, y: y + h * 0.78, w: w * 0.2, h: h * 0.12 }), COLORS[3], 3.0),
                (Kind::Number { at: (x + w * 0.1, y + h * 0.15), n: 1 }, COLORS[0], 4.0),
                (Kind::NumberArrow { at: (x + w * 0.3, y + h * 0.15), to: (x + w * 0.45, y + h * 0.35), n: 2 }, COLORS[4], 4.0),
                (Kind::NumberPointer { at: (x + w * 0.75, y + h * 0.35), tip: (x + w * 0.62, y + h * 0.5), n: 3 }, COLORS[3], 4.0),
                (Kind::Callout { at: (x + w * 0.05, y + h * 0.62), tip: (x + w * 0.2, y + h * 0.45), text: "Look here".into(), arrow: false }, COLORS[1], 3.0),
                (Kind::Callout { at: (x + w * 0.4, y + h * 0.55), tip: (x + w * 0.55, y + h * 0.4), text: "And here".into(), arrow: true }, COLORS[0], 3.0),
                (Kind::GaussBlur(Rect { x: x + w * 0.02, y: y + h * 0.02, w: w * 0.18, h: h * 0.06 }), COLORS[0], 3.0),
                (Kind::Sticker { at: (x + w * 0.9, y + h * 0.1), which: Sticker::Check }, COLORS[0], 4.0),
                (Kind::Sticker { at: (x + w * 0.9, y + h * 0.25), which: Sticker::Warning }, COLORS[0], 4.0),
                (Kind::Sticker { at: (x + w * 0.9, y + h * 0.4), which: Sticker::Star }, COLORS[0], 4.0),
            ];
            for (kind, color, width) in more {
                script.push((1, Msg::Commit(Shape { kind, color, width })));
            }
        }
    }
    // `HALVEX_SNIP_TOOL=<name>` chooses a tool (its name in lower case, e.g. `arrow`); `HALVEX_SNIP_OPEN` then
    // presses its group button again, which opens the rest of the group.
    if let Ok(name) = std::env::var("HALVEX_SNIP_TOOL") {
        if let Some(tool) = Tool::ALL.into_iter().find(|t| format!("{t:?}").to_lowercase() == name.to_lowercase()) {
            script.push((0, Msg::Tool(tool)));
            if std::env::var_os("HALVEX_SNIP_OPEN").is_some() {
                script.push((0, Msg::Group(tool.group())));
            }
        }
    }
    let action = match std::env::var("HALVEX_SNIP_ACTION").as_deref() {
        Ok("copy") => Some(Msg::Copy),
        Ok("save") => Some(Msg::Save),
        Ok("pin") => Some(Msg::Pin),
        Ok("edit") => Some(Msg::EditWindow),
        Ok("text") => Some(Msg::ReadText),
        Ok("qr") => Some(Msg::ReadQr),
        _ => None,
    };
    if let Some(action) = action {
        let wait = std::env::var("HALVEX_SNIP_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
        script.push((wait, action));
    }
    script
}

#[cfg(test)]
#[allow(unused_must_use)]
mod tests {
    #[test]
    fn one_monitor_is_the_whole_desktop_picture() {
        let crops = workspace_crops((1920, 1080), &[("eDP-1".into(), 0, 0, 1920.0, 1080.0)]);
        assert_eq!(crops, vec![("eDP-1".to_string(), (0, 0, 1920, 1080))]);
    }

    #[test]
    fn monitors_are_cut_out_of_the_desktop_picture_where_they_sit() {
        // Two monitors side by side on one scale (2 pixels per logical pixel): 3200 × 1080 logical, 6400 × 2160 px.
        let layout = [("L".to_string(), 0, 0, 1920.0, 1080.0), ("R".to_string(), 1920, 0, 1280.0, 1024.0)];
        let crops = workspace_crops((6400, 2160), &layout);
        assert_eq!(crops[0], ("L".to_string(), (0, 0, 3840, 2160)));
        assert_eq!(crops[1], ("R".to_string(), (3840, 0, 2560, 2048)));
    }

    #[test]
    fn a_monitor_at_negative_coordinates_still_starts_at_the_picture_edge() {
        let layout = [("A".to_string(), -1920, 0, 1920.0, 1080.0), ("B".to_string(), 0, 0, 1920.0, 1080.0)];
        let crops = workspace_crops((3840, 1080), &layout);
        assert_eq!(crops[0].1, (0, 0, 1920, 1080));
        assert_eq!(crops[1].1, (1920, 0, 1920, 1080));
    }

    use super::*;

    fn snip() -> Snip {
        let outputs = [Output {
            name: "A".into(),
            description: String::new(),
            x: 0,
            y: 0,
            width: 200,
            height: 100,
            scale: 1.0,
            refresh_hz: None,
        }];
        Snip::new(Settings::default(), &outputs)
    }

    fn arrow() -> Shape {
        Shape { kind: Kind::Arrow((0.0, 0.0), (10.0, 10.0)), color: COLORS[0], width: 3.0 }
    }

    fn square(x: f64) -> Shape {
        Shape { kind: Kind::Highlight(Rect { x, y: 10.0, w: 20.0, h: 20.0 }), color: COLORS[1], width: 3.0 }
    }

    #[test]
    fn moving_markup_can_be_undone_and_a_plain_click_leaves_nothing_to_undo() {
        let mut s = snip();
        let _ = s.update(Msg::Commit(square(10.0)));
        let _ = s.update(Msg::Commit(square(100.0)));
        let before = s.shapes.clone();
        let _ = s.update(Msg::MoveBegin(0));
        let _ = s.update(Msg::MoveBy(5.0, 2.0));
        let _ = s.update(Msg::MoveBy(30.0, 4.0));
        let _ = s.update(Msg::MoveEnd);
        assert_eq!(s.shapes[0], before[0].shifted(30.0, 4.0), "it follows the pointer from where it was taken, not step by step");
        assert_eq!(s.shapes[1], before[1]);
        let _ = s.update(Msg::Undo);
        assert_eq!(s.shapes, before);
        let _ = s.update(Msg::Redo);
        assert_eq!(s.shapes[0], before[0].shifted(30.0, 4.0));
        // A click without moving adds nothing to undo.
        let depth = s.past.len();
        let _ = s.update(Msg::MoveBegin(1));
        let _ = s.update(Msg::MoveEnd);
        assert_eq!(s.past.len(), depth);
    }

    #[test]
    fn copying_and_deleting_markup_work_on_the_chosen_one_and_undo() {
        let mut s = snip();
        let _ = s.update(Msg::Commit(square(10.0)));
        let _ = s.update(Msg::Commit(square(100.0)));
        // Nothing chosen: nothing happens.
        let _ = s.update(Msg::Delete);
        let _ = s.update(Msg::Duplicate);
        assert_eq!(s.shapes.len(), 2);
        let _ = s.update(Msg::Pick(Some(0)));
        let _ = s.update(Msg::Duplicate);
        assert_eq!(s.shapes.len(), 3);
        assert_eq!(s.shapes[2], square(10.0).shifted(18.0, 18.0));
        assert_eq!(s.picked, Some(2), "the copy is the chosen one");
        let _ = s.update(Msg::Delete);
        assert_eq!((s.shapes.len(), s.picked), (2, None));
        let _ = s.update(Msg::Undo);
        assert_eq!(s.shapes.len(), 3);
        let _ = s.update(Msg::Undo);
        assert_eq!(s.shapes.len(), 2);
        // A choice past the end is ignored.
        let _ = s.update(Msg::Pick(Some(9)));
        assert_eq!(s.picked, None);
    }

    #[test]
    fn numbers_count_on_from_the_highest_and_reuse_after_an_undo() {
        let mut s = snip();
        assert_eq!(s.next_number(), 1);
        let number = |n| Shape { kind: Kind::Number { at: (5.0, 5.0), n }, color: COLORS[0], width: 3.0 };
        let _ = s.update(Msg::Commit(number(1)));
        let _ = s.update(Msg::Commit(Shape { kind: Kind::NumberArrow { at: (5.0, 5.0), to: (50.0, 50.0), n: 2 }, color: COLORS[0], width: 3.0 }));
        assert_eq!(s.next_number(), 3);
        let _ = s.update(Msg::Undo);
        assert_eq!(s.next_number(), 2);
    }

    #[test]
    fn a_callout_asks_for_text_and_keeps_its_pointer() {
        let mut s = snip();
        let _ = s.update(Msg::CalloutAt((10.0, 10.0), (90.0, 60.0), true));
        let _ = s.update(Msg::TextInput("look here".into()));
        let _ = s.update(Msg::TextCommit);
        assert_eq!(s.shapes.len(), 1);
        assert!(matches!(&s.shapes[0].kind, Kind::Callout { tip, arrow: true, text, .. } if *tip == (90.0, 60.0) && text == "look here"));
        // Cancelled, or left empty, it makes nothing and the next plain text is plain.
        let _ = s.update(Msg::CalloutAt((10.0, 10.0), (90.0, 60.0), false));
        let _ = s.update(Msg::TextCancel);
        let _ = s.update(Msg::TextAt((5.0, 5.0)));
        let _ = s.update(Msg::TextInput("plain".into()));
        let _ = s.update(Msg::TextCommit);
        assert!(matches!(&s.shapes[1].kind, Kind::Text { .. }));
        assert_eq!(s.shapes.len(), 2);
    }

    #[test]
    fn a_group_button_chooses_its_last_tool_and_a_second_press_opens_the_rest() {
        use super::shape::Group;
        let mut s = snip();
        let _ = s.update(Msg::Group(Group::Lines));
        assert_eq!(s.tool, Tool::Line);
        assert_eq!(s.open_group, None);
        // Pressing the chosen group's button opens its other tools; pressing again closes them.
        let _ = s.update(Msg::Group(Group::Lines));
        assert_eq!(s.open_group, Some(Group::Lines));
        let _ = s.update(Msg::Tool(Tool::DoubleArrow));
        assert_eq!((s.tool, s.open_group), (Tool::DoubleArrow, None));
        // Leaving the group and coming back finds the tool that was last used there.
        let _ = s.update(Msg::Group(Group::Pens));
        assert_eq!(s.tool, Tool::Pen);
        let _ = s.update(Msg::Group(Group::Lines));
        assert_eq!(s.tool, Tool::DoubleArrow);
        // A group with one tool never opens.
        let _ = s.update(Msg::Group(Group::Pick));
        let _ = s.update(Msg::Group(Group::Pick));
        assert_eq!(s.open_group, None);
    }

    #[test]
    fn detaching_keeps_the_area_and_moves_the_markup_with_it() {
        let mut s = snip();
        let rgba: Vec<u8> = (0..200 * 100).flat_map(|i| [(i % 200) as u8, (i / 200) as u8, 7, 255]).collect();
        s.frames.insert("A".into(), Arc::new(Frame { width: 200, height: 100, rgba, logical: (200.0, 100.0) }));
        s.update(Msg::Select("A".into(), Some(Rect { x: 50.0, y: 20.0, w: 80.0, h: 40.0 })));
        s.update(Msg::Commit(Shape { kind: Kind::Rect(Rect { x: 60.0, y: 30.0, w: 10.0, h: 10.0 }), color: COLORS[1], width: 4.0 }));
        let (_, outcome) = s.update(Msg::EditWindow);
        assert!(matches!(outcome, Outcome::Detach));
        let d = s.detached().expect("an area is selected");
        assert!(d.windowed && d.ready());
        assert_eq!(d.outputs, vec![(Snip::WINDOW.to_string(), (80.0, 40.0))]);
        // The first pixel of the new picture is the pixel at (50, 20) of the old one.
        assert_eq!(&d.frames[Snip::WINDOW].rgba[..3], &[50, 20, 7]);
        // The markup moved by the crop origin and is still a shape that can be undone.
        assert_eq!(d.shapes[0].kind, Kind::Rect(Rect { x: 10.0, y: 10.0, w: 10.0, h: 10.0 }));
        assert_eq!((d.shapes[0].color, d.shapes[0].width), (COLORS[1], 4.0));
        assert!(d.can_undo());
        // Editing in a window cannot be detached again, and without a selection there is nothing to detach.
        let mut d = d;
        assert!(matches!(d.update(Msg::EditWindow).1, Outcome::None));
        assert!(snip().detached().is_none());
    }

    #[test]
    fn zoom_steps_start_from_what_is_on_screen() {
        let mut s = snip();
        s.shown_zoom.set(0.5);
        s.update(Msg::ZoomIn);
        assert_eq!(s.zoom, Some(0.625));
        s.shown_zoom.set(1.0);
        s.update(Msg::ZoomOut);
        assert_eq!(s.zoom, Some(0.8));
        s.update(Msg::ZoomActual);
        assert_eq!(s.zoom, Some(1.0));
        s.update(Msg::ZoomFit);
        assert_eq!(s.zoom, None);
        // Never beyond the limits, however many steps.
        s.shown_zoom.set(8.0);
        s.update(Msg::ZoomIn);
        assert_eq!(s.zoom, Some(8.0));
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let mut s = snip();
        s.update(Msg::Commit(arrow()));
        s.update(Msg::Commit(arrow()));
        s.update(Msg::Undo);
        assert_eq!((s.shapes.len(), s.can_redo()), (1, true));
        s.update(Msg::Redo);
        assert_eq!((s.shapes.len(), s.can_redo()), (2, false));
        // A new shape forgets what was undone.
        s.update(Msg::Undo);
        s.update(Msg::Commit(arrow()));
        assert!(!s.can_redo());
    }

    #[test]
    fn typing_commits_text_and_blank_text_is_dropped() {
        let mut s = snip();
        let _ = s.update(Msg::TextAt((5.0, 5.0)));
        s.update(Msg::TextInput("hello".into()));
        s.update(Msg::TextCommit);
        assert_eq!(s.shapes.len(), 1);
        let _ = s.update(Msg::TextAt((9.0, 9.0)));
        s.update(Msg::TextInput("   ".into()));
        s.update(Msg::TextCommit);
        assert_eq!(s.shapes.len(), 1);
    }

    #[test]
    fn undo_first_cancels_the_text_being_typed() {
        let mut s = snip();
        s.update(Msg::Commit(arrow()));
        let _ = s.update(Msg::TextAt((5.0, 5.0)));
        s.update(Msg::Undo);
        assert!(s.text.is_none());
        assert_eq!(s.shapes.len(), 1);
    }

    #[test]
    fn moving_to_another_monitor_drops_the_markup() {
        let mut s = snip();
        s.update(Msg::Select("A".into(), Some(Rect { x: 0.0, y: 0.0, w: 50.0, h: 50.0 })));
        s.update(Msg::Commit(arrow()));
        s.update(Msg::Select("B".into(), Some(Rect { x: 0.0, y: 0.0, w: 50.0, h: 50.0 })));
        assert!(s.shapes.is_empty());
    }

    #[test]
    fn select_all_covers_the_monitor() {
        let mut s = snip();
        s.update(Msg::SelectAll);
        assert_eq!(s.sel, Some(Rect { x: 0.0, y: 0.0, w: 200.0, h: 100.0 }));
        assert_eq!(s.active.as_deref(), Some("A"));
    }
}
