//! Persistent, validated user settings (`~/.config/halvex/settings.toml`).

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Every connected monitor, composed as laid out in niri.
    Display,
    #[default]
    Monitor,
    Window,
    Region,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    #[default]
    Balanced,
    High,
    Lossless,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    #[default]
    Mp4,
    Mkv,
    Webm,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follows the desktop's light or dark preference.
    System,
    #[default]
    #[serde(rename = "midnight-forest")]
    MidnightForest,
    #[serde(rename = "deep-evergreen")]
    DeepEvergreen,
    #[serde(rename = "moss-stone")]
    MossStone,
    #[serde(rename = "enchanted-forest")]
    EnchantedForest,
    #[serde(rename = "forest-canopy")]
    ForestCanopy,
    #[serde(rename = "autumn-woodland")]
    AutumnWoodland,
    /// The Everforest colour scheme, dark.
    #[serde(rename = "everforest")]
    Everforest,
    /// The Everforest colour scheme, light.
    #[serde(rename = "everforest-light")]
    EverforestLight,
    #[serde(rename = "catppuccin-mocha")]
    CatppuccinMocha,
    #[serde(rename = "catppuccin-latte")]
    CatppuccinLatte,
    #[serde(rename = "tokyo-night")]
    TokyoNight,
    #[serde(rename = "gruvbox-dark")]
    GruvboxDark,
    #[serde(rename = "gruvbox-light")]
    GruvboxLight,
    #[serde(rename = "nord")]
    Nord,
    #[serde(rename = "dracula")]
    Dracula,
    #[serde(rename = "rose-pine")]
    RosePine,
    #[serde(rename = "solarized-dark")]
    SolarizedDark,
    #[serde(rename = "one-dark")]
    OneDark,
    #[serde(rename = "monokai")]
    Monokai,
    #[serde(rename = "ayu-dark")]
    AyuDark,
    #[serde(rename = "ayu-mirage")]
    AyuMirage,
    #[serde(rename = "ayu-light")]
    AyuLight,
    #[serde(rename = "github-dark")]
    GithubDark,
    #[serde(rename = "github-light")]
    GithubLight,
    /// Called "dark" in older settings files.
    #[serde(rename = "dark-minimal", alias = "dark")]
    DarkMinimal,
    /// Called "light" in older settings files.
    #[serde(rename = "light-minimal", alias = "light")]
    LightMinimal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

/// Personalisation applied on top of the chosen theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// `#rrggbb`, or empty for the theme's own accent.
    pub accent: String,
    /// -10 (lighter backgrounds) to 10 (deeper backgrounds).
    pub background: i32,
    /// -10 to 10: how far surfaces stand out from the background.
    pub contrast: i32,
    /// 0 (no borders) to 100.
    pub borders: u32,
    /// Corner radius in pixels, 4 to 20.
    pub radius: u32,
    pub density: Density,
    /// How large the whole window is drawn, in percent (80 to 160).
    pub zoom: u32,
    /// How large the text is, in percent of its normal size (85 to 150), on top of the zoom.
    pub text_size: u32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            accent: String::new(),
            background: 0,
            contrast: 0,
            borders: 50,
            radius: 12,
            density: Density::Comfortable,
            zoom: 100,
            text_size: 100,
        }
    }
}

