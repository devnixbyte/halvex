# Halvex architecture

## Environment this was built and tested on (2026-12-21)

* CachyOS, niri 26.04, PipeWire 1.6 + WirePlumber, GStreamer 1.28, FFmpeg 9.1.
* Portal backend: `xdg-desktop-portal-gnome` (routed by `niri-portals.conf`). niri implements
  `org.gnome.Mutter.ScreenCast`. `xdg-desktop-portal-wlr` is neither installed nor needed.
* GPUs: AMD iGPU drives the panel (VA-API encode), NVIDIA RTX 3060 (NVENC).
* Only one monitor was connected, so multi-monitor is implemented but not exercised on real hardware.

## Crates

```
crates/core   halvex-core   engine, no UI
  config/     Settings (serde TOML, validated, atomic save, broken file moved to .invalid)
  audio/      device enumeration (gst::DeviceMonitor), resolution of named devices, cameras
  capture/    portal.rs    ashpd ScreenCast session on a tokio runtime, restore tokens
              pipewire.rs  Feed: one persistent PipeWire connection per stream
  encoder/    table of encoders, probing by encoding real frames, quality -> rate control
  recording/  manager.rs   prepare() (portal + device checks) then Prepared::record()
              pipeline.rs  builds the GStreamer pipeline description
              session.rs   Recorder (start/pause/resume/stop) and the Supervisor health loop
              pause.rs     timestamp surgery for pause/resume
              recovery.rs  remux to final container, verify, find leftover partial files
  storage/    scan, ffprobe metadata, thumbnails, rename, free space
  niri/       IPC (outputs, windows, pick window, window screenshot), config snippet/installer
crates/ui     halvex      iced UI (binary `halvex`)
  app.rs      root component and the phase state machine
  ui/         dashboard, recording_controls (layer-shell panel), countdown, region_selector,
              library, player, settings, CSS
  shortcuts/  CLI -> D-Bus action forwarding
  tray.rs, notifications/, screenshot.rs
```

The UI only talks to `halvex-core` through `prepare`, `Recorder` and `Event`. The engine can be
run alone with `crates/core/examples/rec.rs`, which is how most of it was tested.

## Capture pipeline

```
portal ScreenCast --fd,node--> Feed:  pipewiresrc ! vapostproc ! caps(DMABuf NV12|XR24) ! appsink
                                         keeps last sample, pushes into the recording pipeline
recording pipeline:
  appsrc -- vapostproc(scale, letterbox) --+
  appsrc (camera, optional) ---------------+--> vacompositor|compositor (force-live, constant fps)
                                                  ! vgate ! convert ! encoder ! queue --+
  pipewiresrc(mic) ---+                                                                 +--> matroskamux ! filesink
  pipewiresrc(system) +--> audiomixer ! agate ! convert ! aac|opus ! queue --------------+
```

Findings that shaped this:

* **niri offers DMA-BUF only.** Plain `video/x-raw` negotiation fails ("no more input formats").
  `vapostproc` imports DMA-BUFs; GL upload fails on this system. This is why VA-API on the
  compositor GPU is a requirement.
* **A cast stream can be connected once.** A second connection errors and niri reuses the first
  client's buffers. The `Feed` therefore stays connected for the whole portal session and
  the recording pipeline attaches to it through an `appsrc`.
* **`pipewiresrc` keepalive does not work with DMA-BUF**, so a static screen would produce no
  frames. A constant frame rate comes from the compositor element (`force-live`), and the Feed
  re-sends the last sample when a pipeline attaches.
* **Audio uses `pipewiresrc` with `target-object`.** Pinning also needs `node.dont-fallback`,
  otherwise a missing device silently records silence. An empty device name means "follow the
  default" and is not pinned. System audio sets `stream.capture.sink=true`.
* **Frame rate** is `Settings::effective_fps`: the chosen rate, or with `fps_auto` ("Match screen") the refresh rate of
  the recorded monitor (the fastest when no single one), read from `desktop::outputs()`. `frame_rate_options` lists the
  rates a screen can show. Containers are `config::Container::ALL`; WebM takes VP9/AV1, MOV and TS take H.264/H.265, and
  MP4, MOV and TS get AAC audio while MKV and WebM get Opus.
* **Output is written to `<name>.partial.mkv`** and remuxed with `ffmpeg -c copy` to
  `<name>.writing.<ext>`, verified with ffprobe, then renamed atomically. A crash leaves a
  playable partial file, which the Library offers to recover.

## Timing

* The gates (`vgate`, `agate`) drop leading black frames until every source delivers and drop audio
  before the first video frame. The recording clock starts at the first captured frame.
