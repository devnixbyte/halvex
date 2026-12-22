#!/usr/bin/env bash
# Installs Halvex for the current user (no root, nothing system-wide).
# Missing packages are listed, never installed: run the printed pacman command yourself.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
prefix="${PREFIX:-$HOME/.local}"

echo "Halvex user install to $prefix"

missing=()
need_pkg() { pacman -Qq "$1" >/dev/null 2>&1 || missing+=("$1"); }
for p in vulkan-icd-loader libxkbcommon gstreamer gst-plugins-base gst-plugins-good \
         gst-plugins-bad gst-plugins-ugly gst-plugin-pipewire gst-plugin-va gst-libav \
         pipewire wireplumber xdg-desktop-portal ffmpeg cargo pkgconf; do
  need_pkg "$p"
done
if [ "${XDG_CURRENT_DESKTOP#*KDE}" != "$XDG_CURRENT_DESKTOP" ] && [ -z "$NIRI_SOCKET" ]; then
  # KDE Plasma: screenshots come from spectacle, the monitor list from kscreen-doctor.
  if ! pacman -Qq xdg-desktop-portal-kde >/dev/null 2>&1; then
    echo "note: xdg-desktop-portal-kde provides screen sharing and global keys on KDE."
  fi
  for t in spectacle kscreen-doctor wl-copy; do
    command -v "$t" >/dev/null || echo "note: '$t' is not installed; on KDE Halvex needs spectacle, libkscreen and wl-clipboard."
  done
else
  if ! pacman -Qq xdg-desktop-portal-gnome >/dev/null 2>&1; then
    echo "note: xdg-desktop-portal-gnome is the portal backend niri documents for screencasting."
  fi
  for t in grim wl-copy; do
    command -v "$t" >/dev/null || echo "note: '$t' is not installed; the screenshot editor needs grim and wl-clipboard."
  done
fi
for t in tesseract zbarimg; do
  command -v "$t" >/dev/null || echo "note: '$t' is not installed; copying text or QR codes from a screenshot needs tesseract and zbar."
done
if (( ${#missing[@]} )); then
  echo
  echo "Missing packages: ${missing[*]}"
  echo "Install them with:  sudo pacman -S --needed ${missing[*]}"
  exit 1
fi

echo "Checking GStreamer plugins..."
for e in pipewiresrc vapostproc x264enc opusenc avenc_aac matroskamux appsrc compositor; do
  gst-inspect-1.0 --exists "$e" || { echo "missing GStreamer element: $e"; exit 1; }
done

cd "$root"
cargo build --release
install -Dm755 target/release/halvex "$prefix/bin/halvex"
install -Dm644 data/dev.halvex.Halvex.desktop "$prefix/share/applications/dev.halvex.Halvex.desktop"
install -Dm644 data/dev.halvex.Halvex.svg "$prefix/share/icons/hicolor/scalable/apps/dev.halvex.Halvex.svg"
command -v update-desktop-database >/dev/null && update-desktop-database "$prefix/share/applications" || true

echo
echo "Installed. Make sure $prefix/bin is in PATH (niri keybinds run 'halvex')."
echo "Open Halvex > Settings > Niri to install window rules and keybinds."
