//! The icon set (see assets/icons/generate.py): filled shapes, recoloured by the widget that shows them.

use iced::widget::svg::Handle;
use std::{collections::HashMap, sync::OnceLock};

const ICONS: [(&str, &[u8]); 75] = [
    ("cursor", include_bytes!("../assets/icons/nr-cursor-symbolic.svg")),
    ("arrow", include_bytes!("../assets/icons/nr-arrow-symbolic.svg")),
    ("square", include_bytes!("../assets/icons/nr-square-symbolic.svg")),
    ("circle", include_bytes!("../assets/icons/nr-circle-symbolic.svg")),
    ("highlighter", include_bytes!("../assets/icons/nr-highlighter-symbolic.svg")),
    ("type", include_bytes!("../assets/icons/nr-type-symbolic.svg")),
    ("blur", include_bytes!("../assets/icons/nr-blur-symbolic.svg")),
    ("undo", include_bytes!("../assets/icons/nr-undo-symbolic.svg")),
    ("redo", include_bytes!("../assets/icons/nr-redo-symbolic.svg")),
    ("copy", include_bytes!("../assets/icons/nr-copy-symbolic.svg")),
    ("download", include_bytes!("../assets/icons/nr-download-symbolic.svg")),
    ("pin", include_bytes!("../assets/icons/nr-pin-symbolic.svg")),
    ("scan-text", include_bytes!("../assets/icons/nr-scan-text-symbolic.svg")),
    ("qr", include_bytes!("../assets/icons/nr-qr-symbolic.svg")),
    ("image", include_bytes!("../assets/icons/nr-image-symbolic.svg")),
    ("scissors", include_bytes!("../assets/icons/nr-scissors-symbolic.svg")),
    ("back", include_bytes!("../assets/icons/nr-back-symbolic.svg")),
    ("camera", include_bytes!("../assets/icons/nr-camera-symbolic.svg")),
    ("check", include_bytes!("../assets/icons/nr-check-symbolic.svg")),
    ("chevron-down", include_bytes!("../assets/icons/nr-chevron-down-symbolic.svg")),
    ("clock", include_bytes!("../assets/icons/nr-clock-symbolic.svg")),
    ("close", include_bytes!("../assets/icons/nr-close-symbolic.svg")),
    ("minimize", include_bytes!("../assets/icons/nr-minimize-symbolic.svg")),
    ("star", include_bytes!("../assets/icons/nr-star-symbolic.svg")),
    ("move", include_bytes!("../assets/icons/nr-move-symbolic.svg")),
    ("marker", include_bytes!("../assets/icons/nr-marker-symbolic.svg")),
    ("line", include_bytes!("../assets/icons/nr-line-symbolic.svg")),
    ("double-arrow", include_bytes!("../assets/icons/nr-double-arrow-symbolic.svg")),
    ("oval-fill", include_bytes!("../assets/icons/nr-oval-fill-symbolic.svg")),
    ("number", include_bytes!("../assets/icons/nr-number-symbolic.svg")),
    ("number-pointer", include_bytes!("../assets/icons/nr-number-pointer-symbolic.svg")),
    ("number-arrow", include_bytes!("../assets/icons/nr-number-arrow-symbolic.svg")),
    ("text-pointer", include_bytes!("../assets/icons/nr-text-pointer-symbolic.svg")),
    ("text-arrow", include_bytes!("../assets/icons/nr-text-arrow-symbolic.svg")),
    ("droplet", include_bytes!("../assets/icons/nr-droplet-symbolic.svg")),
    ("warning", include_bytes!("../assets/icons/nr-warning-symbolic.svg")),
    ("question", include_bytes!("../assets/icons/nr-question-symbolic.svg")),
    ("star-fill", include_bytes!("../assets/icons/nr-star-fill-symbolic.svg")),
    ("tag", include_bytes!("../assets/icons/nr-tag-symbolic.svg")),
    ("win-minimize", include_bytes!("../assets/icons/win-minimize.svg")),
    ("win-maximize", include_bytes!("../assets/icons/win-maximize.svg")),
    ("win-close", include_bytes!("../assets/icons/win-close.svg")),
    ("maximize", include_bytes!("../assets/icons/nr-maximize-symbolic.svg")),
    ("dashboard", include_bytes!("../assets/icons/nr-dashboard-symbolic.svg")),
    ("external", include_bytes!("../assets/icons/nr-external-symbolic.svg")),
    ("folder", include_bytes!("../assets/icons/nr-folder-symbolic.svg")),
    ("hard-drive", include_bytes!("../assets/icons/nr-hard-drive-symbolic.svg")),
    ("info", include_bytes!("../assets/icons/nr-info-symbolic.svg")),
    ("keyboard", include_bytes!("../assets/icons/nr-keyboard-symbolic.svg")),
    ("leaf", include_bytes!("../assets/icons/nr-leaf-symbolic.svg")),
    ("library", include_bytes!("../assets/icons/nr-library-symbolic.svg")),
    ("list", include_bytes!("../assets/icons/nr-list-symbolic.svg")),
    ("mic-off", include_bytes!("../assets/icons/nr-mic-off-symbolic.svg")),
    ("mic", include_bytes!("../assets/icons/nr-mic-symbolic.svg")),
    ("monitor", include_bytes!("../assets/icons/nr-monitor-symbolic.svg")),
    ("monitors", include_bytes!("../assets/icons/nr-monitors-symbolic.svg")),
    ("more", include_bytes!("../assets/icons/nr-more-symbolic.svg")),
    ("palette", include_bytes!("../assets/icons/nr-palette-symbolic.svg")),
    ("pause", include_bytes!("../assets/icons/nr-pause-symbolic.svg")),
    ("pencil", include_bytes!("../assets/icons/nr-pencil-symbolic.svg")),
    ("play", include_bytes!("../assets/icons/nr-play-symbolic.svg")),
    ("record", include_bytes!("../assets/icons/nr-record-symbolic.svg")),
    ("region", include_bytes!("../assets/icons/nr-region-symbolic.svg")),
    ("rotate", include_bytes!("../assets/icons/nr-rotate-symbolic.svg")),
    ("search", include_bytes!("../assets/icons/nr-search-symbolic.svg")),
    ("settings", include_bytes!("../assets/icons/nr-settings-symbolic.svg")),
    ("sort", include_bytes!("../assets/icons/nr-sort-symbolic.svg")),
    ("sparkles", include_bytes!("../assets/icons/nr-sparkles-symbolic.svg")),
    ("speaker-off", include_bytes!("../assets/icons/nr-speaker-off-symbolic.svg")),
    ("speaker", include_bytes!("../assets/icons/nr-speaker-symbolic.svg")),
    ("stop", include_bytes!("../assets/icons/nr-stop-symbolic.svg")),
    ("trash", include_bytes!("../assets/icons/nr-trash-symbolic.svg")),
    ("webcam", include_bytes!("../assets/icons/nr-webcam-symbolic.svg")),
    ("window", include_bytes!("../assets/icons/nr-window-symbolic.svg")),
    ("zap", include_bytes!("../assets/icons/nr-zap-symbolic.svg")),
]; 

/// The icon called `name` (for example `"record"`; no prefix or suffix).
pub fn icon(name: &str) -> Handle {
    static CACHE: OnceLock<HashMap<&'static str, Handle>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        ICONS
            .iter()
            .map(|(n, bytes)| (*n, Handle::from_memory(*bytes)))
            .collect()
    });
    cache
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("no icon called {name}"))
}
