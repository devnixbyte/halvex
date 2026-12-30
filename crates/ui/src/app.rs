//! The application: recording state machine, windows and settings.

use crate::{
    snip::{self, Snip},
    cli::{self, Cli, Command},
    ext, keys, library,
    notify,
    region::Rect,
    screenshot, status,
    style::{Look, ToastKind},
    tray, views,
};
use iced::{window::Id, Element, Subscription, Task};
use iced_layershell::{
    actions::IcedXdgWindowSettings,
    reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption},
    to_layer_message,
};
use halvex_core::{
    audio::devices::{self, AudioDevices, Camera},
    config::{Appearance, Container, Corner, Density, PanelMode, Quality, Settings, Source, Theme as ThemeChoice},
    encoder,
    desktop,
    niri::{self, Output},
    recording::{self, AudioKind, Event, Prepared, Recorder, Region},
};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub static CLI: OnceLock<Cli> = OnceLock::new();

/// Lets a value that is neither `Clone` nor `Debug` travel in a message; the receiver takes it once.
pub struct Shared<T>(Arc<Mutex<Option<T>>>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new(Some(value))))
    }

    pub fn take(&self) -> Option<T> {
        self.0.lock().ok()?.take()
    }
}

impl<T> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(std::any::type_name::<T>())
    }
}

type PrepareResult = Result<(Prepared, BTreeMap<String, String>), String>;

/// A running audio test: what is listened to, and the loudest recent peak for the marker.
pub struct AudioTest {
    pub system: bool,
    /// The device it was started for; the test ends if the choice changes.
    pub device: String,
    pub meter: halvex_core::audio::meter::Meter,
    pub hold_db: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Selecting,
    /// Waiting for the portal.
    Preparing,
    Countdown(u32),
    Starting,
    Recording,
    Paused,
    Finishing,
}

impl Phase {
    /// A file is being written.
    pub fn is_active(self) -> bool {
        matches!(self, Phase::Recording | Phase::Paused | Phase::Finishing)
    }

    fn pending(self) -> bool {
        self.pending_like()
    }

    /// Something is being set up; the record button offers to cancel.
    pub fn pending_like(self) -> bool {
        matches!(self, Phase::Selecting | Phase::Preparing | Phase::Countdown(_) | Phase::Starting)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Record,
    Library,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Recording,
    Video,
    Audio,
    Shortcuts,
    Storage,
    Appearance,
    Niri,
    About,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 9] = [
        SettingsPage::General,
        SettingsPage::Recording,
        SettingsPage::Video,
        SettingsPage::Audio,
        SettingsPage::Shortcuts,
        SettingsPage::Storage,
        SettingsPage::Appearance,
        SettingsPage::Niri,
        SettingsPage::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsPage::General => "General",
            SettingsPage::Recording => "Recording",
            SettingsPage::Video => "Video",
            SettingsPage::Audio => "Audio",
            SettingsPage::Shortcuts => "Shortcuts",
            SettingsPage::Storage => "Storage",
            SettingsPage::Appearance => "Appearance",
            SettingsPage::Niri => match desktop::current() {
                desktop::Desktop::Kde => "KDE",
                desktop::Desktop::Niri => "Niri",
                desktop::Desktop::Other => "Desktop",
            },
            SettingsPage::About => "About",
        }
    }
}

/// One change to the settings.
#[derive(Clone, Debug)]
pub enum Change {
    Source(Source),
    Monitor(String),
    Mic(bool),
    System(bool),
    MicDevice(String),
    SystemDevice(String),
    AudioOffset(i32),
    Camera(bool),
    CameraDevice(String),
    CameraCorner(Corner),
    Height(u32),
    /// A frame rate, or `None` for "Match screen".
    Fps(Option<u32>),
    Container(Container),
    Encoder(String),
    Quality(Quality),
    Cursor(bool),
    OutputDir(PathBuf),
    Countdown(u32),
    Panel(PanelMode),
    PanelCorner(Corner),
    Notifications(bool),
    Tray(bool),
    Autostart(bool),
    Minimize(bool),
    Theme(ThemeChoice),
    Accent(String),
    Background(i32),
    Contrast(i32),
    Borders(u32),
    Radius(u32),
    Density(Density),
    Zoom(u32),
    TextSize(u32),
    CheckUpdates(bool),
    PanelInVideo(bool),
    /// All settings replaced at once (an imported file).
    Import(Box<Settings>),
    RetentionAuto(bool),
    RetentionDays(u32),
    RetentionGb(u32),
    RetentionFavs(bool),
    Shortcut(String, String),
    ResetAppearance,
}

impl Change {
    fn apply(self, s: &mut Settings) {
        match self {
            Change::Source(v) => s.source = v,
            Change::Monitor(v) => s.monitor = v,
            Change::Mic(v) => s.record_mic = v,
            Change::System(v) => s.record_system = v,
            Change::MicDevice(v) => s.mic_device = v,
            Change::SystemDevice(v) => s.system_device = v,
            Change::AudioOffset(v) => s.audio_offset_ms = v,
            Change::Camera(v) => s.camera = v,
            Change::CameraDevice(v) => s.camera_device = v,
            Change::CameraCorner(v) => s.camera_corner = v,
            Change::Height(v) => s.height = v,
            Change::Fps(Some(rate)) => {
                s.fps = rate;
                s.fps_auto = false;
            }
            Change::Fps(None) => s.fps_auto = true,
            Change::Container(v) => s.container = v,
            Change::Encoder(v) => s.encoder = v,
            Change::Quality(v) => s.quality = v,
            Change::Cursor(v) => s.show_cursor = v,
            Change::OutputDir(v) => s.output_dir = v,
            Change::Countdown(v) => s.countdown = v,
            Change::Panel(v) => s.panel = v,
            Change::PanelCorner(v) => s.panel_corner = v,
            Change::Notifications(v) => s.notifications = v,
            Change::Tray(v) => s.tray = v,
            Change::Autostart(v) => s.autostart = v,
            Change::Minimize(v) => s.minimize_on_record = v,
            Change::Theme(v) => s.theme = v,
            Change::Accent(v) => s.appearance.accent = v,
            Change::Background(v) => s.appearance.background = v,
            Change::Contrast(v) => s.appearance.contrast = v,
            Change::Borders(v) => s.appearance.borders = v,
            Change::Radius(v) => s.appearance.radius = v,
            Change::Density(v) => s.appearance.density = v,
            Change::CheckUpdates(v) => s.check_updates = v,
            Change::PanelInVideo(v) => s.panel_in_video = v,
            Change::Import(v) => *s = *v,
            Change::RetentionAuto(v) => s.retention.auto = v,
            Change::RetentionDays(v) => s.retention.max_age_days = v,
            Change::RetentionGb(v) => s.retention.max_total_gb = v,
            Change::RetentionFavs(v) => s.retention.keep_favorites = v,
            Change::Zoom(v) => s.appearance.zoom = v,
            Change::TextSize(v) => s.appearance.text_size = v,
            Change::Shortcut(action, keys) => {
                s.shortcuts.insert(action, keys);
            }
            Change::ResetAppearance => s.appearance = Appearance::default(),
        }
    }
}

/// What a window is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Win {
    Main,
    Countdown,
    Panel,
    Region(String),
    /// The screenshot editor on one monitor.
    Snip(String),
    Pin(u32),
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Command(Command),
    Change(Change),
    Navigate(Page),
    SettingsPage(SettingsPage),
    WindowClosed(Id),
    CloseMain,
    RegionRect(String, Option<Rect>),
    RegionConfirm,
    RegionCancel,
    RegionDone(Option<Region>),
    Snip(snip::Msg),
    SnipClose,
    SnipFrame,
    /// Open a saved picture in the editor window.
    EditFile(PathBuf),
    EditLoaded(Shared<Result<snip::render::Frame, String>>),
    /// Debug builds only: save what the editor surface looks like.
    SnipShot,
    SnipShotTaken(iced::window::Screenshot),
    PinDrag(u32, f64, f64),
    PinClose(u32),
    Prepared(u64, Shared<PrepareResult>),
    CountdownTick(u64),
    CancelPending,
    Started(u64, Shared<Result<Recorder, String>>),
    Engine(u64, Event),
    Tick,
    ToggleMute(AudioKind),
    TogglePause,
    DevicesLoaded(Shared<(AudioDevices, Vec<Output>, Vec<Camera>)>),
    RefreshDevices,
    /// Look at the monitors again: one may have been plugged in, switched off or moved.
    RefreshOutputs,
    OutputsLoaded(Shared<Vec<Output>>),
    ScreenshotDone(Result<PathBuf, String>),
    Library(library::Msg),
    ToastDismiss,
    ErrorDismiss,
    /// Open or close the list of connected monitors; opening it makes "Monitor" the source.
    MonitorMenu(bool),
    /// A monitor was picked in that list (empty: ask in the share dialog).
    PickMonitor(String),
    ToggleMore,
    PickFolder,
    InstallNiri,
    /// About: look for a newer release, save a problem report, move settings in and out.
    CheckUpdates,
    UpdateChecked(Result<halvex_core::update::Outcome, String>),
    OpenUrl(String),
    SaveReport,
    ReportSaved(Result<PathBuf, String>),
    ExportSettings,
    ExportTo(Option<PathBuf>),
    ImportSettings,
    ImportFrom(Option<PathBuf>),
    /// Storage: show what the clean-up rules would move to the trash, then do it or not.
    CleanupReview,
    CleanupConfirm,
    CleanupCancel,
    /// Done at start-up when the user has switched automatic clean-up on.
    AutoCleanup,
    CleanupDone(Result<(usize, u64), String>),
    /// Window actions for desktops where Halvex draws the title bar (KDE).
    WindowMinimize,
    WindowMaximize,
    WindowDrag,
    WindowResize(layershellev::ResizeEdge),
    /// Settings → Audio: start or stop listening to the microphone (`false`) or to system audio (`true`).
    AudioTest(bool),
    AudioTick,
    /// KDE: the shortcuts were registered with the desktop (or could not be).
    KeysBound(Result<Vec<keys::Bound>, String>),
    NiriInstalled(Result<(), String>),
    ShowRecording(PathBuf),
    Copy(String),
    Key(iced::keyboard::Key, iced::keyboard::Modifiers),
    EditAccent(String),
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: Instant,
}

