//! Global keys on KDE. niri reads a key-binding file that Halvex can write; KDE has none, so Halvex
//! registers its actions with the desktop's GlobalShortcuts portal. KDE then lists them under
//! System Settings → Shortcuts, where the keys can be changed, and tells Halvex when one is pressed.

use crate::{app::Message, cli::Command, ext};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures::StreamExt;
use halvex_core::config::{Settings, SHORTCUT_ACTIONS};

/// A key as written in the settings (`Mod+Alt+R`) in the form the shortcuts portal wants (`LOGO+ALT+r`).
pub fn trigger(written: &str) -> String {
    written
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|part| match part.to_lowercase().as_str() {
            "mod" | "super" | "win" | "meta" | "logo" => "LOGO".to_string(),
            "alt" => "ALT".to_string(),
            "ctrl" | "control" => "CTRL".to_string(),
            "shift" => "SHIFT".to_string(),
            // A letter is its lower-case keysym; names such as Print or F5 stay as written.
            _ if part.chars().count() == 1 => part.to_lowercase(),
            _ => part.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// What was registered: each action with the keys KDE has for it right now.
#[derive(Clone, Debug, PartialEq)]
pub struct Bound {
    pub id: String,
    pub label: String,
    pub keys: String,
}

/// Registers the actions in the background and keeps listening. The outcome comes back as
/// `Message::KeysBound`; each press is sent on as the matching command.
pub fn start(settings: &Settings) {
    let wanted: Vec<(String, String, String)> = SHORTCUT_ACTIONS
        .iter()
        .map(|(id, label, default)| {
            let keys = settings.shortcuts.get(*id).map_or(*default, String::as_str);
            ((*id).to_string(), (*label).to_string(), trigger(keys))
        })
        .collect();
    // On the runtime the screen capture uses: ashpd keeps one D-Bus connection for the whole process, and it
    // lives only as long as the runtime that first used it. A runtime of our own would end when the
    // registration is cancelled, and take every later screen-capture request down with it.
    match halvex_core::capture::runtime() {
        Ok(runtime) => {
            runtime.spawn(async move {
                if let Err(e) = listen(wanted).await {
                    tracing::warn!("global shortcuts: {e}");
                    ext::emit(Message::KeysBound(Err(e.to_string())));
                }
            });
        }
        Err(e) => ext::emit(Message::KeysBound(Err(e.to_string()))),
    }
}

async fn listen(wanted: Vec<(String, String, String)>) -> Result<(), ashpd::Error> {
    // A program started from a shell or an autostart file is not known to the portal by name; this tells it.
    if let Ok(id) = ashpd::AppID::try_from(halvex_core::niri::APP_ID) {
        let _ = ashpd::register_host_app(id).await;
    }
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let list: Vec<NewShortcut> = wanted
        .iter()
        .map(|(id, label, keys)| NewShortcut::new(id.as_str(), label.as_str()).preferred_trigger(keys.as_str()))
        .collect();
    let response = portal.bind_shortcuts(&session, &list, None, Default::default()).await?.response()?;
    let bound = response
        .shortcuts()
        .iter()
        .map(|s| Bound {
            id: s.id().to_string(),
            label: wanted.iter().find(|w| w.0 == s.id()).map_or_else(|| s.description().to_string(), |w| w.1.clone()),
            keys: s.trigger_description().to_string(),
        })
        .collect();
    ext::emit(Message::KeysBound(Ok(bound)));
    let mut pressed = portal.receive_activated().await?;
    while let Some(press) = pressed.next().await {
        if let Some(command) = Command::from_name(press.shortcut_id()) {
            ext::emit(Message::Command(command));
        }
    }
    // The session must outlive the loop above, or KDE drops the registration.
    drop(session);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_keys_become_portal_triggers() {
        assert_eq!(trigger("Mod+Alt+R"), "LOGO+ALT+r");
        assert_eq!(trigger("Mod+Shift+S"), "LOGO+SHIFT+s");
        assert_eq!(trigger("Super+Ctrl+Print"), "LOGO+CTRL+Print");
        assert_eq!(trigger(" ctrl + F5 "), "CTRL+F5");
        assert_eq!(trigger(""), "");
    }

    #[test]
    fn every_default_key_converts() {
        for (_, _, keys) in SHORTCUT_ACTIONS {
            let t = trigger(keys);
            assert!(t.starts_with("LOGO+"), "{keys} -> {t}");
            assert!(!t.contains(' '));
        }
    }
}
