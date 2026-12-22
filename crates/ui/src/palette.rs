//! Colour palettes and personalisation. A theme is a [`Palette`]; the palette plus the user's
//! [`Appearance`] choices become [`Tokens`], the only colours the interface uses.

use iced::Color;
use halvex_core::config::{Appearance, Theme};

type Rgb = [f64; 3];

pub fn parse(hex: &str) -> Rgb {
    let h = hex.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).unwrap_or(0);
    [
        f64::from((v >> 16) & 0xff) / 255.0,
        f64::from((v >> 8) & 0xff) / 255.0,
        f64::from(v & 0xff) / 255.0,
    ]
}

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// WCAG relative luminance.
fn luminance(c: Rgb) -> f64 {
    let f = |v: f64| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Text colour that reads on `background`.
fn readable_on(background: Rgb) -> Rgb {
    let dark = [0.07, 0.09, 0.08];
    let light = [0.98, 0.98, 0.97];
    if contrast_ratio(background, dark) >= contrast_ratio(background, light) {
        dark
    } else {
        light
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub id: Theme,
    pub name: &'static str,
    pub blurb: &'static str,
    pub dark: bool,
    pub background: &'static str,
    pub sidebar: &'static str,
    pub surface: &'static str,
    pub elevated: &'static str,
    pub border: &'static str,
    pub accent: &'static str,
    /// Part of each palette's design; kept for themes that need a second accent.
    #[allow(dead_code)]
    pub accent2: &'static str,
    pub text: &'static str,
    pub text2: &'static str,
    pub muted: &'static str,
}

macro_rules! palette {
    ($id:ident, $name:expr, $blurb:expr, $dark:expr, [$bg:expr, $side:expr, $surf:expr, $elev:expr, $border:expr], [$acc:expr, $acc2:expr], [$text:expr, $text2:expr, $muted:expr]) => {
        Palette {
            id: Theme::$id,
            name: $name,
            blurb: $blurb,
            dark: $dark,
            background: $bg,
            sidebar: $side,
            surface: $surf,
            elevated: $elev,
            border: $border,
            accent: $acc,
            accent2: $acc2,
            text: $text,
            text2: $text2,
            muted: $muted,
        }
    };
}

pub const PALETTES: [Palette; 26] = [
    palette!(MidnightForest, "Midnight Forest", "Quiet evergreen at night", true,
        ["#101713", "#131D17", "#19251D", "#202F25", "#2A3B30"], ["#78A982", "#A2BE91"],
        ["#E8EEE7", "#A1B1A3", "#73867A"]),
    palette!(DeepEvergreen, "Deep Evergreen", "Rich emerald and pine", true,
        ["#101A16", "#14211A", "#1B2B22", "#24382A", "#2D4436"], ["#4F9870", "#8DBB91"],
        ["#E8F0E8", "#A3B8A8", "#728A7A"]),
    palette!(MossStone, "Moss & Stone", "Sage, moss and warm grey", true,
        ["#171B17", "#20271F", "#293329", "#344034", "#3E4C3E"], ["#9AAE76", "#BBC69C"],
        ["#ECEFE5", "#B3BAA6", "#818A74"]),
    palette!(EnchantedForest, "Enchanted Forest", "Deep emerald with a glow", true,
        ["#101615", "#14201E", "#1B2A27", "#263B34", "#2F4840"], ["#40A77B", "#8CD8A9"],
        ["#E8F5ED", "#A0BCAE", "#6E8D7E"]),
    palette!(ForestCanopy, "Forest Canopy", "Sunlight through leaves", true,
        ["#14180F", "#191F12", "#222A18", "#2C361F", "#37432A"], ["#8CC152", "#C5D86D"],
        ["#EEF1DD", "#B6BE9A", "#858C6E"]),
    palette!(AutumnWoodland, "Autumn Woodland", "Olive, brown and ember", true,
        ["#1A1710", "#1F1C12", "#2B2417", "#372E1D", "#46391F"], ["#D9772B", "#D9A94A"],
        ["#F3E9D2", "#BFB296", "#8D8267"]),
    palette!(Everforest, "Everforest", "Soft green and warm cream", true,
        ["#2D353B", "#272E33", "#343F44", "#3D484D", "#475258"], ["#A7C080", "#83C092"],
        ["#D3C6AA", "#9DA9A0", "#7A8478"]),
    palette!(EverforestLight, "Everforest Light", "Cream paper, leaf green", false,
        ["#FDF6E3", "#F4F0D9", "#FFFBEF", "#FFFBEF", "#E6E2CC"], ["#5E7200", "#35A77C"],
        ["#5C6A72", "#708089", "#939F91"]),
    palette!(CatppuccinMocha, "Catppuccin Mocha", "Warm mauve on soft dark", true,
        ["#1E1E2E", "#181825", "#262637", "#313244", "#45475A"], ["#CBA6F7", "#89B4FA"],
        ["#CDD6F4", "#A6ADC8", "#8087A2"]),
    palette!(CatppuccinLatte, "Catppuccin Latte", "Creamy light with mauve", false,
        ["#EFF1F5", "#E6E9EF", "#FFFFFF", "#FFFFFF", "#CCD0DA"], ["#8839EF", "#1E66F5"],
        ["#4C4F69", "#5C5F77", "#7C7F93"]),
    palette!(TokyoNight, "Tokyo Night", "Neon blue after dark", true,
        ["#1A1B26", "#16161E", "#1F2335", "#292E42", "#3B4261"], ["#7AA2F7", "#BB9AF7"],
        ["#C0CAF5", "#9AA5CE", "#7581B3"]),
    palette!(GruvboxDark, "Gruvbox Dark", "Retro amber and earth", true,
        ["#282828", "#1D2021", "#32302F", "#3C3836", "#504945"], ["#FABD2F", "#B8BB26"],
        ["#EBDBB2", "#BDAE93", "#A09483"]),
    palette!(GruvboxLight, "Gruvbox Light", "Retro parchment", false,
        ["#FBF1C7", "#F2E5BC", "#FDF6D8", "#FDF6D8", "#D5C4A1"], ["#AF3A03", "#79740E"],
        ["#3C3836", "#504945", "#7C6F64"]),
    palette!(Nord, "Nord", "Arctic, calm blue-grey", true,
        ["#2E3440", "#2B303B", "#3B4252", "#434C5E", "#4C566A"], ["#88C0D0", "#81A1C1"],
        ["#ECEFF4", "#D8DEE9", "#9AA5BD"]),
    palette!(Dracula, "Dracula", "Purple and pink on ink", true,
        ["#282A36", "#21222C", "#303341", "#3A3D4F", "#44475A"], ["#BD93F9", "#FF79C6"],
        ["#F8F8F2", "#C5C8E0", "#8E9AC9"]),
    palette!(RosePine, "Rosé Pine", "Soho evenings, soft rose", true,
        ["#191724", "#16141F", "#1F1D2E", "#26233A", "#403D52"], ["#C4A7E7", "#EBBCBA"],
        ["#E0DEF4", "#A6A2C0", "#8682A0"]),
    palette!(SolarizedDark, "Solarized Dark", "Precision teal and blue", true,
        ["#002B36", "#00252F", "#073642", "#0E4452", "#1C5361"], ["#268BD2", "#2AA198"],
        ["#93A1A1", "#839496", "#7C9096"]),
    palette!(OneDark, "One Dark", "The editor classic", true,
        ["#282C34", "#21252B", "#2C313A", "#333842", "#3E4451"], ["#61AFEF", "#C678DD"],
        ["#ABB2BF", "#9DA5B4", "#7F848E"]),
    palette!(Monokai, "Monokai", "Classic green and pink on olive", true,
        ["#272822", "#1E1F1C", "#31322C", "#3A3B33", "#49483E"], ["#A6E22E", "#F92672"],
        ["#F8F8F2", "#CFCFC2", "#90908A"]),
    palette!(AyuDark, "Ayu Dark", "Deep ink, golden accent", true,
        ["#0B0E14", "#090C11", "#11151C", "#1B2030", "#2D3640"], ["#E6B450", "#39BAE6"],
        ["#BFBDB6", "#9A9892", "#7B8494"]),
    palette!(AyuMirage, "Ayu Mirage", "Dusk blue, soft gold", true,
        ["#1F2430", "#1A1F29", "#232834", "#2D3340", "#3A4152"], ["#FFCC66", "#73D0FF"],
        ["#CCCAC2", "#A9A7A0", "#8089A0"]),
    palette!(AyuLight, "Ayu Light", "Clean white, warm orange", false,
        ["#FCFCFC", "#F3F4F5", "#FFFFFF", "#FFFFFF", "#E0E3E7"], ["#FF9940", "#399EE6"],
        ["#5C6166", "#6C7480", "#8A9199"]),
    palette!(GithubDark, "GitHub Dark", "Familiar dark, blue links", true,
        ["#0D1117", "#010409", "#161B22", "#21262D", "#30363D"], ["#58A6FF", "#3FB950"],
        ["#E6EDF3", "#9DA7B3", "#7D8590"]),
    palette!(GithubLight, "GitHub Light", "Familiar light, blue links", false,
        ["#F6F8FA", "#EAEEF2", "#FFFFFF", "#FFFFFF", "#D0D7DE"], ["#0969DA", "#1A7F37"],
        ["#1F2328", "#59636E", "#6E7781"]),
    palette!(DarkMinimal, "Dark Minimal", "Neutral graphite", true,
        ["#141416", "#17171A", "#1E1E22", "#26262B", "#2E2E34"], ["#7B93F5", "#A5B4F8"],
        ["#EDEDEF", "#A0A0A8", "#74747C"]),
    palette!(LightMinimal, "Light Minimal", "Warm off-white", false,
        ["#F7F5F0", "#EFECE6", "#FFFFFF", "#FFFFFF", "#E0DCD2"], ["#3F7A58", "#2F6146"],
        ["#23261F", "#5E645A", "#8A8F84"]),
];

pub fn palette_for(theme: Theme, system_dark: bool) -> Palette {
    let id = match theme {
        Theme::System if system_dark => Theme::MidnightForest,
        Theme::System => Theme::LightMinimal,
        other => other,
    };
    PALETTES.iter().find(|p| p.id == id).copied().unwrap_or(PALETTES[0])
}

/// Resolved colours after personalisation.
#[derive(Clone, Debug)]
pub struct Tokens {
    pub dark: bool,
    pub background: Rgb,
    pub sidebar: Rgb,
    pub surface: Rgb,
    pub elevated: Rgb,
    pub border: Rgb,
    pub border_alpha: f64,
    pub accent: Rgb,
    pub accent_hover: Rgb,
    pub accent_fg: Rgb,
    pub text: Rgb,
    pub text2: Rgb,
    pub muted: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub error: Rgb,
    pub record: Rgb,
}

pub fn tokens(palette: &Palette, appearance: &Appearance) -> Tokens {
    let dark = palette.dark;
    let toward_depth = if dark { [0.0; 3] } else { [1.0; 3] };
    let toward_lift = if dark { [1.0; 3] } else { [0.0; 3] };
    // Background intensity: positive is deeper (towards black, or towards white in light).
    let depth = f64::from(appearance.background) / 10.0 * 0.35;
    let shade = |c: &str| {
        let c = parse(c);
        if depth >= 0.0 {
            mix(c, toward_depth, depth)
        } else {
            mix(c, toward_lift, -depth * 0.5)
        }
    };
    let background = shade(palette.background);
    let sidebar = shade(palette.sidebar);
    // Contrast: pushes surfaces away from the background.
    let push = f64::from(appearance.contrast) / 10.0 * 0.5;
    let spread = |c: &str| {
        let c = parse(c);
        if push >= 0.0 {
            mix(c, toward_lift, push * 0.25)
        } else {
            mix(c, background, -push)
        }
    };
    let surface = spread(palette.surface);
    let elevated = spread(palette.elevated);

    let base_accent = if appearance.accent.is_empty() {
        parse(palette.accent)
    } else {
        parse(&appearance.accent)
    };
    let text = parse(palette.text);
    let mut text2 = parse(palette.text2);
    let mut muted = parse(palette.muted);
    // Keep secondary text readable whatever the user did to the background.
    for (c, min) in [(&mut text2, 4.5), (&mut muted, 3.0)] {
        let mut n = 0;
        while contrast_ratio(*c, surface) < min && n < 12 {
            *c = mix(*c, text, 0.15);
            n += 1;
        }
    }
    let status = |d: &str, l: &str| parse(if dark { d } else { l });
    Tokens {
        dark,
        background,
        sidebar,
        surface,
        elevated,
        border: parse(palette.border),
        border_alpha: f64::from(appearance.borders) / 50.0,
        accent: base_accent,
        accent_hover: mix(base_accent, toward_lift, 0.14),
        accent_fg: readable_on(base_accent),
        text,
        text2,
        muted,
        success: status("#6fcf8a", "#2f8a4d"),
        warning: status("#e8b34a", "#a8690a"),
        error: status("#ef6b6b", "#c43d3d"),
        record: status("#f0585d", "#d83a40"),
    }
}


/// An opaque iced colour.
pub fn c(rgb: Rgb) -> Color {
    Color::from_rgb(rgb[0] as f32, rgb[1] as f32, rgb[2] as f32)
}

pub fn alpha(rgb: Rgb, a: f32) -> Color {
    Color::from_rgba(rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, a)
}

#[cfg(test)]
mod theme_tests {
    use super::*;
    use halvex_core::config::Appearance;

    #[test]
    fn every_theme_is_readable_and_has_a_palette() {
        for p in PALETTES.iter() {
            let t = tokens(p, &Appearance::default());
            assert!(contrast_ratio(t.text, t.surface) >= 4.5, "{}: text on surface", p.name);
            assert!(contrast_ratio(t.text, t.background) >= 4.5, "{}: text on background", p.name);
            assert!(contrast_ratio(t.text2, t.surface) >= 4.5, "{}: secondary text on surface", p.name);
            assert!(contrast_ratio(t.muted, t.surface) >= 3.0, "{}: muted text on surface", p.name);
            assert_eq!(palette_for(p.id, true).id, p.id);
        }
    }

    #[test]
    fn popular_schemes_keep_their_signature_colours() {
        let mocha = palette_for(Theme::CatppuccinMocha, false);
        assert_eq!((mocha.background, mocha.accent, mocha.text), ("#1E1E2E", "#CBA6F7", "#CDD6F4"));
        assert_eq!(palette_for(Theme::Nord, false).background, "#2E3440");
        assert_eq!(palette_for(Theme::Monokai, false).accent, "#A6E22E");
        assert!(!palette_for(Theme::AyuLight, true).dark && !palette_for(Theme::GithubLight, true).dark);
        assert_eq!(palette_for(Theme::TokyoNight, false).accent, "#7AA2F7");
        assert!(!palette_for(Theme::CatppuccinLatte, true).dark && !palette_for(Theme::GruvboxLight, true).dark);
        // Every name is unique, so the grid never shows two identical cards.
        let mut names: Vec<_> = PALETTES.iter().map(|p| p.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PALETTES.len());
    }

    #[test]
    fn everforest_keeps_its_signature_colours() {
        let dark = palette_for(Theme::Everforest, false);
        assert!(dark.dark);
        assert_eq!((dark.background, dark.accent, dark.text), ("#2D353B", "#A7C080", "#D3C6AA"));
        assert!(!palette_for(Theme::EverforestLight, true).dark);
    }
}
