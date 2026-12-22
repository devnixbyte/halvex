#!/usr/bin/env bash
# Removes what install.sh installed. Your recordings are never touched.
set -euo pipefail
prefix="${PREFIX:-$HOME/.local}"
rm -fv "$prefix/bin/halvex" \
       "$prefix/share/applications/dev.halvex.Halvex.desktop" \
       "$prefix/share/icons/hicolor/scalable/apps/dev.halvex.Halvex.svg" \
       "$HOME/.config/autostart/dev.halvex.Halvex.desktop"
echo
echo "Left in place (delete by hand if you want them gone):"
echo "  ~/.config/halvex/            settings"
echo "  ~/.cache/halvex/             thumbnails"
echo "  ~/.config/niri/halvex.kdl    and its include line in ~/.config/niri/config.kdl"
echo "  (a backup of your original config is ~/.config/niri/config.kdl.halvex-backup)"
