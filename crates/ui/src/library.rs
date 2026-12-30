//! The recordings library: what is on disk, how it is searched and sorted, and what can be done to a file.

use crate::{
    app::Message,
    ext, notify,
};
use iced::{widget::image, Task};
use halvex_core::{
    config::Container,
    media::{self, Squeeze},
    recording,
    storage::{self, Entry, MediaInfo},
    tidy::Index,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::SystemTime,
};

/// Which recordings the list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Favorites,
    Tag(String),
}

/// What an edit or export makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Make {
    Cut,
    Gif,
    Compress,
    Convert,
}

/// The options of the edit and export panel for the recording that is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub start: f64,
    pub end: f64,
    /// Cut on the exact frame (re-encodes) instead of the nearest key frame (instant).
    pub exact: bool,
    pub gif_fps: u32,
    pub gif_width: u32,
    pub squeeze: Squeeze,
    /// 0 keeps the size.
    pub height: u32,
    pub container: Container,
}

impl Default for Edit {
    fn default() -> Self {
        Self { start: 0.0, end: 0.0, exact: true, gif_fps: 15, gif_width: 640, squeeze: Squeeze::Balanced, height: 0, container: Container::Mp4 }
    }
}

/// Work in progress: what it is, how far it is, and the switch that stops it.
pub struct Running {
    pub label: String,
    pub progress: f32,
    pub cancel: Arc<AtomicBool>,
}

/// The first and last frame of the part to keep, as small pictures.
#[derive(Clone, Default)]
pub struct Frames {
    pub start: Option<image::Handle>,
    pub end: Option<image::Handle>,
}

/// `file:///…` as the clipboard wants it, with the characters a path may hold but a URI may not escaped.
pub fn uri_list(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out.push_str("\r\n");
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Newest,
    Oldest,
    Name,
    Largest,
    Longest,
}

impl Sort {
    pub const ALL: [Sort; 5] = [Sort::Newest, Sort::Oldest, Sort::Name, Sort::Largest, Sort::Longest];
}

impl std::fmt::Display for Sort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Sort::Newest => "Newest first",
            Sort::Oldest => "Oldest first",
            Sort::Name => "Name",
            Sort::Largest => "Largest",
            Sort::Longest => "Longest",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Videos,
    Screenshots,
}

/// One screenshot on disk, with a small preview once it has been decoded.
#[derive(Clone, Debug)]
pub struct Shot {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub thumb: Option<image::Handle>,
}

/// The newest screenshots shown; older ones stay on disk.
const SHOTS_SHOWN: usize = 60;

#[derive(Clone, Debug)]
pub enum Msg {
    Tab(Tab),
    ShotsListed(u64, Vec<(PathBuf, u64, SystemTime)>),
    ShotThumb(u64, PathBuf, Option<image::Handle>),
    ShotCopy(PathBuf),
    ShotTrash(PathBuf),
    Listed(u64, Vec<(PathBuf, u64, SystemTime)>, Vec<PathBuf>),
    Detail(u64, PathBuf, Option<MediaInfo>, Option<PathBuf>),
    Open(PathBuf),
    Close,
    Play(PathBuf),
    PlayTick,
    PlayToggle,
    PlaySeek(f64),
    PlaySeekRelease,
    PlayStop,
    PlayFullscreen(bool),
    /// Hand the file to the desktop's default player.
    PlayExternal(PathBuf),
    Reveal(PathBuf),
    StartRename(PathBuf),
    RenameInput(String),
    CommitRename,
    CancelRename,
    AskDelete(PathBuf),
    ConfirmDelete,
    CancelDelete,
    Search(String),
    SortBy(Sort),
    SetGrid(bool),
    Recover,
    Refresh,
    Notice(String),
    // Organising
    Favorite(PathBuf),
    TagInput(String),
    AddTags(PathBuf),
    RemoveTag(PathBuf, String),
    SetFilter(Filter),
    // Editing and exporting
    EditStart(f64),
    EditEnd(f64),
    /// A slider was let go: show the frames at the new ends.
    EditRelease,
    EditExact(bool),
    GifFps(u32),
    GifWidth(u32),
    SetSqueeze(Squeeze),
    SetHeight(u32),
    SetContainer(Container),
    Make(PathBuf, Make),
    JobProgress(f32),
    JobDone(Result<PathBuf, String>),
    CancelJob,
    Preview(PathBuf, Option<PathBuf>, Option<PathBuf>),
    CopyFile(PathBuf),
    CopyPath(PathBuf),
}