pub struct Panel {
    pub levels: (f64, f64),
    pub warning: Option<String>,
}

pub struct App {
    pub settings: Settings,
    pub look: Look,
    pub phase: Phase,
    /// Bumped whenever a pending start is abandoned, so late results are ignored.
    generation: u64,
    prepared: Option<Prepared>,
    pub recorder: Option<Recorder>,
    pub windows: HashMap<Id, Win>,
    pub page: Page,
    pub settings_page: SettingsPage,
    pub more: bool,
    pub devices: AudioDevices,
    pub outputs: Vec<Output>,
    pub cameras: Vec<Camera>,
    pub muted: (bool, bool),
    pub panel: Panel,
    pub library: library::State,
    pub snip: Option<Snip>,
    pub pins: HashMap<u32, snip::pin::Pin>,
    next_pin: u32,
    /// Started by `halvex screenshot` alone: leaves when the editor and its pins are gone.
    ephemeral: bool,
    pub region: Option<(String, Rect)>,
    pub toast: Option<Toast>,
    pub error: Option<String>,
    /// The list of connected monitors is open over the Record page.
    pub monitor_menu: bool,
    pub accent_text: String,
    pub niri_installed: bool,
    pub system_dark: bool,
    tray: Option<tray::Handle>,
    /// KDE only: the keys registered with the desktop, or why that failed; `None` until it is done.
    pub keys: Option<Result<Vec<keys::Bound>, String>>,
    /// Settings → Audio: the input being listened to, if any.
    pub audio_test: Option<AudioTest>,
    /// What a clean-up would remove, while the user is looking at it.
    pub cleanup: Option<Vec<halvex_core::tidy::Candidate>>,
    /// About: what the last update check found, the page to get the new version from, and the last report.
    pub update_status: Option<String>,
    pub update_url: Option<String>,
    pub report_path: Option<PathBuf>,
    quit_when_done: bool,
    /// The window was hidden for recording and should come back afterwards.
    restore_window: bool,
}

pub fn boot() -> (App, Task<Message>) {
    let cli = CLI.get().copied().unwrap_or_default();
    let settings = Settings::load();
    let system_dark = system_is_dark();
    let (look, _) = Look::new(settings.theme, &settings.appearance, system_dark);

    // `halvex screenshot` with nothing running starts a copy that only takes the screenshot and leaves.
    // It skips everything a recording needs, so the editor appears sooner.
    let one_shot = cli.command == Some(Command::Screenshot) && !cli.background;
    if !one_shot {
        // Probing encoders takes a moment; do it before the first recording needs it.
        std::thread::spawn(|| {
            encoder::available();
        });
    }
    let tray = if settings.tray && !one_shot { tray::spawn() } else { None };
    // KDE has no key-binding file to write; the desktop is asked for the keys instead.
    // (A debug build can be told not to, so a test copy never touches the real desktop settings.)
    if desktop::current() == desktop::Desktop::Kde && !one_shot && !(cfg!(debug_assertions) && std::env::var_os("HALVEX_NO_KEYS").is_some()) {
        keys::start(&settings);
    }
    cli::serve(|command| ext::emit(Message::Command(command)));
    let mut app = App {
        library: library::State::new(settings.output_dir.clone()),
        snip: None,
        pins: HashMap::new(),
        next_pin: 0,
        ephemeral: one_shot,
        accent_text: settings.appearance.accent.clone(),
        niri_installed: niri::is_installed(),
        settings,
        look,
        phase: Phase::Idle,
        generation: 0,
        prepared: None,
        recorder: None,
        windows: HashMap::new(),
        page: Page::Record,
        settings_page: SettingsPage::General,
        more: false,
        devices: AudioDevices::default(),
        outputs: Vec::new(),
        cameras: Vec::new(),
        muted: (false, false),
        panel: Panel { levels: (-60.0, -60.0), warning: None },
        region: None,
        toast: None,
        error: None,
        monitor_menu: false,
        system_dark,
        tray,
        keys: None,
        audio_test: None,
        cleanup: None,
        update_status: None,
        update_url: None,
        report_path: None,
        quit_when_done: false,
        restore_window: false,
    };
    // Debug builds only: open a page straight away, for screenshots.
    if cfg!(debug_assertions) {
        if let Ok(name) = std::env::var("HALVEX_SETTINGS_PAGE") {
            if let Some(page) = SettingsPage::ALL.into_iter().find(|p| p.label().eq_ignore_ascii_case(&name)) {
                app.settings_page = page;
                app.page = Page::Settings;
            }
        }
        if std::env::var("HALVEX_VIEW").as_deref() == Ok("list") {
            app.library.grid = false;
        }
        if let Some(path) = std::env::var_os("HALVEX_OPEN") {
            app.page = Page::Library;
            app.library.open = Some(PathBuf::from(path));
        }
        if std::env::var("HALVEX_TAB").as_deref() == Ok("shots") {
            app.page = Page::Library;
            app.library.tab = library::Tab::Screenshots;
        }
        if std::env::var("HALVEX_PAGE").as_deref() == Ok("library") {
            app.page = Page::Library;
        }
    }
    let mut tasks = Vec::new();
    if !one_shot {
        tasks.push(load_devices());
        tasks.push(app.library.refresh());
    }
    // Debug builds only: start with the monitor list open.
    app.monitor_menu = cfg!(debug_assertions) && std::env::var_os("HALVEX_MONITOR_MENU").is_some();
    if !cli.background && cli.command.is_none_or(|c| c == Command::Open) {
        tasks.push(app.open_main());
    }
    // Debug builds only: save a picture of the main window when no screenshot flow is running.
    if cfg!(debug_assertions) && std::env::var_os("HALVEX_SNIP_SHOT").is_some() && std::env::var_os("HALVEX_EDIT_FILE").is_none() && cli.command.is_none() && !cli.background {
        let wait = std::env::var("HALVEX_SNIP_SHOT_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
        tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(wait)), |()| Message::SnipShot));
    }
    // Looking for a newer release, only if the user has switched it on, and at most once a day.
    let day = 24 * 3600;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if app.settings.check_updates && !one_shot && now.saturating_sub(app.settings.last_update_check) > day {
        tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(20)), |()| Message::CheckUpdates));
    }
    // Automatic clean-up, only if the user has switched it on: a little after start-up, once the rest has settled.
    if app.settings.retention.auto && !one_shot {
        tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(12)), |()| Message::AutoCleanup));
    }
    // Debug builds only: run an edit on the recording named by HALVEX_OPEN after 5 s
    // (`HALVEX_LIB_ACTION=cut|gif|compress|convert`; the cut keeps seconds 1 to 3).
    if cfg!(debug_assertions) {
        let what = match std::env::var("HALVEX_LIB_ACTION").as_deref() {
            Ok("cut") => Some(library::Make::Cut),
            Ok("gif") => Some(library::Make::Gif),
            Ok("compress") => Some(library::Make::Compress),
            Ok("convert") => Some(library::Make::Convert),
            _ => None,
        };
        if let (Some(what), Some(path)) = (what, std::env::var_os("HALVEX_OPEN")) {
            let path = PathBuf::from(path);
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_millis(4500)), |()| Message::Library(library::Msg::EditStart(1.0))));
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_millis(5000)), |()| Message::Library(library::Msg::EditEnd(3.0))));
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_millis(6000)), move |()| {
                Message::Library(library::Msg::Make(path.clone(), what))
            }));
        }
    }
    // Debug builds only: `HALVEX_ABOUT=update|report|export:<file>|import:<file>` does that after 3 s.
    if cfg!(debug_assertions) {
        if let Ok(what) = std::env::var("HALVEX_ABOUT") {
            let message = match what.split_once(':') {
                Some(("export", file)) => Some(Message::ExportTo(Some(PathBuf::from(file)))),
                Some(("import", file)) => Some(Message::ImportFrom(Some(PathBuf::from(file)))),
                _ if what == "update" => Some(Message::CheckUpdates),
                _ if what == "report" => Some(Message::SaveReport),
                _ => None,
            };
            if let Some(message) = message {
                tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(3)), move |()| message.clone()));
            }
        }
    }
    // Debug builds only: `HALVEX_CLEANUP=review` opens the clean-up preview after 3 s; `confirm` also accepts it after 6 s.
    if cfg!(debug_assertions) {
        let mode = std::env::var("HALVEX_CLEANUP").ok();
        if mode.is_some() {
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(3)), |()| Message::CleanupReview));
        }
        if mode.as_deref() == Some("confirm") {
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(6)), |()| Message::CleanupConfirm));
        }
    }
    // Debug builds only: do a window action after 3 s (`HALVEX_WINDOW_OP=minimize` or `maximize`).
    if cfg!(debug_assertions) {
        let message = match std::env::var("HALVEX_WINDOW_OP").as_deref() {
            Ok("minimize") => Some(Message::WindowMinimize),
            Ok("maximize") => Some(Message::WindowMaximize),
            _ => None,
        };
        if let Some(message) = message {
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(3)), move |()| message.clone()));
        }
    }
    // Debug builds only: start the audio test at once (`HALVEX_AUDIO_TEST=mic` or `system`).
    if cfg!(debug_assertions) {
        match std::env::var("HALVEX_AUDIO_TEST").as_deref() {
            Ok("mic") => tasks.push(Task::done(Message::AudioTest(false))),
            Ok("system") => tasks.push(Task::done(Message::AudioTest(true))),
            _ => {}
        }
    }
    // Debug builds only: open a picture in the editor window, as the library's Edit button does.
    if let Some(path) = std::env::var_os("HALVEX_EDIT_FILE").filter(|_| cfg!(debug_assertions)) {
        tasks.push(Task::done(Message::EditFile(PathBuf::from(path))));
    }
    if let Some(command) = cli.command.filter(|c| *c != Command::Open) {
        tasks.push(Task::done(Message::Command(command)));
    }
    (app, Task::batch(tasks))
}

