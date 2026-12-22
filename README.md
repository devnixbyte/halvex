# Halvex

A native screen recorder for the [niri](https://github.com/YaLTeR/niri) Wayland compositor.
Rust, iced (GPU-drawn, no GTK or Qt), PipeWire, XDG Desktop Portal and GStreamer. No X11, no web UI.

* Record a monitor, all monitors, a window or a region.
* Microphone, system audio or both, with live level meters and A/V offset trim.
* H.264 / H.265 / AV1 / VP9 into MP4, MKV or WebM. Hardware encoders (VA-API, NVENC)
  are detected by actually encoding a few frames; software encoders are the fallback.
* Frame rates 24, 30, 60 and 144.
* Floating control panel (timer, pause, stop, mic mute, level) that is never in the video. niri cannot hide an overlay from a recording without painting a black box, so the panel is shown only where the video cannot contain it: outside the area of a region recording, or while recording a window. When recording a whole monitor nothing is drawn; use the keybinds or the tray icon.
* Countdown and region selector.
* Library with thumbnails, playback, rename, delete, open folder.
* Screenshot editor: `Mod+Shift+S` freezes the screen, you drag an area and mark it up (pen, arrow, rectangle,
  ellipse, highlight, text, mosaic, undo/redo), then copy it, save it, pin it above your windows, open it in a window of its
  own (the pencil button; markup stays editable), or copy the text or QR code inside it. Saved screenshots are kept on
  the Recordings page's Screenshots tab, where the pencil on each card reopens one in the editor window.
* Niri integration: generated keybinds and layer rules, optional one-click install into your config.

## Requirements

Arch / CachyOS packages (the installer lists what is missing, it never installs anything itself):

```
gstreamer gst-plugins-base gst-plugins-good
gst-plugins-bad gst-plugins-ugly gst-plugin-pipewire gst-plugin-va gst-libav
pipewire wireplumber xdg-desktop-portal xdg-desktop-portal-gnome ffmpeg
vulkan-icd-loader libxkbcommon   (the UI is drawn with wgpu on Vulkan or GL)
cargo pkgconf        (build only)
grim wl-clipboard    (screenshot editor: capture and copy)
tesseract tesseract-data-eng zbar   (optional: copy the text or QR code in a screenshot)
```

niri screencasting goes through `xdg-desktop-portal-gnome` (niri implements the
`org.gnome.Mutter.ScreenCast` interface it needs). Make sure your
`niri-portals.conf` selects it for ScreenCast.

niri only offers screencast frames as DMA-BUFs. Halvex imports them with VA-API
(`vapostproc`), so the GPU that drives your compositor needs a working VA-API driver
(Mesa on AMD/Intel). Check with `vainfo`.

## Install

User install, nothing system-wide:

```
packaging/install.sh      # checks dependencies, builds, installs to ~/.local
packaging/uninstall.sh    # removes it again; recordings and settings are left alone
```

Or build a package: `cd packaging && makepkg -si`.

Make sure `~/.local/bin` is in `PATH`, because niri keybinds run `halvex`.

## Use

```
halvex                 open the window
halvex toggle          start or stop a recording
halvex pause           pause or resume
halvex stop
halvex region          pick a region, then record it
halvex screenshot
halvex open | library | settings | quit
```

The commands talk to the running instance over D-Bus (gio actions), or start one if none runs.

### Niri integration

Settings → Niri shows the generated config and can install it for you. It writes
`~/.config/niri/halvex.kdl`, adds one `include` line to `config.kdl`, saves a backup as
`config.kdl.halvex-backup`, checks the result with `niri validate`, and reverts if it fails.
It asks for confirmation first. What the snippet contains:

* binds: `Mod+Alt+R` toggle, `Mod+Alt+P` pause, `Mod+Alt+O` open, `Mod+Alt+A` region,
  `Mod+Shift+S` screenshot (changeable in Settings → Shortcuts). niri's stock config already uses
  `Super+Alt+S` for the Orca screen reader, which is why Halvex avoids it; check any other clashes in your config.
* a window rule giving the Halvex window a sensible default width.
* a layer rule that blacks out the control panel in recordings, as a safety net. The panel is
  placed so that it should never be in the video in the first place.

## Where things live

| What | Where |
| --- | --- |
| Settings | `~/.config/halvex/settings.toml` |
| Recordings | `~/Videos/Recordings` (changeable) |
| Thumbnails | `~/.cache/halvex/thumbnails` |
| Log | stderr; `HALVEX_LOG=debug halvex` |

While recording, the file is `<name>.partial.mkv`. When you stop, it is remuxed to the chosen
container and verified with ffprobe. A crash leaves the partial file; the Library lists unfinished recordings and offers to recover them.

## Troubleshooting

* **No share dialog / "Element failed to change its state"**: run `HALVEX_LOG=debug halvex`.
  Check `xdg-desktop-portal-gnome` is installed and `niri-portals.conf` routes ScreenCast to it.
* **"no more input formats"**: VA-API is not usable on the compositor GPU. Run `vainfo`.
* **Microphone is silent warning**: the device is muted or the wrong one. Settings → Audio.
  A Bluetooth headset microphone forces the headset into its call profile (lower audio quality).
* **A named audio device is missing**: recording is refused with a message instead of silently
  producing a file without sound. Pick another device or the default.
* **No panel while recording a monitor**: intentional, see above. Record a region or window to get it, or use the keybinds and tray.
* **Hardware encoder fails**: Halvex falls back to software automatically when the error names
  the encoder, and tells you. Choose a specific encoder in Settings → Video to force one.
* **Low disk space**: recording stops cleanly when free space runs low, keeping what was written.

## Known limitations

* Needs VA-API on the compositor GPU for the DMA-BUF import.
* Lossless quality is x264 only (4:4:4).
* Above 60 fps the VA-API encoders are skipped, because on the tested AMD iGPU the VA compositor delivered only about 60 fps (144 stalled). NVENC or x264 are used instead, and both delivered a true 144 fps.
* Region crop is fixed to the monitor size at the start.
* Multi-monitor capture is implemented and unit-tested but has not been tried on real hardware
  with two monitors.

## Development

```
cargo test --workspace
cargo run -p halvex-core --example rec -- test 5 /tmp/out --tone     # engine without the UI
cargo run -p halvex-core --example rec -- monitor 5 /tmp/out --system
```

Layout: `crates/core` is the engine (portal, PipeWire feed, GStreamer pipeline, encoders,
supervisor, storage, niri IPC, config) and knows nothing about the UI. `crates/ui` is the iced UI (main window plus layer-shell overlays; `vendor/layershellev` is a small patch, see `vendor/PATCHES.md`).
See `docs/ARCHITECTURE.md`.