pub enum Outcome {
    Notice(String),
}

#[derive(Clone)]
pub struct Item {
    pub entry: Entry,
    pub info: Option<MediaInfo>,
    pub thumb: Option<image::Handle>,
}

pub struct State {
    pub directory: PathBuf,
    pub items: Vec<Item>,
    pub unfinished: Vec<PathBuf>,
    pub loaded: bool,
    pub tab: Tab,
    pub shots: Vec<Shot>,
    pub query: String,
    pub sort: Sort,
    pub grid: bool,
    pub open: Option<PathBuf>,
    pub rename: Option<(PathBuf, String)>,
    pub confirm_delete: Option<PathBuf>,
    pub index: Index,
    pub filter: Filter,
    pub tag_input: String,
    pub edit: Edit,
    pub running: Option<Running>,
    pub frames: Frames,
    pub player: Option<crate::player::Player>,
    revision: u64,
}

impl State {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            items: Vec::new(),
            unfinished: Vec::new(),
            loaded: false,
            tab: Tab::Videos,
            shots: Vec::new(),
            query: String::new(),
            sort: Sort::Newest,
            grid: true,
            open: None,
            rename: None,
            confirm_delete: None,
            index: Index::load(),
            filter: Filter::All,
            tag_input: String::new(),
            edit: Edit::default(),
            running: None,
            frames: Frames::default(),
            player: None,
            revision: 0,
        }
    }

    pub fn item(&self, path: &PathBuf) -> Option<&Item> {
        self.items.iter().find(|i| &i.entry.path == path)
    }

    /// The items matching the search, in the chosen order.
    pub fn visible(&self) -> Vec<&Item> {
        let query = self.query.trim().to_lowercase();
        let mut list: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| match &self.filter {
                Filter::All => true,
                Filter::Favorites => self.index.is_favorite(&i.entry.path),
                Filter::Tag(tag) => self.index.meta(&i.entry.path).tags.contains(tag),
            })
            .filter(|i| {
                query.is_empty()
                    || i.entry.path.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().contains(&query))
                    || self.index.meta(&i.entry.path).tags.iter().any(|t| t.contains(&query))
            })
            .collect();
        let seconds = |i: &Item| i.info.as_ref().map_or(0.0, |m| m.seconds);
        match self.sort {
            Sort::Newest => list.sort_by_key(|i| std::cmp::Reverse(i.entry.modified)),
            Sort::Oldest => list.sort_by_key(|i| i.entry.modified),
            Sort::Name => list.sort_by_key(|i| i.entry.path.file_name().map(|n| n.to_ascii_lowercase())),
            Sort::Largest => list.sort_by_key(|i| std::cmp::Reverse(i.entry.size)),
            Sort::Longest => list.sort_by(|a, b| seconds(b).total_cmp(&seconds(a))),
        }
        list
    }

    /// Re-reads the folder, then fills in details and thumbnails one file at a time.
    pub fn refresh(&mut self) -> Task<Message> {
        self.revision += 1;
        let (dir, revision) = (self.directory.clone(), self.revision);
        let have: Vec<(PathBuf, u64)> = self.shots.iter().filter(|s| s.thumb.is_some()).map(|s| (s.path.clone(), s.size)).collect();
        std::thread::spawn(move || list_shots(revision, &have));
        std::thread::spawn(move || {
            let entries = storage::scan(&dir);
            let unfinished = recording::leftovers(&dir).into_iter().map(|l| l.partial).collect();
            let known = entries.clone();
            ext::emit(Message::Library(Msg::Listed(
                revision,
                entries.into_iter().map(|e| (e.path, e.size, e.modified)).collect(),
                unfinished,
            )));
            for entry in known {
                let info = storage::probe(&entry.path).ok();
                let thumb = storage::thumbnail(&entry).ok();
                ext::emit(Message::Library(Msg::Detail(revision, entry.path, info, thumb)));
            }
        });
        Task::none()
    }

    fn save_index(&self) {
        if let Err(e) = self.index.save() {
            tracing::warn!("could not save tags and favourites: {e}");
        }
    }

    /// Cuts the first and last frame of the part to keep out of the recording, in the background.
    fn preview(&self, path: &Path) -> Task<Message> {
        let (path, start, end) = (path.to_path_buf(), self.edit.start, (self.edit.end - 0.1).max(self.edit.start));
        std::thread::spawn(move || {
            let (a, b) = (media::frame_at(&path, start), media::frame_at(&path, end));
            ext::emit(Message::Library(Msg::Preview(path, a, b)));
        });
        Task::none()
    }

    /// Starts an edit or export of the recording at `path`.
    fn make(&mut self, path: &Path, what: Make) -> Option<Outcome> {
        if self.running.is_some() {
            return Some(Outcome::Notice("Wait for the current job to finish, or cancel it.".into()));
        }
        let info = self.item(&path.to_path_buf()).and_then(|i| i.info.clone())?;
        let e = &self.edit;
        let job = match what {
            Make::Cut => media::Job::Trim { start: e.start, end: e.end, exact: e.exact },
            Make::Gif => media::Job::Gif { start: e.start, end: e.end, fps: e.gif_fps, width: e.gif_width },
            Make::Compress => media::Job::Compress { squeeze: e.squeeze, max_height: e.height, container: e.container },
            Make::Convert => media::Job::Convert { container: e.container },
        };
        let plan = match media::plan(path, &job, &info) {
            Ok(plan) => plan,
            Err(e) => return Some(Outcome::Notice(format!("{e:#}"))),
        };
        let label = match what {
            Make::Cut => "Cutting",
            Make::Gif => "Making a GIF",
            Make::Compress => "Making a smaller copy",
            Make::Convert => "Converting",
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.running = Some(Running { label: label.to_string(), progress: 0.0, cancel: cancel.clone() });
        std::thread::spawn(move || {
            let mut last = -1.0_f32;
            let result = media::run(
                &plan,
                |p| {
                    if p - last >= 0.01 {
                        last = p;
                        ext::emit(Message::Library(Msg::JobProgress(p)));
                    }
                },
                &cancel,
            );
            ext::emit(Message::Library(Msg::JobDone(result.map_err(|e| format!("{e:#}")))));
        });
        None
    }

    pub fn update(&mut self, msg: Msg) -> (Task<Message>, Option<Outcome>) {
        let mut outcome = None;
        let mut task = Task::none();
        match msg {
            Msg::Tab(tab) => self.tab = tab,
            Msg::ShotsListed(revision, files) => {
                if revision == self.revision {
                    let old = std::mem::take(&mut self.shots);
                    self.shots = files
                        .into_iter()
                        .map(|(path, size, modified)| Shot {
                            thumb: old.iter().find(|s| s.path == path && s.size == size).and_then(|s| s.thumb.clone()),
                            path,
                            size,
                            modified,
                        })
                        .collect();
                }
            }
            Msg::ShotThumb(revision, path, handle) => {
                if revision == self.revision {
                    if let Some(shot) = self.shots.iter_mut().find(|s| s.path == path) {
                        shot.thumb = handle;
                    }
                }
            }
            Msg::ShotCopy(path) => {
                std::thread::spawn(move || {
                    let text = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::snip::clipboard_image(&b)) {
                        Ok(()) => "Copied the screenshot to the clipboard".to_string(),
                        Err(e) => format!("Could not copy: {e}"),
                    };
                    ext::emit(Message::Library(Msg::Notice(text)));
                });
            }
            Msg::ShotTrash(path) => match trash::delete(&path) {
                Ok(()) => {
                    self.shots.retain(|s| s.path != path);
                    outcome = Some(Outcome::Notice("Moved the screenshot to the trash".into()));
                }
                Err(e) => outcome = Some(Outcome::Notice(format!("Could not delete: {e}"))),
            },
            Msg::Listed(revision, entries, unfinished) => {
                if revision == self.revision {
                    let old = std::mem::take(&mut self.items);
                    self.items = entries
                        .into_iter()
                        .map(|(path, size, modified)| {
                            let previous = old.iter().find(|i| i.entry.path == path && i.entry.size == size);
                            Item {
                                info: previous.and_then(|i| i.info.clone()),
                                thumb: previous.and_then(|i| i.thumb.clone()),
                                entry: Entry { path, size, modified },
                            }
                        })
                        .collect();
                    self.unfinished = unfinished;
                    self.loaded = true;
                    if self.open.as_ref().is_some_and(|p| self.item(p).is_none()) {
                        self.open = None;
                    }
                }
            }
            Msg::Detail(revision, path, info, thumb) => {
                if revision == self.revision {
                    if let Some(item) = self.items.iter_mut().find(|i| i.entry.path == path) {
                        item.info = info;
                        item.thumb = thumb.map(image::Handle::from_path);
                    }
                    if self.open.as_ref() == Some(&path) && self.edit.end <= 0.0 {
                        self.edit.end = self.item(&path).and_then(|i| i.info.as_ref()).map_or(0.0, |m| m.seconds);
                        task = self.preview(&path);
                    }
                }
            }
            Msg::Open(path) => {
                let seconds = self.item(&path).and_then(|i| i.info.as_ref()).map_or(0.0, |m| m.seconds);
                self.edit = Edit { end: seconds, container: container_of(&path), ..Edit::default() };
                self.frames = Frames::default();
                self.player = None;
                self.tag_input.clear();
                self.open = Some(path.clone());
                if seconds > 0.0 {
                    task = self.preview(&path);
                }
            }
            Msg::Close => {
                self.player = None;
                self.open = None;
                self.rename = None;
                self.confirm_delete = None;
            }
            Msg::Play(path) => {
                let seconds = self.item(&path).and_then(|i| i.info.as_ref()).map_or(0.0, |m| m.seconds);
                match crate::player::Player::open(&path, seconds) {
                    Ok(p) => {
                        self.open = Some(path);
                        self.player = Some(p);
                    }
                    Err(e) => {
                        tracing::warn!("in-app playback failed, using the default player: {e}");
                        notify::open(&path);
                    }
                }
            }
            Msg::PlayTick => {
                if let Some(p) = &mut self.player {
                    p.tick();
                }
            }
            Msg::PlayToggle => {
                if let Some(p) = &mut self.player {
                    p.toggle();
                }
            }
            Msg::PlaySeek(v) => {
                if let Some(p) = &mut self.player {
                    p.scrubbing = true;
                    p.position = v;
                }
            }
            Msg::PlaySeekRelease => {
                if let Some(p) = &mut self.player {
                    let to = p.position;
                    p.scrubbing = false;
                    p.seek(to);
                }
            }
            Msg::PlayStop => self.player = None,
            Msg::PlayFullscreen(on) => {
                if let Some(p) = &mut self.player {
                    p.set_fullscreen(on);
                }
            }
            Msg::PlayExternal(path) => notify::open(&path),
            Msg::Reveal(path) => {
                if let Some(dir) = path.parent() {
                    notify::open(dir);
                }
            }
            Msg::StartRename(path) => {
                let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                self.rename = Some((path, stem));
            }
            Msg::RenameInput(text) => {
                if let Some((_, current)) = &mut self.rename {
                    *current = text;
                }
            }
            Msg::CancelRename => self.rename = None,
            Msg::CommitRename => {
                if let Some((path, stem)) = self.rename.take() {
                    match storage::rename(&path, &stem) {
                        Ok(new_path) => {
                            self.index.renamed(&path, &new_path);
                            self.save_index();
                            if self.open.as_ref() == Some(&path) {
                                self.open = Some(new_path);
                            }
                            task = self.refresh();
                        }
                        Err(e) => outcome = Some(Outcome::Notice(format!("Could not rename: {e:#}"))),
                    }
                }
            }
            Msg::AskDelete(path) => self.confirm_delete = Some(path),
            Msg::CancelDelete => self.confirm_delete = None,
            Msg::ConfirmDelete => {
                if let Some(path) = self.confirm_delete.take() {
                    match trash::delete(&path) {
                        Ok(()) => {
                            self.index.forget(&path);
                            self.save_index();
                            if self.open.as_ref() == Some(&path) {
                                self.open = None;
                            }
                            task = self.refresh();
                        }
                        Err(e) => outcome = Some(Outcome::Notice(format!("Could not delete: {e}"))),
                    }
                }
            }
            Msg::Search(text) => self.query = text,
            Msg::SortBy(sort) => self.sort = sort,
            Msg::SetGrid(grid) => self.grid = grid,
            Msg::Recover => {
                let dir = self.directory.clone();
                std::thread::spawn(move || {
                    let mut first_failure = None;
                    for leftover in recording::leftovers(&dir) {
                        if let Err(e) = recording::finalize(&leftover.partial, &leftover.destination, None) {
                            first_failure.get_or_insert(e.to_string());
                        }
                    }
                    if let Some(text) = first_failure {
                        ext::emit(Message::Library(Msg::Notice(text)));
                    }
                    ext::emit(Message::Library(Msg::Refresh));
                });
            }
            Msg::Refresh => task = self.refresh(),
            Msg::Notice(text) => {
                self.unfinished.retain(|p| p.exists());
                outcome = Some(Outcome::Notice(text));
            }
            Msg::Favorite(path) => {
                let now = !self.index.is_favorite(&path);
                self.index.set_favorite(&path, now);
                self.save_index();
            }
            Msg::TagInput(text) => self.tag_input = text,
            Msg::AddTags(path) => {
                let text = std::mem::take(&mut self.tag_input);
                for tag in text.split(',') {
                    self.index.add_tag(&path, tag);
                }
                self.save_index();
            }
            Msg::RemoveTag(path, tag) => {
                self.index.remove_tag(&path, &tag);
                self.save_index();
                if matches!(&self.filter, Filter::Tag(t) if self.index.tags().iter().all(|(x, _)| x != t)) {
                    self.filter = Filter::All;
                }
            }
            Msg::SetFilter(filter) => self.filter = filter,
            Msg::EditStart(v) => {
                self.edit.start = v.min(self.edit.end - 0.2).max(0.0);
            }
            Msg::EditEnd(v) => {
                let total = self.open.as_ref().and_then(|p| self.item(p)).and_then(|i| i.info.as_ref()).map_or(v, |m| m.seconds);
                self.edit.end = v.max(self.edit.start + 0.2).min(total.max(0.2));
            }
            Msg::EditRelease => {
                if let Some(path) = self.open.clone() {
                    task = self.preview(&path);
                }
            }
            Msg::EditExact(v) => self.edit.exact = v,
            Msg::GifFps(v) => self.edit.gif_fps = v,
            Msg::GifWidth(v) => self.edit.gif_width = v,
            Msg::SetSqueeze(v) => self.edit.squeeze = v,
            Msg::SetHeight(v) => self.edit.height = v,
            Msg::SetContainer(v) => self.edit.container = v,
            Msg::Make(path, what) => outcome = self.make(&path, what),
            Msg::JobProgress(p) => {
                if let Some(run) = &mut self.running {
                    run.progress = p;
                }
            }
            Msg::JobDone(result) => {
                self.running = None;
                task = self.refresh();
                outcome = Some(Outcome::Notice(match result {
                    Ok(path) => format!("Saved {}", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())),
                    Err(e) if e == "cancelled" => "Cancelled. Nothing was saved.".to_string(),
                    Err(e) => format!("Could not finish: {e}"),
                }));
            }
            Msg::CancelJob => {
                if let Some(run) = &self.running {
                    run.cancel.store(true, Ordering::SeqCst);
                }
            }
            Msg::Preview(path, start, end) => {
                // Only for the recording that is open now; a late answer for another one is dropped.
                if self.open.as_ref() == Some(&path) {
                    self.frames = Frames {
                        start: start.map(image::Handle::from_path),
                        end: end.map(image::Handle::from_path),
                    };
                }
            }
            Msg::CopyFile(path) => {
                std::thread::spawn(move || {
                    let text = match crate::snip::clipboard_files(&uri_list(&path)) {
                        Ok(()) => "Copied the file. Paste it into a chat or a folder.".to_string(),
                        Err(e) => format!("Could not copy: {e}"),
                    };
                    ext::emit(Message::Library(Msg::Notice(text)));
                });
            }
            Msg::CopyPath(path) => return (iced::clipboard::write(path.display().to_string()), Some(Outcome::Notice("Copied the file's location".into()))),
        }
        (task, outcome)
    }
}