impl Appearance {
    pub fn validate(&mut self) {
        let hex = self.accent.trim_start_matches('#');
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            self.accent.clear();
        } else {
            self.accent = format!("#{}", hex.to_ascii_lowercase());
        }
        self.background = self.background.clamp(-10, 10);
        self.contrast = self.contrast.clamp(-10, 10);
        self.borders = self.borders.min(100);
        self.radius = self.radius.clamp(4, 20);
        self.zoom = self.zoom.clamp(80, 160);
        self.text_size = self.text_size.clamp(85, 150);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelMode {
    /// Dot, timer, pause, stop and meters. Shown only where the video cannot contain it
    /// (outside a recorded region, or when recording a window).
    Full,
    /// Small dot and timer only, with the same placement rule.
    Minimal,
    /// Nothing on screen. Control with the shortcuts or the tray icon. This is the default.
    #[default]
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

/// What the automatic clean-up of old recordings may do. It does nothing unless `auto` is on, and it only
/// ever moves files to the trash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retention {
    /// Clean up by itself when Halvex starts. Off unless the user turns it on.
    pub auto: bool,
    /// Remove recordings older than this many days; 0 keeps them whatever their age.
    pub max_age_days: u32,
    /// Keep the library under this many gigabytes by removing the oldest; 0 for no limit.
    pub max_total_gb: u32,
    pub keep_favorites: bool,
}

impl Default for Retention {
    fn default() -> Self {
        Self { auto: false, max_age_days: 0, max_total_gb: 0, keep_favorites: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub source: Source,
    /// Output name (e.g. `eDP-1`) for monitor recording; empty lets the portal ask.
    pub monitor: String,
    pub record_mic: bool,
    pub record_system: bool,
    /// PulseAudio source name; empty means the default source.
    pub mic_device: String,
    /// PulseAudio sink name whose monitor is recorded; empty means the default sink.
    pub system_device: String,
    /// Shifts audio earlier (positive) or later (negative), in milliseconds.
    pub audio_offset_ms: i32,
    pub camera: bool,
    /// V4L2 device path; empty means the first camera.
    pub camera_device: String,
    pub camera_corner: Corner,
    /// Output height in pixels; 0 keeps the source size.
    pub height: u32,
    pub fps: u32,
    pub container: Container,
    /// Encoder element name, or "auto".
    pub encoder: String,
    pub quality: Quality,
    pub show_cursor: bool,
    pub output_dir: PathBuf,
    /// `{date}`, `{time}` and `{source}` are replaced.
    pub filename_template: String,
    pub countdown: u32,
    pub panel: PanelMode,
    pub panel_corner: Corner,
    pub notifications: bool,
    pub tray: bool,
    pub autostart: bool,
    pub minimize_on_record: bool,
    pub theme: Theme,
    pub appearance: Appearance,
    /// Niri key combinations used in the generated config snippet.
    pub shortcuts: BTreeMap<String, String>,
    /// Portal restore tokens, keyed by source selection.
    pub restore_tokens: BTreeMap<String, String>,
    pub retention: Retention,
    /// Look for a newer release now and then (once a day at most). Off unless the user turns it on.
    pub check_updates: bool,
    /// When the last check was made, in seconds since 1970.
    pub last_update_check: u64,
    /// Show the recording controls even where they would be in the video.
    pub panel_in_video: bool,
}

pub const SHORTCUT_ACTIONS: [(&str, &str, &str); 5] = [
    ("toggle", "Start / stop recording", "Mod+Alt+R"),
    ("pause", "Pause / resume", "Mod+Alt+P"),
    ("open", "Open Halvex", "Mod+Alt+O"),
    ("region", "Record a region", "Mod+Alt+A"),
    ("screenshot", "Take a screenshot", "Mod+Shift+S"),
];

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: Source::default(),
            monitor: String::new(),
            record_mic: false,
            record_system: true,
            mic_device: String::new(),
            system_device: String::new(),
            audio_offset_ms: 0,
            camera: false,
            camera_device: String::new(),
            camera_corner: Corner::default(),
            height: 0,
            fps: 60,
            container: Container::default(),
            encoder: "auto".into(),
            quality: Quality::default(),
            show_cursor: true,
            output_dir: default_output_dir(),
            filename_template: "Recording {date} {time}".into(),
            countdown: 3,
            panel: PanelMode::default(),
            panel_corner: Corner::default(),
            notifications: true,
            tray: true,
            autostart: false,
            minimize_on_record: true,
            theme: Theme::default(),
            appearance: Appearance::default(),
            shortcuts: SHORTCUT_ACTIONS
                .iter()
                .map(|(k, _, v)| (k.to_string(), v.to_string()))
                .collect(),
            restore_tokens: BTreeMap::new(),
            retention: Retention::default(),
            check_updates: false,
            last_update_check: 0,
            panel_in_video: false,
        }
    }
}