/// Whether the desktop prefers a dark appearance (for the "System" theme).
fn system_is_dark() -> bool {
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_none_or(|s| !s.contains("default") && !s.contains("light"))
}

fn load_devices() -> Task<Message> {
    std::thread::spawn(|| {
        let devices = devices::audio_devices().unwrap_or_else(|e| {
            tracing::warn!("{e:#}");
            AudioDevices::default()
        });
        let outputs = desktop::outputs().unwrap_or_else(|e| {
            tracing::warn!("{e:#}");
            Vec::new()
        });
        let cameras = devices::cameras();
        ext::emit(Message::DevicesLoaded(Shared::new((devices, outputs, cameras))));
    });
    Task::none()
}

/// Reads the monitors now, off the interface thread. A failed read leaves the list as it was.
fn refresh_outputs() -> Task<Message> {
    std::thread::spawn(|| match desktop::outputs() {
        Ok(outputs) => ext::emit(Message::OutputsLoaded(Shared::new(outputs))),
        Err(e) => tracing::debug!("monitors could not be read: {e:#}"),
    });
    Task::none()
}

pub fn update(app: &mut App, message: Message) -> Task<Message> {
    app.handle_message(message)
}

pub fn namespace() -> String {
    "dev.halvex.Halvex".to_string()
}

pub fn title(_app: &App, _id: Id) -> Option<String> {
    Some("Halvex".to_string())
}

pub fn theme(app: &App, _id: Id) -> iced::Theme {
    app.look.theme()
}

/// The recordings the clean-up rules would remove now.
fn cleanup_plan(settings: &Settings) -> Vec<halvex_core::tidy::Candidate> {
    let policy = halvex_core::tidy::Policy {
        max_age_days: settings.retention.max_age_days,
        max_total_gb: settings.retention.max_total_gb,
        keep_favorites: settings.retention.keep_favorites,
    };
    let entries = halvex_core::storage::scan(&settings.output_dir);
    halvex_core::tidy::plan_cleanup(&entries, &halvex_core::tidy::Index::load(), &policy, std::time::SystemTime::now())
}

/// Moves the planned recordings to the trash (never deletes them), in the background.
fn run_cleanup(plan: Vec<halvex_core::tidy::Candidate>) {
    std::thread::spawn(move || {
        let mut index = halvex_core::tidy::Index::load();
        let (mut count, mut bytes) = (0usize, 0u64);
        let mut failure = None;
        for candidate in plan {
            match trash::delete(&candidate.path) {
                Ok(()) => {
                    index.forget(&candidate.path);
                    count += 1;
                    bytes += candidate.size;
                }
                Err(e) => {
                    failure = Some(e.to_string());
                    break;
                }
            }
        }
        let _ = index.save();
        ext::emit(Message::CleanupDone(match failure {
            Some(e) if count == 0 => Err(e),
            _ => Ok((count, bytes)),
        }));
    });
}

/// How large a window is drawn. The settings window and the editor window follow the zoom setting; the
/// overlays over the screen (region, screenshot, countdown, panel, pins) always stay at their real size.
pub fn scale_factor(app: &App, id: Id) -> f32 {
    let zoom = app.settings.appearance.zoom as f32 / 100.0;
    match app.windows.get(&id) {
        Some(Win::Main) => zoom,
        Some(Win::Snip(name)) if name == Snip::WINDOW => zoom,
        _ => 1.0,
    }
}

pub fn subscription(app: &App) -> Subscription<Message> {
    let mut subs = vec![
        ext::subscription(),
        iced::window::close_events().map(Message::WindowClosed),
        iced::event::listen_with(|event, status, _| match event {
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. })
                if status == iced::event::Status::Ignored =>
            {
                Some(Message::Key(key, modifiers))
            }
            _ => None,
        }),
    ];
    if app.snip.as_ref().is_some_and(|s| s.ready() && s.stages.get() & 4 == 0) {
        subs.push(iced::window::frames().map(|_| Message::SnipFrame));
    }
    // Monitors come and go (a screen plugged in, a laptop lid closed): while the Record page is in front,
    // keep the list current so the choice is always among what is really connected.
    if app.main_visible() && app.page == Page::Record && app.phase == Phase::Idle {
        subs.push(iced::time::every(Duration::from_secs(2)).map(|_| Message::RefreshOutputs));
    }
    if app.library.player.is_some() {
        subs.push(iced::time::every(Duration::from_millis(33)).map(|_| Message::Library(library::Msg::PlayTick)));
    }
    if app.audio_test.is_some() {
        subs.push(iced::time::every(Duration::from_millis(50)).map(|_| Message::AudioTick));
    }
    if app.phase.is_active() || app.toast.is_some() {
        subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick));
    }
    Subscription::batch(subs)
}

pub fn view(app: &App, id: Id) -> Element<'_, Message> {
    match app.windows.get(&id) {
        Some(Win::Main) => views::main(app),
        Some(Win::Countdown) => views::countdown(app),
        Some(Win::Panel) => views::panel(app),
        Some(Win::Region(output)) => views::region(app, output),
        Some(Win::Snip(output)) => {
            if let Some(s) = &app.snip {
                s.stage(2, "first view built");
            }
            snip::view::editor(app, output)
        }
        Some(Win::Pin(n)) => snip::pin::view(app, *n),
        None => iced::widget::space().into(),
    }
}

impl App {
    fn id_of(&self, win: &Win) -> Option<Id> {
        self.windows.iter().find(|(_, w)| *w == win).map(|(id, _)| *id)
    }

    pub fn main_visible(&self) -> bool {
        self.id_of(&Win::Main).is_some()
    }

    fn layer(&mut self, win: Win, settings: NewLayerShellSettings) -> Task<Message> {
        let id = Id::unique();
        self.windows.insert(id, win);
        Task::done(Message::NewLayerShell { settings, id })
    }

    fn close_all(&mut self, wanted: impl Fn(&Win) -> bool) -> Task<Message> {
        let ids: Vec<Id> = self.windows.iter().filter(|(_, w)| wanted(w)).map(|(id, _)| *id).collect();
        Task::batch(ids.into_iter().map(iced::window::close))
    }

    fn open_main(&mut self) -> Task<Message> {
        if let Some(id) = self.id_of(&Win::Main) {
            return iced::window::gain_focus(id);
        }
        let id = Id::unique();
        self.windows.insert(id, Win::Main);
        Task::done(Message::NewBaseWindow {
            settings: IcedXdgWindowSettings { size: Some((1060, 760)), client_side_decorations: true },
            id,
        })
    }