* Pause is implemented in the gates: timestamps after a pause are shifted back by the paused
  duration, so the file has no gap.
* `audio_offset_ms` shifts audio timestamps (positive = earlier). Measured with a flash/beep source
  on this machine before the setting existed: audio 75 ms late, constant across 10 events.

## Supervisor

A thread watches the bus plus a once-a-second health check:

* audio stall (3 s), silent microphone (4 s) warning, free-space check (stops when free space is below
  300 MB plus the partial size), feed failure, capture session closed, frame-count shortfall warning.
* A non-fatal error sends EOS and drains for up to 6 s, so what was recorded is kept. Errors from the
  muxer or file stop at once.
* If the hardware encoder fails and the error names it, the recording restarts once with the software
  encoder and the user is told.

## niri integration

* `niri/integration.rs` writes `~/.config/niri/halvex.kdl` (a layer rule that blocks Halvex's panel from screen recordings,
  a window rule for the app's size, and the keybinds) and includes it from `config.kdl`. The config is backed up first,
  checked with `niri validate`, and restored if niri rejects it.
* A keybind starts Halvex by its plain name when it is installed for the system. When it is only under `~/.local/bin`
  (which niri's `PATH` often lacks), the bind uses `spawn-sh` with `$HOME`, so the file never holds a user name or an
  absolute path to a home folder.

## The screenshot editor's markup

* `snip/shape.rs` holds every kind of markup (`Kind`), the tools and their groups, and turns a shape into drawing
  instructions (`Prim`: lines, fills, polygons, discs, text, mosaic, blur). The on-screen canvas and the saved picture both
  draw from the same instructions, so they agree. A shape also knows its bounds and whether a point is on it (for the Move
  tool).
* Undo and redo keep whole earlier lists of shapes, so moving, copying and deleting undo like drawing does.
* The smooth blur is done when the picture is saved (a Gaussian); on screen a fine mosaic stands in for it, which hides
  at least as much. Text is centred by the measured height of a capital, not by the font size.
* `HALVEX_SNIP_DEMO=2` adds one of each kind, `HALVEX_SNIP_TOOL=<tool>` and `HALVEX_SNIP_OPEN` choose a tool and open its group.

## Library, editing and tidying

* `media.rs` plans and runs the `ffmpeg` jobs (trim, GIF, compress, convert) with progress and cancel; output goes to
  `Name (suffix).ext` through a `.writing.` file that is renamed when done, and never over an existing file.
* `tidy.rs` keeps tags and favourites in `~/.config/halvex/library.json` (by file name) and decides what a clean-up
  *would* remove. The caller moves those files to the trash; nothing is ever deleted for good.
* `report.rs` writes the problem report with the home folder, user name and device addresses replaced.
* `update.rs` asks GitHub for the latest release through `curl`; `HALVEX_UPDATE_URL` replaces the address (tests).
* Debug hooks: `HALVEX_LIB_ACTION=cut|gif|compress|convert` (with `HALVEX_OPEN`), `HALVEX_CLEANUP=review|confirm`,
  `HALVEX_ABOUT=update|report|export:<file>|import:<file>`.

## Desktops

`halvex_core::desktop` decides once from the environment: `Niri` (`NIRI_SOCKET`), `Kde` (`XDG_CURRENT_DESKTOP`,
`XDG_SESSION_DESKTOP` or `DESKTOP_SESSION` naming KDE or Plasma) or `Other`. It gives the monitor list
(niri IPC, or `kscreen-doctor -j` for KDE, where sizes are divided by the scale and rotated monitors swap sides).

* Screenshots: niri and others use `grim` per monitor. KWin has no per-monitor capture protocol, so on KDE
  `spectacle --background --fullscreen` takes the whole desktop and `workspace_crops` cuts each monitor out of it by
  position (one scale across monitors is assumed).
* Window screenshots: niri's own pick-and-capture; KDE takes the active window with `spectacle`.
* Keys: niri gets keybinds in `halvex.kdl`. On KDE `keys.rs` registers the actions with the GlobalShortcuts portal
  (after `register_host_app`, so the portal knows the application id) and turns each press into the matching command.
* The screen feed asks for GPU buffers (DMA-BUF) first and, if that cannot be negotiated, takes ordinary frames
  (`Feed::open`). niri only offers DMA-BUF; a compositor that offers only shared memory needs the second form.

## Niri integration

* Layer-shell surfaces: `halvex-panel`, `halvex-indicator`, `halvex-countdown`, `halvex-selection`.
* Keybinds call `halvex <command>`; the running instance exports gio actions over D-Bus.
  (The GlobalShortcuts portal is advertised by the GNOME backend but depends on GNOME Shell.)
* `block-out-from "screencast"` hides the panel from recordings by painting a black box.
* IPC via `$NIRI_SOCKET`: outputs, windows, window picking, window screenshots.

* A layer surface cannot be made invisible to a screencast; niri can only paint it black. So the controller panel is
  placed only where a video cannot contain it (`recording_controls::placement`): outside a region recording's crop, or
  over a window recording; a whole-monitor recording shows no panel. Notifications are not sent at start, for the same reason.

## Interface and themes

* `palette.rs`: twenty-six palettes (plus "follow the system"), among them Everforest, Catppuccin, Tokyo Night, Gruvbox, Nord, Dracula, Rosé Pine, Solarized, One Dark, Monokai, Ayu and GitHub, are turned into design tokens, with the user's accent,
  background, contrast, border, radius and density adjustments applied and readability limits enforced
  (secondary text 4.5:1 and muted text 3:1 on cards). `style.rs` turns the tokens into one `Look` that every widget style reads, so
  theme changes apply at once to every window.
* `icons.rs` + `assets/icons`: a Lucide-style SVG icon set, recoloured per use.
* `views/` (`dashboard`, `library`, `settings`, `appearance`, `overlay`, `widgets`): one main window with a sidebar
  that collapses when narrow. Settings are pages inside it. The countdown, control panel and region selector are
  layer-shell surfaces opened by `iced_layershell`; the main window is closed (not hidden) while recording.
* `cli.rs`: a second `halvex toggle|stop|pause|region|...` forwards its command to the running instance over
  `$XDG_RUNTIME_DIR/halvex/ctl.sock` (or `$HALVEX_RUNTIME_DIR/ctl.sock`, for a second copy that must not talk to the first). `status.rs` publishes `status.json` for bar widgets.
* Screenshot editor (`snip/`): `halvex screenshot` (Mod+Shift+S) grabs every monitor with `grim`, then opens one
  overlay-layer surface per monitor showing the frozen picture. `snip/view.rs` is the canvas (selection, markup,
  toolbar), `snip/shape.rs` the shapes and their geometry, `snip/render.rs` bakes the markup into the pixels with
  `tiny-skia` and `ab_glyph` (the on-screen preview draws the same primitives and glyph outlines, so it matches the
  file), and `snip/pin.rs` keeps a capture on screen as a top-layer surface. The "edit in a window" button turns the
  session into one picture (`Snip::detached`: the crop, with every shape shifted by the crop origin) shown in an
  ordinary xdg window (`Snip::WINDOW`); the library's pencil loads a saved file into the same editor. Copy goes
  through `wl-copy`, text through
  `tesseract` and QR codes through `zbarimg`; the packages are optional and a missing one is reported when used.
  Screenshots are saved to `Pictures/Screenshots` and listed on the Recordings page's Screenshots tab. With the
  source set to Window, the screenshot key still asks niri to capture one window you click.
  While recording, the editor refuses to open (it would be in the video).
* Playback opens the file in the default player (`xdg-open`); there is no built-in player.
* Debug builds only: `HALVEX_OPEN`, `HALVEX_SETTINGS_PAGE`, `HALVEX_VIEW`, `HALVEX_FORCE_PANEL`, `HALVEX_TEST_REGION`, `HALVEX_TEST_CONFIRM`, `HALVEX_PAGE`, `HALVEX_TAB`,
  and for the editor `HALVEX_TEST_IMAGE` (use a PNG instead of the screen), `HALVEX_SNIP_SELECT`, `HALVEX_SNIP_DEMO`,
  `HALVEX_SNIP_TOOL=<tool>` with `HALVEX_SNIP_OPEN` to choose a tool and open its group, `HALVEX_SNIP_ACTION` (`copy`, `save`, `pin`, `edit`, `text`, `qr`), `HALVEX_SNIP_WAIT`, `HALVEX_SNIP_SHOT` for screenshots, `HALVEX_EDIT_FILE` to open a picture in the editor window, `HALVEX_TRAY_STATE` to show a tray state, `HALVEX_SNIP_BAR=x,y` to place the screenshot toolbar, `HALVEX_WINDOW_OP=minimize|maximize` to do a window action after 3 s, `HALVEX_NO_KEYS` to keep a test copy from registering KDE shortcuts, `HALVEX_AUDIO_TEST=mic|system` with `HALVEX_AUDIO_TONE=<hertz>` to start the audio test on a synthetic tone.
* Audio sources that fail mid-recording (for example a Bluetooth headset switching mode) are restarted up to 8 times.