pub fn default_output_dir() -> PathBuf {
    dirs::video_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Videos"))
        .join("Recordings")
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_default()
        .join("halvex/settings.toml")
}

/// Copies the settings file of the app's former name to its new place, once. The old file stays.
pub fn migrate_settings(old: &std::path::Path, new: &std::path::Path) -> bool {
    if new.exists() || !old.is_file() {
        return false;
    }
    let copied = new.parent().is_none_or(|d| fs::create_dir_all(d).is_ok()) && fs::copy(old, new).is_ok();
    if copied {
        tracing::info!("carried the settings over from {}", old.display());
    }
    copied
}

impl Settings {
    /// Loads settings. A broken file is kept aside and defaults are used. The first run after the
    /// app was renamed from NiriRec carries the old settings over.
    pub fn load() -> Self {
        let path = config_path();
        if let Some(old) = dirs::config_dir().map(|d| d.join("nirirec/settings.toml")) {
            migrate_settings(&old, &path);
        }
        Self::load_from(&path)
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        let mut settings = match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("invalid settings file, using defaults: {e}");
                let _ = fs::rename(path, path.with_extension("toml.invalid"));
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        settings.validate();
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&config_path())
    }

    /// The settings as a file to keep or share: without what belongs to this machine (screen-share
    /// permissions) or to this moment (when updates were last looked for).
    pub fn to_shareable(&self) -> String {
        let mut copy = self.clone();
        copy.restore_tokens.clear();
        copy.last_update_check = 0;
        toml::to_string_pretty(&copy).unwrap_or_default()
    }

    /// Reads settings from such a file. What belongs to this machine is kept as it is; everything else is
    /// replaced, then forced into range. An unreadable file is an error and changes nothing.
    pub fn from_shared(&self, text: &str) -> Result<Settings, String> {
        let mut imported: Settings = toml::from_str(text).map_err(|e| format!("not a Halvex settings file: {e}"))?;
        imported.restore_tokens = self.restore_tokens.clone();
        imported.last_update_check = self.last_update_check;
        imported.validate();
        Ok(imported)
    }

    pub fn save_to(&self, path: &std::path::Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text)?;
        fs::rename(tmp, path)
    }

    /// Forces every value into a supported range.
    pub fn validate(&mut self) {
        self.audio_offset_ms = self.audio_offset_ms.clamp(-500, 500);
        self.appearance.validate();
        self.retention.max_age_days = self.retention.max_age_days.min(3650);
        self.retention.max_total_gb = self.retention.max_total_gb.min(100_000);
        if ![24, 30, 60, 144].contains(&self.fps) {
            self.fps = 60;
        }
        if ![0, 480, 720, 1080, 1440, 2160].contains(&self.height) {
            self.height = 0;
        }
        if ![0, 3, 5, 10].contains(&self.countdown) {
            self.countdown = 3;
        }
        if !self.output_dir.is_absolute() {
            self.output_dir = default_output_dir();
        }
        if self.filename_template.trim().is_empty() || self.filename_template.contains('/') {
            self.filename_template = Self::default().filename_template;
        }
        for (key, _, default) in SHORTCUT_ACTIONS {
            let entry = self
                .shortcuts
                .entry(key.to_string())
                .or_insert_with(|| default.to_string());
            if !valid_shortcut(entry) {
                *entry = default.to_string();
            }
        }
    }

    /// A not-yet-existing path for a new recording or screenshot.
    pub fn new_file_path(&self, source: &str, extension: &str) -> PathBuf {
        let now = chrono::Local::now();
        let stem = self
            .filename_template
            .replace("{date}", &now.format("%Y-%m-%d").to_string())
            .replace("{time}", &now.format("%H-%M-%S").to_string())
            .replace("{source}", source);
        let mut path = self.output_dir.join(format!("{stem}.{extension}"));
        let mut n = 2;
        while path.exists() || crate::recording::partial_path(&path).exists() {
            path = self.output_dir.join(format!("{stem} ({n}).{extension}"));
            n += 1;
        }
        path
    }
}