    fn hide_for_capture(&mut self) -> Task<Message> {
        if self.main_visible() {
            self.restore_window = true;
            self.close_all(|w| *w == Win::Main)
        } else {
            Task::none()
        }
    }

    fn show_again(&mut self) -> Task<Message> {
        if std::mem::take(&mut self.restore_window) {
            self.open_main()
        } else {
            Task::none()
        }
    }

    /// A finished recording or screenshot leaves the window closed: the person opens it when they want it.
    /// Without a tray there would be no way back to a hidden app, so then it exits unless a pin is on screen.
    fn stay_closed(&mut self) -> Task<Message> {
        if !std::mem::take(&mut self.restore_window) {
            return Task::none();
        }
        let pinned = self.windows.values().any(|w| matches!(w, Win::Pin(_)));
        if self.tray.is_none() && !pinned && self.phase == Phase::Idle && self.snip.is_none() {
            return self.quit();
        }
        Task::none()
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save() {
            tracing::error!("could not save settings: {e}");
            self.say("Settings could not be saved", ToastKind::Error);
        }
    }

    pub fn say(&mut self, text: &str, kind: ToastKind) {
        self.toast = Some(Toast { text: text.to_string(), kind, until: Instant::now() + Duration::from_secs(6) });
    }

    fn apply(&mut self, change: Change) -> Task<Message> {
        let before = self.settings.clone();
        change.apply(&mut self.settings);
        self.settings.validate();
        if self.settings == before {
            return Task::none();
        }
        self.save();
        let mut tasks = Vec::new();
        if self.settings.source != before.source && matches!(self.settings.source, Source::Monitor | Source::Region) {
            tasks.push(refresh_outputs());
        }
        if self.settings.theme != before.theme || self.settings.appearance != before.appearance {
            self.look = Look::new(self.settings.theme, &self.settings.appearance, self.system_dark).0;
        }
        if self.settings.output_dir != before.output_dir {
            self.library.directory = self.settings.output_dir.clone();
            tasks.push(self.library.refresh());
        }
        if self.settings.autostart != before.autostart {
            if let Err(e) = views::set_autostart(self.settings.autostart) {
                self.say(&format!("Autostart could not be changed: {e}"), ToastKind::Error);
            }
        }
        if self.settings.tray != before.tray {
            match self.tray.take() {
                Some(tray) => {
                    tray.shutdown();
                }
                None => self.tray = tray::spawn(),
            }
        }
        Task::batch(tasks)
    }

    fn refresh(&self) {
        let phase = match self.phase {
            Phase::Idle => "idle",
            Phase::Selecting | Phase::Preparing | Phase::Starting => "preparing",
            Phase::Countdown(_) => "countdown",
            Phase::Recording => "recording",
            Phase::Paused => "paused",
            Phase::Finishing => "finishing",
        };
        let elapsed = self.recorder.as_ref().map_or(0, |r| r.elapsed().as_millis());
        status::publish(phase, elapsed);
        if let Some(tray) = &self.tray {
            let state = match self.phase {
                Phase::Idle => tray::State::Idle,
                Phase::Selecting | Phase::Preparing | Phase::Countdown(_) | Phase::Starting => tray::State::Preparing,
                Phase::Recording => tray::State::Recording,
                Phase::Paused => tray::State::Paused,
                Phase::Finishing => tray::State::Saving,
            };
            // Debug builds only: show a state without having to record (`HALVEX_TRAY_STATE=paused`).
            let state = match std::env::var("HALVEX_TRAY_STATE").ok().filter(|_| cfg!(debug_assertions)).as_deref() {
                Some("preparing") => tray::State::Preparing,
                Some("recording") => tray::State::Recording,
                Some("paused") => tray::State::Paused,
                Some("saving") => tray::State::Saving,
                _ => state,
            };
            let seconds = elapsed as u64 / 1000;
            let countdown = match self.phase {
                Phase::Countdown(n) => Some(n),
                _ => None,
            };
            tray.update(move |t: &mut tray::Tray| {
                t.state = state;
                t.seconds = seconds;
                t.countdown = countdown;
            });
        }
    }