/// Lists the screenshots folder (newest first) and then decodes a small preview of each one.
fn list_shots(revision: u64, have: &[(PathBuf, u64)]) {
    let Ok(read) = std::fs::read_dir(crate::screenshot::directory()) else {
        ext::emit(Message::Library(Msg::ShotsListed(revision, Vec::new())));
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((e.path(), meta.len(), meta.modified().ok()?))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.2));
    files.truncate(SHOTS_SHOWN);
    ext::emit(Message::Library(Msg::ShotsListed(revision, files.clone())));
    for (path, size, _) in files {
        if have.iter().any(|(p, s)| *p == path && *s == size) {
            continue;
        }
        let thumb = thumbnail(&path);
        ext::emit(Message::Library(Msg::ShotThumb(revision, path, thumb)));
    }
}

fn thumbnail(path: &std::path::Path) -> Option<image::Handle> {
    let img = ::image::open(path).ok()?.to_rgba8();
    // Cut the middle 16:9 out of the picture, so every card is the same shape whatever the screenshot was.
    let (iw, ih) = (img.width().max(1), img.height().max(1));
    let (cw, ch) = if u64::from(iw) * 9 > u64::from(ih) * 16 { ((u64::from(ih) * 16 / 9).max(1) as u32, ih) } else { (iw, (u64::from(iw) * 9 / 16).max(1) as u32) };
    let cut = ::image::imageops::crop_imm(&img, (iw - cw) / 2, (ih - ch) / 2, cw, ch).to_image();
    let small = ::image::imageops::thumbnail(&cut, 480, 270);
    Some(image::Handle::from_rgba(small.width(), small.height(), small.into_raw()))
}