/// Accepts niri key combinations such as `Mod+Alt+R` or `Print`.
pub fn valid_shortcut(s: &str) -> bool {
    let parts: Vec<&str> = s.split('+').collect();
    let Some((key, mods)) = parts.split_last() else {
        return false;
    };
    !key.is_empty()
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && mods
            .iter()
            .all(|m| ["Mod", "Super", "Alt", "Ctrl", "Shift"].contains(m))
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_travel_without_machine_specific_parts_and_come_back_in_range() {
        let mut mine = Settings::default();
        mine.restore_tokens.insert("k".into(), "TOKEN".into());
        mine.last_update_check = 42;
        let mut theirs = Settings::default();
        theirs.fps = 144;
        theirs.restore_tokens.insert("k".into(), "OTHER".into());
        theirs.appearance.zoom = 999;
        let text = theirs.to_shareable();
        assert!(!text.contains("OTHER"));
        let merged = mine.from_shared(&text).unwrap();
        assert_eq!(merged.fps, 144);
        assert_eq!(merged.appearance.zoom, 160, "out-of-range values are forced into range");
        assert_eq!(merged.restore_tokens.get("k").map(String::as_str), Some("TOKEN"));
        assert_eq!(merged.last_update_check, 42);
        assert!(mine.from_shared("fps = [not toml").is_err());
    }

    #[test]
    fn zoom_and_text_size_stay_in_range_and_old_files_get_the_defaults() {
        let mut a = Appearance { zoom: 10, text_size: 900, ..Appearance::default() };
        a.validate();
        assert_eq!((a.zoom, a.text_size), (80, 150));
        // A settings file written before these existed has neither key.
        let old: Appearance = toml::from_str("radius = 8").unwrap();
        assert_eq!((old.zoom, old.text_size, old.radius), (100, 100, 8));
    }

    #[test]
    fn settings_of_the_former_name_are_carried_over_once() {
        let dir = std::env::temp_dir().join(format!("halvex-migrate-{}", std::process::id()));
        let (old, new) = (dir.join("old/settings.toml"), dir.join("new/settings.toml"));
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "fps = 144\n").unwrap();
        assert!(migrate_settings(&old, &new));
        assert_eq!(Settings::load_from(&new).fps, 144);
        // Later changes are never overwritten by the old file, and the old file is kept.
        fs::write(&new, "fps = 30\n").unwrap();
        assert!(!migrate_settings(&old, &new));
        assert_eq!(Settings::load_from(&new).fps, 30);
        assert!(old.exists());
        assert!(!migrate_settings(&dir.join("none.toml"), &dir.join("other/settings.toml")));
        let _ = fs::remove_dir_all(dir);
    }

    use super::*;

    #[test]
    fn roundtrip_and_validation() {
        let dir = std::env::temp_dir().join(format!("halvex-settings-{}", std::process::id()));
        let path = dir.join("settings.toml");
        let mut s = Settings {
            fps: 30,
            record_mic: true,
            ..Default::default()
        };
        s.restore_tokens.insert("monitor:eDP-1".into(), "t".into());
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);

        fs::write(&path, "fps = 17\ncountdown = 99\noutput_dir = \"rel\"\n").unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!((loaded.fps, loaded.countdown), (60, 3));
        assert!(loaded.output_dir.is_absolute());

        fs::write(&path, "not toml {{{").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        assert!(path.with_extension("toml.invalid").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shortcuts() {
        assert!(valid_shortcut("Mod+Alt+R"));
        assert!(valid_shortcut("Print"));
        assert!(!valid_shortcut("Mod+"));
        assert!(!valid_shortcut("Hyper+R"));
        assert!(!valid_shortcut("Mod+R { spawn \"x\"; }"));
    }
}