    pub fn handle_message(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        // The microphone is only open while the Audio page is showing, nothing is recording, and the
        // chosen device is the one being listened to.
        if let Some(test) = &self.audio_test {
            let wanted = if test.system { &self.settings.system_device } else { &self.settings.mic_device };
            let showing = self.page == Page::Settings && self.settings_page == SettingsPage::Audio && self.main_visible();
            if !showing || self.phase != Phase::Idle || *wanted != test.device {
                self.audio_test = None;
            }
        }
        self.refresh();
        task
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Command(command) => self.command(command),
            Message::Change(change) => self.apply(change),
            Message::EditAccent(text) => {
                self.accent_text = text.clone();
                let hex = text.trim_start_matches('#');
                if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return self.apply(Change::Accent(format!("#{hex}")));
                }
                Task::none()
            }
            Message::Navigate(page) => {
                self.page = page;
                match page {
                    Page::Library => self.library.refresh(),
                    Page::Record => refresh_outputs(),
                    _ => {
                        self.library.open = None;
                        Task::none()
                    }
                }
            }
            Message::SettingsPage(page) => {
                self.settings_page = page;
                self.page = Page::Settings;
                Task::none()
            }
            Message::WindowClosed(id) => {
                let closed = self.windows.remove(&id);
                tracing::info!("window {id:?} closed ({closed:?})");
                if closed == Some(Win::Snip(Snip::WINDOW.to_string())) {
                    // Closed from outside (the compositor, say): the picture goes with it.
                    self.snip = None;
                }
                if self.ephemeral && self.snip.is_none() && self.windows.is_empty() && self.phase == Phase::Idle {
                    return self.quit();
                }
                if closed == Some(Win::Main) {
                    self.library.player = None;
                }
                if closed == Some(Win::Main) && !self.restore_window {
                    // Stay resident while something is happening or the tray offers a way back.
                    if self.phase == Phase::Idle && self.tray.is_none() {
                        return self.quit();
                    }
                }
                Task::none()
            }
            Message::CloseMain => self.close_all(|w| *w == Win::Main),
            Message::RegionRect(output, rect) => {
                self.region = rect.map(|r| (output, r));
                Task::none()
            }
            Message::RegionConfirm => {
                let Some((output, rect)) = self.region.clone() else { return Task::none() };
                let even = |v: f64| ((v.round() as u32) & !1).max(2);
                let region = Region {
                    output,
                    x: rect.x.round() as u32,
                    y: rect.y.round() as u32,
                    width: even(rect.w),
                    height: even(rect.h),
                };
                Task::done(Message::RegionDone(Some(region)))
            }
            Message::RegionCancel => Task::done(Message::RegionDone(None)),
            Message::RegionDone(region) => {
                let close = self.close_all(|w| matches!(w, Win::Region(_)));
                self.region = None;
                self.phase = Phase::Idle;
                let next = match region {
                    Some(region) => self.prepare(Some(region)),
                    None => self.show_again(),
                };
                Task::batch([close, next])
            }
            Message::Prepared(generation, result) => {
                let Some(result) = result.take() else { return Task::none() };
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok((prepared, tokens)) => {
                        self.settings.restore_tokens = tokens;
                        self.save();
                        self.prepared = Some(prepared);
                        self.count_down(self.settings.countdown)
                    }
                    Err(message) => self.fail(&message),
                }
            }
            Message::CountdownTick(generation) => {
                if let (true, Phase::Countdown(left)) = (generation == self.generation, self.phase) {
                    self.count_down(left.saturating_sub(1))
                } else {
                    Task::none()
                }
            }
            Message::CancelPending => self.cancel_pending(),
            Message::Started(generation, result) => {
                let Some(result) = result.take() else { return Task::none() };
                if generation != self.generation {
                    // A late Recorder is dropped here, which stops it cleanly.
                    return Task::none();
                }
                match result {
                    Ok(recorder) => self.started(recorder),
                    Err(message) => self.fail(&message),
                }
            }
            Message::Engine(generation, event) => {
                if generation == self.generation {
                    self.engine(event)
                } else {
                    Task::none()
                }
            }
            Message::Tick => {
                if self.toast.as_ref().is_some_and(|t| Instant::now() > t.until) {
                    self.toast = None;
                }
                Task::none()
            }
            Message::ToggleMute(kind) => {
                if let Some(recorder) = &self.recorder {
                    let muted = match kind {
                        AudioKind::Microphone => &mut self.muted.0,
                        _ => &mut self.muted.1,
                    };
                    if recorder.set_muted(kind, !*muted) {
                        *muted = !*muted;
                    }
                }
                Task::none()
            }
            Message::TogglePause => self.command(Command::Pause),
            Message::DevicesLoaded(loaded) => {
                if let Some((devices, outputs, cameras)) = loaded.take() {
                    self.devices = devices;
                    self.outputs = outputs;
                    self.cameras = cameras;
                }
                Task::none()
            }
            Message::RefreshDevices => load_devices(),
            Message::RefreshOutputs => refresh_outputs(),
            Message::OutputsLoaded(loaded) => {
                if let Some(outputs) = loaded.take() {
                    if outputs != self.outputs {
                        tracing::info!("monitors now: {}", outputs.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", "));
                        self.outputs = outputs;
                    }
                }
                Task::none()
            }
            Message::ScreenshotDone(result) => {
                let again = self.stay_closed();
                match result {
                    Ok(path) => self.announce("Screenshot saved", &path),
                    Err(message) => self.error(&message),
                }
                again
            }
            Message::Library(msg) => {
                let (task, outcome) = self.library.update(msg);
                match outcome {
                    Some(library::Outcome::Notice(text)) => self.say(&text, ToastKind::Info),
                    None => {}
                }
                task
            }
            Message::ToastDismiss => {
                self.toast = None;
                Task::none()
            }
            Message::MonitorMenu(open) => {
                self.monitor_menu = open;
                if !open {
                    return Task::none();
                }
                let source = self.apply(Change::Source(Source::Monitor));
                Task::batch([source, refresh_outputs()])
            }
            Message::PickMonitor(name) => {
                self.monitor_menu = false;
                self.apply(Change::Monitor(name))
            }
            Message::ErrorDismiss => {
                self.error = None;
                Task::none()
            }
            Message::ToggleMore => {
                self.more = !self.more;
                Task::none()
            }
            Message::PickFolder => Task::perform(views::pick_folder(self.settings.output_dir.clone()), |dir| {
                dir.map_or(Message::Tick, |d| Message::Change(Change::OutputDir(d)))
            }),
            Message::InstallNiri => {
                let settings = self.settings.clone();
                Task::perform(
                    async move { std::thread::spawn(move || niri::install(&settings).map_err(|e| format!("{e:#}"))).join().unwrap_or_else(|_| Err("failed".into())) },
                    Message::NiriInstalled,
                )
            }
            Message::CheckUpdates => {
                self.update_status = Some("Looking…".into());
                self.update_url = None;
                Task::perform(
                    async { std::thread::spawn(|| halvex_core::update::check(env!("CARGO_PKG_VERSION")).map_err(|e| format!("{e:#}"))).join().unwrap_or_else(|_| Err("the check failed".into())) },
                    Message::UpdateChecked,
                )
            }
            Message::UpdateChecked(result) => {
                use halvex_core::update::Outcome;
                self.update_url = None;
                self.update_status = Some(match result {
                    Ok(Outcome::UpToDate) => "You have the latest version.".into(),
                    Ok(Outcome::NoReleases) => "No release has been published yet.".into(),
                    Ok(Outcome::Available { version, url }) => {
                        self.update_url = Some(url);
                        format!("Version {version} is available.")
                    }
                    Err(e) => format!("Could not check: {e}"),
                });
                self.settings.last_update_check = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                self.save();
                if self.update_url.is_some() && !self.main_visible() {
                    let text = self.update_status.clone().unwrap_or_default();
                    notify::send("Halvex", &text, None);
                }
                Task::none()
            }
            Message::OpenUrl(url) => {
                notify::open_url(&url);
                Task::none()
            }
            Message::SaveReport => {
                let settings = self.settings.clone();
                Task::perform(
                    async move { std::thread::spawn(move || halvex_core::report::save(&settings).map_err(|e| e.to_string())).join().unwrap_or_else(|_| Err("the report failed".into())) },
                    Message::ReportSaved,
                )
            }
            Message::ReportSaved(result) => {
                match result {
                    Ok(path) => {
                        self.say(&format!("Report saved: {}", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())), ToastKind::Info);
                        notify::open(path.parent().unwrap_or(&path));
                        self.report_path = Some(path);
                    }
                    Err(e) => self.error(&format!("Could not save the report: {e}")),
                }
                Task::none()
            }
            Message::ExportSettings => Task::perform(views::pick_save_file("Save the settings", "halvex-settings.toml"), Message::ExportTo),
            Message::ExportTo(path) => {
                if let Some(path) = path {
                    match std::fs::write(&path, self.settings.to_shareable()) {
                        Ok(()) => self.say("Settings saved to the file", ToastKind::Info),
                        Err(e) => self.error(&format!("Could not save the settings: {e}")),
                    }
                }
                Task::none()
            }
            Message::ImportSettings => Task::perform(views::pick_open_file("Choose a Halvex settings file"), Message::ImportFrom),
            Message::ImportFrom(path) => {
                let Some(path) = path else { return Task::none() };
                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| self.settings.from_shared(&t)) {
                    Ok(imported) => {
                        let task = self.apply(Change::Import(Box::new(imported)));
                        self.say("Settings imported", ToastKind::Info);
                        task
                    }
                    Err(e) => {
                        self.error(&format!("Could not import: {e}"));
                        Task::none()
                    }
                }
            }
            Message::CleanupReview => {
                let plan = cleanup_plan(&self.settings);
                if plan.is_empty() {
                    self.say("Nothing to remove under these rules.", ToastKind::Info);
                    self.cleanup = None;
                } else {
                    self.cleanup = Some(plan);
                }
                Task::none()
            }
            Message::CleanupCancel => {
                self.cleanup = None;
                Task::none()
            }
            Message::CleanupConfirm => {
                let Some(plan) = self.cleanup.take() else { return Task::none() };
                run_cleanup(plan);
                Task::none()
            }
            Message::AutoCleanup => {
                if self.settings.retention.auto && self.phase == Phase::Idle {
                    let plan = cleanup_plan(&self.settings);
                    if !plan.is_empty() {
                        run_cleanup(plan);
                    }
                }
                Task::none()
            }
            Message::CleanupDone(result) => {
                match result {
                    Ok((count, bytes)) => {
                        let text = format!("Moved {count} {} to the trash ({})", if count == 1 { "recording" } else { "recordings" }, views::format_size(bytes));
                        self.say(&text, ToastKind::Info);
                        if self.settings.notifications {
                            notify::send("Halvex", &text, None);
                        }
                    }
                    Err(e) => self.error(&format!("Clean-up stopped: {e}")),
                }
                self.library.index = halvex_core::tidy::Index::load();
                self.library.refresh()
            }
            Message::WindowMinimize => {
                layershellev::request_toplevel(layershellev::ToplevelRequest::Minimize);
                Task::none()
            }
            Message::WindowMaximize => {
                layershellev::request_toplevel(layershellev::ToplevelRequest::ToggleMaximize);
                Task::none()
            }
            Message::WindowDrag => {
                layershellev::request_toplevel(layershellev::ToplevelRequest::Move);
                Task::none()
            }
            Message::WindowResize(edge) => {
                layershellev::request_toplevel(layershellev::ToplevelRequest::Resize(edge));
                Task::none()
            }
            Message::AudioTest(system) => {
                let running = self.audio_test.as_ref().is_some_and(|t| t.system == system);
                self.audio_test = None;
                if !running && self.phase == Phase::Idle {
                    let device = if system { self.settings.system_device.clone() } else { self.settings.mic_device.clone() };
                    // Debug builds only: `HALVEX_AUDIO_TONE=<hertz>` listens to a synthetic tone instead.
                    let tone = std::env::var("HALVEX_AUDIO_TONE").ok().filter(|_| cfg!(debug_assertions));
                    let started = match tone {
                        Some(hz) => halvex_core::audio::meter::Meter::with_source(
                            &format!("audiotestsrc is-live=true wave=sine freq={hz} volume=0.5"),
                            |_| Ok(()),
                        ),
                        None => halvex_core::audio::meter::start(&device, system),
                    };
                    match started {
                        Ok(meter) => {
                            self.audio_test = Some(AudioTest { system, device, meter, hold_db: halvex_core::audio::meter::FLOOR_DB });
                        }
                        Err(e) => self.error(&format!("Could not start the audio test: {e:#}")),
                    }
                }
                Task::none()
            }
            Message::AudioTick => {
                if let Some(test) = &mut self.audio_test {
                    if let Ok(reading) = test.meter.reading() {
                        let floor = halvex_core::audio::meter::FLOOR_DB;
                        test.hold_db = if reading.peak_db > test.hold_db { reading.peak_db } else { (test.hold_db - 0.7).max(floor) };
                    }
                }
                Task::none()
            }
            Message::KeysBound(result) => {
                self.keys = Some(result);
                Task::none()
            }
            Message::NiriInstalled(result) => {
                match result {
                    Ok(()) => {
                        self.niri_installed = true;
                        self.say("Niri configuration installed", ToastKind::Info);
                    }
                    Err(e) => self.error(&e),
                }
                Task::none()
            }
            Message::ShowRecording(path) => {
                self.page = Page::Library;
                self.library.open = Some(path);
                self.library.refresh()
            }
            Message::Copy(text) => iced::clipboard::write(text),
            Message::Key(key, modifiers) => self.key(key, modifiers),
            Message::Snip(msg) => self.snip_message(msg),
            Message::SnipClose => self.close_snip(),
            Message::EditFile(path) => self.edit_file(path),
            Message::EditLoaded(shared) => match shared.take() {
                Some(Ok(frame)) if self.snip.is_none() => {
                    let editor = Snip::for_picture(self.settings.clone(), frame, Vec::new(), None);
                    editor.stage(1, "picture loaded");
                    let open = self.open_editor_window(editor);
                    if cfg!(debug_assertions) && std::env::var_os("HALVEX_SNIP_SHOT").is_some() {
                        let wait = std::env::var("HALVEX_SNIP_SHOT_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
                        return Task::batch([open, Task::perform(tokio::time::sleep(Duration::from_secs(wait)), |()| Message::SnipShot)]);
                    }
                    open
                }
                Some(Err(e)) => {
                    self.error(&e);
                    Task::none()
                }
                _ => Task::none(),
            },
            Message::SnipFrame => {
                if let Some(s) = &self.snip {
                    s.stage(4, "first frame presented");
                }
                Task::none()
            }
            Message::SnipShot => {
                let first = self.snip.as_ref().and_then(|s| s.outputs.first().map(|(n, _)| n.clone()));
                let id = first
                    .and_then(|n| self.id_of(&Win::Snip(n)))
                    .or_else(|| self.id_of(&Win::Pin(0)))
                    // The windowed editor, then the main window (debug pictures of the app's own look).
                    .or_else(|| self.id_of(&Win::Snip(Snip::WINDOW.to_string())))
                    .or_else(|| self.id_of(&Win::Main));
                match id {
                    Some(id) => iced::window::screenshot(id).map(Message::SnipShotTaken),
                    None => Task::none(),
                }
            }
            Message::SnipShotTaken(shot) => {
                if let (Some(path), Some(img)) = (
                    std::env::var_os("HALVEX_SNIP_SHOT"),
                    image::RgbaImage::from_raw(shot.size.width, shot.size.height, shot.rgba.to_vec()),
                ) {
                    if let Err(e) = img.save(&path) {
                        tracing::warn!("could not save the surface picture: {e}");
                    }
                }
                Task::none()
            }
            Message::PinDrag(n, dx, dy) => self.pin_drag(n, dx, dy),
            Message::PinClose(n) => self.close_pin(n),
            // Window-management actions are handled by the layer-shell runtime.
            _ => Task::none(),
        }
    }

    fn key(&mut self, key: iced::keyboard::Key, modifiers: iced::keyboard::Modifiers) -> Task<Message> {
        use iced::keyboard::{key::Named, Key};
        if self.snip.is_some() {
            return self.snip_key(&key, modifiers);
        }
        if let Some(p) = self.library.player.as_ref().filter(|_| self.main_visible()) {
            use library::Msg as L;
            let message = match &key {
                Key::Character(c) if c.as_str().eq_ignore_ascii_case("f") => Some(L::PlayFullscreen(!p.fullscreen)),
                Key::Named(Named::Space) => Some(L::PlayToggle),
                Key::Named(Named::Escape) if p.fullscreen => Some(L::PlayFullscreen(false)),
                _ => None,
            };
            if let Some(m) = message {
                return Task::done(Message::Library(m));
            }
        }
        match key {
            Key::Named(Named::Escape) => {
                if self.error.is_some() {
                    self.error = None;
                    Task::none()
                } else if self.phase == Phase::Selecting {
                    Task::done(Message::RegionCancel)
                } else if self.phase.pending() {
                    self.cancel_pending()
                } else {
                    Task::none()
                }
            }
            Key::Named(Named::Enter) if self.phase == Phase::Selecting && self.region.is_some() => {
                Task::done(Message::RegionConfirm)
            }
            _ => Task::none(),
        }
    }

    fn quit(&mut self) -> Task<Message> {
        tracing::info!("quitting");
        cli::stop_serving();
        status::clear();
        iced::exit()
    }

    fn command(&mut self, command: Command) -> Task<Message> {
        if self.snip.is_some() {
            // The editor owns the screen: the screenshot key closes it, the rest waits.
            return match command {
                Command::Screenshot if self.snip.as_ref().is_some_and(|s| s.windowed) => match self.id_of(&Win::Snip(Snip::WINDOW.to_string())) {
                    // A picture being edited in a window is work in progress: bring it forward, don't discard it.
                    Some(id) => iced::window::gain_focus(id),
                    None => Task::none(),
                },
                Command::Screenshot => self.close_snip(),
                Command::Quit => {
                    let close = self.close_snip();
                    Task::batch([close, self.quit()])
                }
                _ => Task::none(),
            };
        }
        match command {
            Command::Open => self.open_main(),
            Command::Library => {
                self.page = Page::Library;
                Task::batch([self.open_main(), self.library.refresh()])
            }
            Command::Settings => {
                self.page = Page::Settings;
                self.open_main()
            }
            Command::Toggle => match self.phase {
                Phase::Idle => self.begin(),
                Phase::Recording | Phase::Paused => self.stop(),
                Phase::Selecting | Phase::Preparing | Phase::Countdown(_) | Phase::Starting => self.cancel_pending(),
                Phase::Finishing => Task::none(),
            },
            Command::Stop => match self.phase {
                Phase::Recording | Phase::Paused => self.stop(),
                Phase::Finishing | Phase::Idle => Task::none(),
                _ => self.cancel_pending(),
            },
            Command::Pause => {
                if let Some(recorder) = &self.recorder {
                    match self.phase {
                        Phase::Recording => {
                            recorder.pause();
                            self.phase = Phase::Paused;
                        }
                        Phase::Paused => {
                            recorder.resume();
                            self.phase = Phase::Recording;
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            Command::Region => {
                if self.phase == Phase::Idle {
                    self.settings.source = Source::Region;
                    self.save();
                    self.begin()
                } else {
                    Task::none()
                }
            }
            Command::Screenshot => {
                if matches!(self.phase, Phase::Selecting | Phase::Preparing) {
                    return Task::none();
                }
                if self.phase.is_active() {
                    // The editor would be part of the video.
                    self.say("Stop recording first: the screenshot editor would appear in the video.", ToastKind::Info);
                    return Task::none();
                }
                match self.settings.source {
                    Source::Region | Source::Monitor | Source::Display => self.start_snip(),
                    Source::Window => {
                        let hide = self.hide_for_capture();
                        Task::batch([hide, self.screenshot_window()])
                    }
                }
            }
            Command::Quit => match self.phase {
                Phase::Recording | Phase::Paused => {
                    self.quit_when_done = true;
                    self.stop()
                }
                Phase::Finishing => {
                    self.quit_when_done = true;
                    Task::none()
                }
                _ => {
                    let cancel = self.cancel_pending();
                    Task::batch([cancel, self.quit()])
                }
            },
        }
    }

    /// Freezes the screen and opens the screenshot editor once the pictures are taken.
    fn start_snip(&mut self) -> Task<Message> {
        if self.outputs.is_empty() {
            self.outputs = desktop::outputs().unwrap_or_default();
        }
        if self.outputs.is_empty() {
            return self.fail("No monitor was found");
        }
        // Only a visible window needs a moment to leave the screen before the picture is taken.
        let settle = if self.main_visible() { Duration::from_millis(120) } else { Duration::ZERO };
        let hide = self.hide_for_capture();
        let snip = Snip::new(self.settings.clone(), &self.outputs);
        Snip::capture(snip.outputs.clone(), settle);
        self.snip = Some(snip);
        hide
    }

    fn snip_message(&mut self, msg: snip::Msg) -> Task<Message> {
        let Some(snip) = self.snip.as_mut() else { return Task::none() };
        let was_ready = snip.ready();
        let (task, outcome) = snip.update(msg);
        let windowed = snip.windowed;
        let mut tasks = vec![task];
        if !was_ready && snip.ready() {
            snip.stage(1, "pictures captured, opening the overlay");
            let names: Vec<String> = snip.outputs.iter().map(|(n, _)| n.clone()).collect();
            let first = names.first().cloned().unwrap_or_default();
            for name in names {
                let settings = NewLayerShellSettings {
                    size: Some((0, 0)),
                    layer: Layer::Overlay,
                    anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
                    exclusive_zone: Some(-1),
                    margin: None,
                    keyboard_interactivity: KeyboardInteractivity::Exclusive,
                    output_option: OutputOption::OutputName(name.clone()),
                    events_transparent: false,
                    namespace: Some("halvex-snip".into()),
                };
                tasks.push(self.layer(Win::Snip(name), settings));
            }
            if cfg!(debug_assertions) && std::env::var_os("HALVEX_SNIP_SHOT").is_some() {
                let wait = std::env::var("HALVEX_SNIP_SHOT_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
                tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(wait)), |()| Message::SnipShot));
            }
            for (delay, msg) in snip::debug_script(&first) {
                tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(delay)), move |()| Message::Snip(msg.clone())));
            }
        }
        match outcome {
            snip::Outcome::None => {}
            // In the editor window, finishing an action is not the end of the session: keep working.
            snip::Outcome::CloseWith(text, _) if windowed => {
                self.note_in_editor(&text);
                if self.settings.notifications {
                    notify::send("Halvex", &text, None);
                }
            }
            snip::Outcome::CloseSaved(path) if windowed => {
                self.note_in_editor(&format!("Saved to {}", path.display()));
                self.announce("Screenshot saved", &path);
                tasks.push(self.library.refresh());
            }
            snip::Outcome::CloseWith(text, kind) => {
                tasks.push(self.finish_snip());
                self.say(&text, kind);
                if self.settings.notifications {
                    notify::send("Halvex", &text, None);
                }
            }
            snip::Outcome::CloseSaved(path) => {
                tasks.push(self.finish_snip());
                self.announce("Screenshot saved", &path);
                tasks.push(self.library.refresh());
            }
            snip::Outcome::CloseAndPin(pin) => {
                // The pin joins the windows first, so it counts as something still on screen.
                tasks.push(self.open_pin(pin));
                tasks.push(self.finish_snip());
            }
            snip::Outcome::Detach => {
                if let Some(detached) = self.snip.as_mut().and_then(Snip::detached) {
                    let overlay = self.close_all(|w| matches!(w, Win::Snip(_)));
                    tasks.push(overlay);
                    tasks.push(self.open_editor_window(detached));
                } else {
                    self.say("Select an area first", ToastKind::Info);
                }
            }
            snip::Outcome::Failed(message) if windowed => {
                self.note_in_editor(&message);
                self.error(&message);
            }
            snip::Outcome::Failed(message) => {
                tasks.push(self.close_snip());
                self.error(&message);
            }
        }
        Task::batch(tasks)
    }

    /// The editor in an ordinary window, sized to the picture but never larger than most screens.
    fn open_editor_window(&mut self, snip: Snip) -> Task<Message> {
        let (w, h) = snip.outputs.first().map_or((800.0, 600.0), |(_, s)| *s);
        let size = ((w + 340.0).clamp(1040.0, 1700.0) as u32, (h + 170.0).clamp(620.0, 1000.0) as u32);
        self.snip = Some(snip);
        let id = Id::unique();
        self.windows.insert(id, Win::Snip(Snip::WINDOW.to_string()));
        let open = Task::done(Message::NewBaseWindow {
            settings: IcedXdgWindowSettings { size: Some(size), client_side_decorations: true },
            id,
        });
        // Debug builds only: the tool switches (`HALVEX_SNIP_TOOL`, `HALVEX_SNIP_OPEN`) apply here too.
        let tools = snip::debug_script(Snip::WINDOW).into_iter().filter(|(_, m)| matches!(m, snip::Msg::Tool(_) | snip::Msg::Group(_)));
        Task::batch(std::iter::once(open).chain(tools.map(|(delay, msg)| {
            Task::perform(tokio::time::sleep(Duration::from_secs(delay + 1)), move |()| Message::Snip(msg.clone()))
        })))
    }

    /// Reads a saved picture off the UI thread; it arrives as `EditLoaded`.
    fn edit_file(&mut self, path: PathBuf) -> Task<Message> {
        if self.snip.is_some() {
            self.say("Finish the open editor first", ToastKind::Info);
            return Task::none();
        }
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let bytes = std::fs::read(&path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
                    let img = image::load_from_memory(&bytes).map_err(|e| format!("{} is not a picture: {e}", path.display()))?;
                    let rgba = img.to_rgba8();
                    let (width, height) = rgba.dimensions();
                    Ok(snip::render::Frame { width, height, rgba: rgba.into_raw(), logical: (f64::from(width), f64::from(height)) })
                })
                .await
                .unwrap_or_else(|_| Err("reading the picture failed".to_string()))
            },
            |result| Message::EditLoaded(Shared::new(result)),
        )
    }

    fn note_in_editor(&mut self, text: &str) {
        if let Some(s) = self.snip.as_mut() {
            s.note = Some(text.to_string());
        }
    }

    /// The editor is cancelled: the window that was hidden for it comes back.
    fn close_snip(&mut self) -> Task<Message> {
        self.snip = None;
        let close = self.close_all(|w| matches!(w, Win::Snip(_)));
        let again = self.show_again();
        Task::batch([close, again])
    }

    /// The editor is done (saved, copied, pinned): nothing comes back.
    fn finish_snip(&mut self) -> Task<Message> {
        self.snip = None;
        let close = self.close_all(|w| matches!(w, Win::Snip(_)));
        let after = self.stay_closed();
        Task::batch([close, after])
    }

    fn snip_key(&mut self, key: &iced::keyboard::Key, modifiers: iced::keyboard::Modifiers) -> Task<Message> {
        use iced::keyboard::{key::Named, Key};
        use snip::Msg;
        let Some(snip) = self.snip.as_ref() else { return Task::none() };
        let msg = match key {
            Key::Named(Named::Escape) => {
                if snip.text.is_some() {
                    Msg::TextCancel
                } else {
                    return self.close_snip();
                }
            }
            Key::Named(Named::Enter) if snip.sel.is_some() && snip.text.is_none() => Msg::Copy,
            // Removes the markup chosen with the Pick tool.
            Key::Named(Named::Delete | Named::Backspace) if snip.picked.is_some() && snip.text.is_none() => Msg::Delete,
            Key::Character(c) if snip.windowed && snip.text.is_none() && !modifiers.command() && !modifiers.alt() => {
                use snip::shape::Tool;
                let c = c.to_lowercase();
                match c.as_str() {
                    "+" | "=" => return self.snip_message(Msg::ZoomIn),
                    "-" => return self.snip_message(Msg::ZoomOut),
                    "0" => return self.snip_message(Msg::ZoomFit),
                    "1" => return self.snip_message(Msg::ZoomActual),
                    _ => {}
                }
                let Some(tool) = Tool::ALL.into_iter().find(|t| c.chars().next() == t.key()) else { return Task::none() };
                Msg::Tool(tool)
            }
            Key::Character(c) if modifiers.command() => match c.to_lowercase().as_str() {
                "c" => Msg::Copy,
                "s" => Msg::Save,
                "z" if modifiers.shift() => Msg::Redo,
                "z" => Msg::Undo,
                "y" => Msg::Redo,
                "d" if snip.picked.is_some() && snip.text.is_none() => Msg::Duplicate,
                "a" if snip.windowed => return Task::none(),
                "a" => Msg::SelectAll,
                "=" | "+" => Msg::ZoomIn,
                "-" => Msg::ZoomOut,
                "0" => Msg::ZoomFit,
                _ => return Task::none(),
            },
            _ => return Task::none(),
        };
        self.snip_message(msg)
    }

    fn open_pin(&mut self, image: snip::PinImage) -> Task<Message> {
        let n = self.next_pin;
        self.next_pin += 1;
        let (x, y) = image.at;
        let settings = NewLayerShellSettings {
            size: Some((image.size.0.round().max(1.0) as u32, image.size.1.round().max(1.0) as u32)),
            layer: Layer::Top,
            anchor: Anchor::Top | Anchor::Left,
            exclusive_zone: Some(-1),
            margin: Some((y.round() as i32, 0, 0, x.round() as i32)),
            keyboard_interactivity: KeyboardInteractivity::None,
            output_option: OutputOption::OutputName(image.output.clone()),
            events_transparent: false,
            namespace: Some("halvex-pin".into()),
        };
        self.pins.insert(n, snip::pin::Pin { image, x, y });
        self.layer(Win::Pin(n), settings)
    }

    fn pin_drag(&mut self, n: u32, dx: f64, dy: f64) -> Task<Message> {
        let Some(id) = self.id_of(&Win::Pin(n)) else { return Task::none() };
        let Some(pin) = self.pins.get_mut(&n) else { return Task::none() };
        pin.x = (pin.x + dx).max(0.0);
        pin.y = (pin.y + dy).max(0.0);
        Task::done(Message::MarginChange { id, margin: (pin.y.round() as i32, 0, 0, pin.x.round() as i32) })
    }

    fn close_pin(&mut self, n: u32) -> Task<Message> {
        self.pins.remove(&n);
        self.close_all(|w| *w == Win::Pin(n))
    }

    /// A screenshot of one window you click on, taken by niri itself.
    fn screenshot_window(&mut self) -> Task<Message> {
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            // Let the window finish disappearing.
            std::thread::sleep(Duration::from_millis(350));
            let result = screenshot::window(&settings).map_err(|e| format!("{e:#}"));
            ext::emit(Message::ScreenshotDone(result));
        });
        Task::none()
    }

    fn select_region(&mut self) -> Task<Message> {
        let hide = self.hide_for_capture();
        if self.outputs.is_empty() {
            self.outputs = desktop::outputs().unwrap_or_default();
        }
        if self.outputs.is_empty() {
            let failed = self.fail("No monitor was found");
            return Task::batch([hide, failed]);
        }
        self.region = None;
        self.phase = Phase::Selecting;
        // Debug builds only: preselect "x,y,w,h" on the first monitor, and confirm it after a moment.
        let mut test_confirm = Task::none();
        if cfg!(debug_assertions) {
            if let Some(v) = std::env::var("HALVEX_TEST_REGION").ok().and_then(|t| {
                let n: Vec<f64> = t.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                (n.len() == 4).then(|| Rect { x: n[0], y: n[1], w: n[2], h: n[3] })
            }) {
                self.region = Some((self.outputs[0].name.clone(), v));
                if std::env::var_os("HALVEX_TEST_CONFIRM").is_some() {
                    test_confirm = Task::perform(tokio::time::sleep(Duration::from_secs(3)), |()| Message::RegionConfirm);
                }
            }
        }
        let names: Vec<String> = self.outputs.iter().map(|o| o.name.clone()).collect();
        let mut tasks = vec![hide, test_confirm];
        for name in names {
            let settings = NewLayerShellSettings {
                size: Some((0, 0)),
                layer: Layer::Overlay,
                anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
                exclusive_zone: Some(-1),
                margin: None,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                output_option: OutputOption::OutputName(name.clone()),
                events_transparent: false,
                namespace: Some("halvex-selection".into()),
            };
            tasks.push(self.layer(Win::Region(name), settings));
        }
        Task::batch(tasks)
    }

    fn begin(&mut self) -> Task<Message> {
        if self.settings.source == Source::Region {
            self.select_region()
        } else {
            self.prepare(None)
        }
    }

    fn prepare(&mut self, region: Option<Region>) -> Task<Message> {
        self.generation += 1;
        self.phase = Phase::Preparing;
        let generation = self.generation;
        let mut settings = self.settings.clone();
        std::thread::spawn(move || {
            let result = recording::prepare(&mut settings, region)
                .map(|prepared| (prepared, settings.restore_tokens.clone()))
                .map_err(|e| format!("{e:#}"));
            ext::emit(Message::Prepared(generation, Shared::new(result)));
        });
        Task::none()
    }

    fn count_down(&mut self, left: u32) -> Task<Message> {
        if left == 0 {
            let close = self.close_all(|w| *w == Win::Countdown);
            return Task::batch([close, self.record()]);
        }
        let mut tasks = Vec::new();
        if self.id_of(&Win::Countdown).is_none() {
            if self.settings.minimize_on_record {
                tasks.push(self.hide_for_capture());
            }
            tasks.push(self.layer(
                Win::Countdown,
                NewLayerShellSettings {
                    size: Some((180, 180)),
                    layer: Layer::Overlay,
                    anchor: Anchor::empty(),
                    exclusive_zone: None,
                    margin: None,
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    output_option: OutputOption::LastOutput,
                    events_transparent: false,
                    namespace: Some("halvex-countdown".into()),
                },
            ));
        }
        self.phase = Phase::Countdown(left);
        let generation = self.generation;
        tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(1)), move |()| Message::CountdownTick(generation)));
        Task::batch(tasks)
    }

    fn record(&mut self) -> Task<Message> {
        let Some(prepared) = self.prepared.take() else {
            self.phase = Phase::Idle;
            return Task::none();
        };
        let hide = if self.settings.minimize_on_record { self.hide_for_capture() } else { Task::none() };
        self.phase = Phase::Starting;
        let generation = self.generation;
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            // Let the countdown and window leave the screen first.
            std::thread::sleep(Duration::from_millis(350));
            let result = prepared
                .record(&settings, move |event| ext::emit(Message::Engine(generation, event)))
                .map_err(|e| format!("{e:#}"));
            ext::emit(Message::Started(generation, Shared::new(result)));
        });
        hide
    }

    fn started(&mut self, recorder: Recorder) -> Task<Message> {
        self.phase = Phase::Recording;
        self.muted = (false, false);
        self.panel = Panel { levels: (-60.0, -60.0), warning: None };
        let mut tasks = Vec::new();
        if self.settings.panel != PanelMode::Hidden {
            // Only where the video cannot contain it; otherwise nothing is drawn.
            let placed = views::spot(&self.settings, recorder.plan(), &self.outputs)
                // Debug builds only: show the panel anyway, to look at it.
                .or_else(|| (cfg!(debug_assertions) && std::env::var_os("HALVEX_FORCE_PANEL").is_some()).then(|| views::Spot { corner: self.settings.panel_corner, output: None }));
            match placed {
                Some(spot) => tasks.push(self.open_panel(spot)),
                None => tracing::info!("no place for the panel outside the recording; not shown"),
            }
        }
        self.recorder = Some(recorder);
        // No "started" popup: a notification on screen would be recorded. The
        // countdown and the tray icon show the state instead.
        Task::batch(tasks)
    }

    fn open_panel(&mut self, spot: views::Spot) -> Task<Message> {
        let corner = spot.corner;
        let (w, h) = views::panel_size(self.settings.panel);
        let anchor = match corner {
            Corner::TopLeft => Anchor::Top | Anchor::Left,
            Corner::TopRight => Anchor::Top | Anchor::Right,
            Corner::BottomLeft => Anchor::Bottom | Anchor::Left,
            Corner::BottomRight => Anchor::Bottom | Anchor::Right,
        };
        let output_option = if let Some(name) = spot.output {
            OutputOption::OutputName(name)
        } else {
            match self.settings.chosen_monitor(&self.outputs) {
                Some(output) => OutputOption::OutputName(output.name.clone()),
                None => OutputOption::LastOutput,
            }
        };
        self.layer(
            Win::Panel,
            NewLayerShellSettings {
                size: Some((w, h)),
                layer: Layer::Overlay,
                anchor,
                exclusive_zone: None,
                margin: Some((16, 16, 16, 16)),
                keyboard_interactivity: KeyboardInteractivity::None,
                output_option,
                events_transparent: false,
                namespace: Some("halvex-panel".into()),
            },
        )
    }

    fn cancel_pending(&mut self) -> Task<Message> {
        if !self.phase.pending() {
            return Task::none();
        }
        // A late Recorder is dropped with its message, which stops it cleanly.
        self.generation += 1;
        self.region = None;
        self.prepared = None;
        self.phase = Phase::Idle;
        let close = self.close_all(|w| matches!(w, Win::Region(_) | Win::Countdown));
        Task::batch([close, self.show_again()])
    }

    fn stop(&mut self) -> Task<Message> {
        if let Some(recorder) = &self.recorder {
            recorder.stop();
            self.phase = Phase::Finishing;
            return self.close_all(|w| *w == Win::Panel);
        }
        Task::none()
    }

    fn engine(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Level { kind, peak } => {
                match kind {
                    AudioKind::Microphone => self.panel.levels.0 = peak,
                    _ => self.panel.levels.1 = peak,
                }
                Task::none()
            }
            Event::Warning(text) => {
                self.say(&text, ToastKind::Info);
                self.panel.warning = Some(text.clone());
                if self.settings.notifications {
                    notify::send("Recording warning", &text, None);
                }
                Task::none()
            }
            Event::Finishing => {
                self.phase = Phase::Finishing;
                self.close_all(|w| *w == Win::Panel)
            }
            Event::Finished { path, warnings } => {
                let done = self.done(false);
                self.announce("Recording saved", &path);
                if let Some(warning) = warnings.last() {
                    self.say(warning, ToastKind::Info);
                }
                done
            }
            Event::Failed { message, partial } => {
                let done = self.done(true);
                let kept = partial.map_or_else(String::new, |p| format!("\nThe unfinished file is kept: {}", p.display()));
                self.error(&format!("{message}{kept}"));
                done
            }
        }
    }

    /// `reopen`: bring back the window hidden for the recording. A good recording leaves it closed.
    fn done(&mut self, reopen: bool) -> Task<Message> {
        self.recorder = None;
        self.phase = Phase::Idle;
        let mut tasks = vec![self.close_all(|w| *w == Win::Panel), self.library.refresh()];
        if self.quit_when_done {
            tasks.push(self.quit());
        }
        tasks.push(if reopen { self.show_again() } else { self.stay_closed() });
        Task::batch(tasks)
    }

    fn fail(&mut self, message: &str) -> Task<Message> {
        self.region = None;
        self.prepared = None;
        self.phase = Phase::Idle;
        let close = self.close_all(|w| matches!(w, Win::Region(_) | Win::Countdown));
        let again = self.show_again();
        self.error(message);
        Task::batch([close, again])
    }

    fn announce(&mut self, title: &str, path: &std::path::Path) {
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.say(&format!("{title}: {name}"), ToastKind::Info);
        if self.settings.notifications {
            notify::send(title, &name, Some(path));
        }
    }

    fn error(&mut self, message: &str) {
        tracing::error!("{message}");
        if self.main_visible() || self.restore_window {
            self.error = Some(message.to_string());
        } else {
            notify::send("Halvex", message, None);
        }
    }
}
