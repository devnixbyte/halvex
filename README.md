<div align="center">

<img src="data/dev.halvex.Halvex.svg" width="120" alt="Halvex logo">

# Halvex

### Record. Capture. Mark up. Keep it all in one place.

**A fast, native screen recorder and screenshot tool for Wayland**, built for
[niri](https://github.com/YaLTeR/niri) and KDE Plasma, and written entirely in Rust.

[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-7fb08a?style=for-the-badge)](LICENSE)
[![Rust](https://img.shields.io/badge/made%20with-Rust-e5c07b?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Wayland](https://img.shields.io/badge/Wayland-only-7fbbb3?style=for-the-badge)](https://wayland.freedesktop.org)
[![Stars](https://img.shields.io/github/stars/devnixbyte/halvex?style=for-the-badge&color=a7c080)](https://github.com/devnixbyte/halvex/stargazers)

[Highlights](#highlights) · [Screenshots](#a-look-around) · [Install](#install) · [Use it](#use-it) · [Desktops](#desktops) · [Privacy](#privacy) · [Development](#development)

<br>

<img src="docs/screenshots/record.png" width="900" alt="Halvex, the Record page">

</div>

<br>

Halvex records a monitor, a window or a region with **hardware encoding**, takes screenshots you can **mark up on the spot**,
and keeps everything in a **library** where you can play, cut, convert and tidy it. There is no X11, no web view and no
GTK or Qt: the interface is drawn on the GPU with [iced](https://iced.rs), video goes through PipeWire and the XDG
Desktop Portal, and encoding is done by GStreamer.

## Highlights

| | |
| --- | --- |
| 🎬 **Record anything** | One monitor, all of them, a window or a region, with mic and system sound, H.264 / H.265 / AV1 / VP9 in five containers. |
| ⚡ **Hardware encoding** | VA-API and NVENC are found by really encoding a few frames, with software as the fallback. |
| 🖼️ **Screenshots with markup** | Freeze the screen, drag an area, draw arrows, numbers, text, blur. Copy, save, pin, or read the text and QR codes in it. |
| ▶️ **Plays in the app** | Watch recordings right in the library, with a seek bar and full screen. No other player needed. |
| ✂️ **Edit without risk** | Cut, make a GIF, a smaller copy or another format with `ffmpeg`. The original is never touched. |
| 🙈 **Out of the picture** | The control panel stays where the video cannot contain it. Nothing of Halvex is in your recording unless you ask. |
| 🎨 **26 themes** | Everforest, Catppuccin, Tokyo Night, Gruvbox, Nord, Dracula and more, plus your own accent colour. |
| 🔒 **Private by design** | It talks to nothing on the internet on its own. No account, no telemetry. |

## Quick start

```sh
git clone https://github.com/devnixbyte/halvex.git
cd halvex
packaging/install.sh      # checks dependencies, builds, installs into ~/.local (no root)
halvex                    # then press the big record button
```

The installer lists any missing packages and never installs anything itself. See [Install](#install) for the full list.

## Features

### Recording

- **Any source**: one monitor, all monitors, a window or a drag-selected region.
- **Sound**: microphone, system audio or both, with live level meters, an A/V offset trim, and a **test** that shows you the
  level and a spectrum before you record.
- **Codecs and containers**: H.264, H.265, AV1 and VP9 in **MP4, MKV, WebM, MOV** (QuickTime) or **TS** (a transport
  stream that still plays if it is cut off). WebM takes VP9 or AV1; MOV and TS take H.264 or H.265. The Library's
  "change the format" tool offers the same five. Hardware encoders (VA-API, NVENC) are found by actually encoding a few
  frames, with software as the fallback.
- **Frame rate that fits your screen**: Halvex reads the refresh rate of your monitors and offers the rates between 24
  and what the screen can show (up to 240), or **Match screen** to record at the screen's own rate (the monitor you
  picked, or the fastest one). It tells you when a chosen rate is more than the screen shows. A countdown, pause and
  resume, and automatic recovery of a recording that was cut short by a crash come with it.
- **Out of the picture**: the control panel (optional) is placed where the video cannot contain it, outside a recorded
  region, on a second monitor, or while you record a window. Nothing about Halvex is in your recording unless you ask.
- **A tray icon that tells you what is going on**: a steady red dot in the same corner-bracket frame as the other states while recording (nothing blinks), the countdown number, the elapsed time
  in its menu.

### Screenshots

- Press `Mod+Shift+S`: the screen freezes, you drag an area and **mark it up**. The tools match the ones in KDE's
  Spectacle and a few more, kept in groups so the toolbar stays short (press a group's button again to open the rest):
  **pen** and **marker pen**; **line**, **arrow** and **double arrow**; **rectangle**, **ellipse**, and see-through
  **highlight box** and **highlight oval**; **numbers** that count up by themselves, with a pointer or an arrow;
  **text**, with a pointer or an arrow; **hide** with a mosaic or a smooth blur; and **stickers** (check, cross, warning,
  question, star).
- **Select and move** markup after drawing it (the Move tool, key `V`): drag it, copy it with `Ctrl+D`, remove it with
  Delete. Every change, including moving, copying and deleting, can be undone and redone.
- **Copy** it, **save** it, **pin** it above your windows, open it in an editing window of its own (the markup stays
  editable), or copy the **text** (OCR) or **QR code** inside it.
- The toolbar can be dragged anywhere and always stays on screen.

### Library

- Thumbnails, search, sort, grid or list, rename, and recovery of unfinished recordings.
- **Plays videos inside the app**, with a seek bar, pause (Space) and **full screen** (F, double-click or the button; Esc
  leaves). "Open externally" still hands the file to your default player.
- **Favourites and tags**, with filter chips.
- **Edit and export** with `ffmpeg`, without touching the original:
  cut a piece (on the exact frame, or instantly), make a **GIF**, make a **smaller copy**, or change the **format**.
  Each shows progress and can be cancelled.
- **Share**: copy a recording to the clipboard as a file, so you can paste it into a chat or a folder.
- **Keep it tidy**: optionally move recordings older than N days, or beyond a size limit, to the trash. It is **off by default**,
  keeps favourites, never proposes the newest recording or anything from the last day, and always shows you exactly what
  would go before anything moves.

### Everything else

- **26 colour themes** (Everforest, Catppuccin, Tokyo Night, Gruvbox, Nord, Dracula, Rosé Pine, GitHub and more), your
  own accent colour, corner roundness, density, an interface **zoom** and a **text size** setting.
- **Settings export and import**, an **update check** (a button; or once a day if you turn it on) and a
  **problem report** that is a plain text file with your name and folders removed, to read before you share it.
- niri and KDE integration that finds out for itself which desktop it is on, see [Desktops](#desktops).

## A look around

<table>
<tr>
<td width="50%"><img src="docs/screenshots/library.png" alt="The Recordings page with favourites and tags"><br><sub><b>Library</b>: favourites, tags, search and sort</sub></td>
<td width="50%"><img src="docs/screenshots/edit-export.png" alt="Cutting a piece of a recording"><br><sub><b>Edit and export</b>: cut, GIF, smaller copy, other format</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/screenshot.png" alt="The screenshot editor with markup and its toolbar"><br><sub><b>Screenshot editor</b>: mark up, copy, pin, read text and QR codes</sub></td>
<td width="50%"><img src="docs/screenshots/audio.png" alt="The audio test with a level bar and spectrum"><br><sub><b>Audio test</b>: see your microphone move before you record</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/appearance.png" alt="Theme choices"><br><sub><b>Themes</b>: 26 of them, plus your own accent</sub></td>
<td width="50%" valign="middle"><img src="docs/screenshots/tray.png" alt="The tray icon in each state"><br><sub><b>The tray icon</b> in each state</sub></td>
</tr>
</table>

## Install

### Requirements

Arch and CachyOS packages. The installer lists what is missing and **never installs anything itself**.

| For | Packages |
| --- | --- |
| Everything | `gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad gst-plugins-ugly gst-plugin-pipewire gst-plugin-va gst-libav pipewire wireplumber xdg-desktop-portal ffmpeg vulkan-icd-loader libxkbcommon` |
| Building | `cargo pkgconf` |
| On niri | `xdg-desktop-portal-gnome grim wl-clipboard` |
| On KDE Plasma | `xdg-desktop-portal-kde spectacle libkscreen wl-clipboard` |
| Optional | `tesseract tesseract-data-eng zbar` (read text or QR codes in a screenshot) |

The best-looking text uses the **Adwaita Sans** font if you have it; otherwise your system's default sans-serif is used.

### Build and install

```sh
packaging/install.sh      # checks dependencies, builds, installs into ~/.local (no root)
packaging/uninstall.sh    # removes it again; recordings and settings are left alone
```

Or build a package with `cd packaging && makepkg -si` (the `PKGBUILD` has not yet been tried on a clean system).
Make sure `~/.local/bin` is in your `PATH`, because the key bindings run `halvex`.

## Use it

Start **Halvex** from your launcher, press the big record button, and pick what to share in the portal's dialog.
Everything can also be driven from the command line, which talks to the running instance or starts one:

```text
halvex                  open the window
halvex toggle           start or stop a recording
halvex pause            pause or resume
halvex stop
halvex region           pick a region, then record it
halvex screenshot       freeze the screen and mark up an area
halvex open | library | settings | quit
halvex --background     start with no window (for autostart)
```

| Default key | Does |
| --- | --- |
| `Mod+Alt+R` | start or stop recording |
| `Mod+Alt+P` | pause or resume |
| `Mod+Alt+A` | record a region |
| `Mod+Alt+O` | open Halvex |
| `Mod+Shift+S` | screenshot |

On niri the keys are written into your config for you (Settings → Niri). On KDE Halvex registers them with the desktop,
and you can change them in System Settings → Shortcuts.

## Desktops

Halvex looks at its environment when it starts (`NIRI_SOCKET`, then `XDG_CURRENT_DESKTOP`, `XDG_SESSION_DESKTOP`,
`DESKTOP_SESSION`) and picks the matching way of doing the few things that differ. Recording itself is the same
everywhere: the ScreenCast portal and PipeWire.

| | niri | KDE Plasma (Wayland) |
| --- | --- | --- |
| Monitor list | niri IPC | `kscreen-doctor -j` |
| Screenshot capture | `grim` | `spectacle` (whole desktop, cut per monitor) |
| Window screenshot | click the window | the active window, by `spectacle` |
| Global keys | keybinds written into `config.kdl` | the GlobalShortcuts portal |
| Window frame | none (Halvex draws a close button) | Halvex draws its own title bar with minimize, maximize and close |
| Settings page | Niri | KDE |

**Where it stands.** niri is what this was built and used on. On KDE Plasma 6.8 the interface, the monitor list, the window
buttons and the screen-frame handling have been run for real. Screenshots through `spectacle`, the shortcut registration and a
full recording through KDE's picker have **not yet been confirmed on a second machine**, and other desktops fall back to the
KDE behaviour for monitor lists and may not work. The in-app player and its full-screen mode are the same code on both
desktops; they have been tried on niri first.

<details>
<summary><b>niri notes</b></summary>

- Screencasting goes through `xdg-desktop-portal-gnome`, which niri's `org.gnome.Mutter.ScreenCast` implementation needs.
  Make sure your `niri-portals.conf` selects it for ScreenCast.
- niri only offers screencast frames as DMA-BUFs, which Halvex imports with VA-API, so the GPU driving your compositor
  needs a working VA-API driver (check with `vainfo`). A compositor that hands out ordinary memory frames is handled too.
- Settings → Niri can install the generated keybinds and window rules for you. It writes `~/.config/niri/halvex.kdl`, adds one
  `include` line to `config.kdl`, saves a backup, checks the result with `niri validate`, and reverts if that fails. It asks first.
- niri cannot hide an overlay from a screencast without painting a black box, so Halvex puts its control panel only
  where a video cannot contain it, and draws nothing over a whole-monitor recording.
</details>

## Privacy

Halvex runs on your computer and talks to nothing on the internet on its own. The only two things that ever go out are things you start:

- **Check for updates** asks GitHub for the latest release of Halvex. Nothing about you is sent. It is a button; there
  is an automatic once-a-day option, off by default.
- **Problem report** is only a file on your disk. Your home folder, user name and Bluetooth addresses are replaced, and
  screen-share permission tokens are left out. Halvex never uploads it.

Deleting is cautious everywhere: the library moves files to the **trash** and never erases them, and the automatic clean-up
is off until you switch it on.

## Where things live

| What | Where |
| --- | --- |
| Settings | `~/.config/halvex/settings.toml` |
| Tags and favourites | `~/.config/halvex/library.json` |
| Recordings | `~/Videos/Recordings` (changeable) |
| Thumbnails and preview frames | `~/.cache/halvex/` |
| Problem reports | your Documents folder |
| Log | stderr or the journal; `HALVEX_LOG=debug halvex` for more |

While recording, the file is `<name>.partial.mkv`. When you stop, it is turned into the chosen container and checked with
`ffprobe`. After a crash the partial file stays, and the library offers to recover it.

## Troubleshooting

- **No share dialog**: run `HALVEX_LOG=debug halvex`. Check the portal for your desktop is installed (see Requirements) and,
  on niri, that `niri-portals.conf` routes ScreenCast to `xdg-desktop-portal-gnome`.
- **"no more input formats"**: VA-API is not usable on the compositor's GPU. Run `vainfo`.
- **The microphone is silent**: it is probably muted in the system sound settings, or the wrong device is chosen. Use
  Settings → Audio → *Test the microphone*. A Bluetooth headset's microphone puts the headset in its call mode (lower quality),
  and takes a few seconds to start.
- **A chosen audio device is missing**: recording refuses to start instead of silently saving a file without sound.
- **No control panel while recording a monitor**: on purpose, since it would be in the video. Record a region or a window, use a
  second monitor, the keys, or the tray icon, or turn on *Show them in the video* in Settings → Recording.
- **Hardware encoder fails**: Halvex falls back to software when the error names the encoder, and tells you. Pick one in
  Settings → Video to force it.
- **Low disk space**: recording stops cleanly and keeps what was written.
- **Something else**: Settings → About → *Save a problem report*, then read it and attach it to an issue.

## Known limitations

- Needs VA-API on the compositor GPU for the DMA-BUF import (niri).
- Lossless quality is x264 only (4:4:4).
- Above 60 fps, "Automatic" skips the VA-API encoders, because on the one AMD iGPU this was measured on, the VA compositor
  delivered only about 60 fps. NVENC or x264 are used instead, and both delivered a true 144 fps. Other GPUs may do better:
  choose a VA-API encoder by hand in Settings → Video and it is used at any rate.
- The region crop is fixed to the monitor size at the start.
- Multi-monitor capture and the second-monitor control panel are implemented and tested in code but have not been tried with
  two real monitors.
- The interface is in English only.

## Development

```sh
cargo test --workspace
cargo run -p halvex-core --example rec -- test 5 /tmp/out --tone       # the engine without the UI
cargo run -p halvex-core --example rec -- monitor 5 /tmp/out --system
```

`crates/core` is the engine (portal, PipeWire feed, GStreamer pipeline, encoders, editing with `ffmpeg`, storage, tidy-up rules,
config) and knows nothing about the interface. `crates/ui` is the [iced](https://iced.rs) interface: a main window plus
layer-shell overlays. Two small patched copies of third-party crates live in `vendor/` and are explained in
`vendor/PATCHES.md`. More detail is in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

Debug builds read a few `HALVEX_*` environment variables that make a screen reachable without clicking, for screenshots and
tests; they are listed in the architecture notes and are ignored by a release build.

## Contributing

Bug reports with a problem report attached are the most useful thing. For code: keep `cargo test --workspace` green, and add a
test for what you change. Halvex is small enough that a short issue describing what you want to change is a good way to start.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