fn container_of(path: &Path) -> Container {
    path.extension().and_then(|e| e.to_str()).and_then(Container::from_extension).unwrap_or(Container::Mp4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_becomes_a_clipboard_uri() {
        assert_eq!(uri_list(Path::new("/home/a/Videos/My clip (1).mp4")), "file:///home/a/Videos/My%20clip%20%281%29.mp4\r\n");
        assert_eq!(uri_list(Path::new("/x/é.mp4")), "file:///x/%C3%A9.mp4\r\n");
    }

    #[test]
    fn the_cut_never_crosses_itself_or_leaves_the_clip() {
        let mut st = State::new(PathBuf::from("/nonexistent"));
        let path = PathBuf::from("/v/a.mp4");
        st.items.push(Item {
            entry: Entry { path: path.clone(), size: 1, modified: SystemTime::UNIX_EPOCH },
            info: Some(MediaInfo { seconds: 10.0, ..Default::default() }),
            thumb: None,
        });
        st.open = Some(path);
        st.edit.end = 10.0;
        let _ = st.update(Msg::EditStart(9.9));
        assert!(st.edit.start <= st.edit.end - 0.2 + 1e-9);
        let _ = st.update(Msg::EditEnd(50.0));
        assert_eq!(st.edit.end, 10.0);
        let _ = st.update(Msg::EditStart(2.0));
        let _ = st.update(Msg::EditEnd(1.0));
        assert!(st.edit.end >= 2.2 - 1e-9);
    }

    #[test]
    fn favourites_and_tags_filter_the_list() {
        let mut st = State::new(PathBuf::from("/nonexistent"));
        st.index = Index::default();
        let (a, b) = (PathBuf::from("/v/a.mp4"), PathBuf::from("/v/b.mp4"));
        for p in [&a, &b] {
            st.items.push(Item { entry: Entry { path: p.clone(), size: 1, modified: SystemTime::UNIX_EPOCH }, info: None, thumb: None });
        }
        st.index.set_favorite(&a, true);
        st.index.add_tag(&b, "demo");
        st.filter = Filter::Favorites;
        assert_eq!(st.visible().len(), 1);
        st.filter = Filter::Tag("demo".into());
        assert_eq!(st.visible()[0].entry.path, b);
        st.filter = Filter::All;
        st.query = "demo".into();
        assert_eq!(st.visible().len(), 1, "the search also looks at tags");
    }
}
