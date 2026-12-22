//! The recordings library: what is on disk, how it is searched and sorted, and what can be done to a file.

use crate::{
    app::Message,
    ext, notify,
};
use iced::{widget::image, Task};
use halvex_core::{
    recording,
    storage::{self, Entry, MediaInfo},
};
use std::{path::PathBuf, time::SystemTime};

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
            .filter(|i| {
                query.is_empty()
                    || i.entry
                        .path
                        .file_stem()
                        .is_some_and(|s| s.to_string_lossy().to_lowercase().contains(&query))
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
                }
            }
            Msg::Open(path) => self.open = Some(path),
            Msg::Close => {
                self.open = None;
                self.rename = None;
                self.confirm_delete = None;
            }
            Msg::Play(path) => notify::open(&path),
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
    let (w, h) = (480, (u64::from(img.height()) * 480 / u64::from(img.width().max(1))).max(1) as u32);
    let small = ::image::imageops::thumbnail(&img, w, h);
    Some(image::Handle::from_rgba(small.width(), small.height(), small.into_raw()))
}
