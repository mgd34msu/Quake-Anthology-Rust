#!/usr/bin/env bash
# Install Quake Anthology hicolor icons and desktop entry into the current user's XDG directories.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -n "${1:-}" ]]; then
    BIN_PATH="$1"
elif [[ -x "$REPO_ROOT/quake-anthology" ]]; then
    BIN_PATH="$REPO_ROOT/quake-anthology"
else
    BIN_PATH="$REPO_ROOT/target/release/quake-anthology"
fi
ICON_DEST="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
APP_DEST="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

mkdir -p "$ICON_DEST" "$APP_DEST"
cp -r "$REPO_ROOT/assets/icons/linux/hicolor/"* "$ICON_DEST/"

sed "s|^Exec=.*|Exec=$BIN_PATH|" \
    "$REPO_ROOT/assets/linux/quake-anthology.desktop" \
    > "$APP_DEST/quake-anthology.desktop"
chmod 644 "$APP_DEST/quake-anthology.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$ICON_DEST" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DEST" >/dev/null 2>&1 || true
fi

echo "Installed Quake Anthology icons -> $ICON_DEST"
echo "Installed desktop entry         -> $APP_DEST/quake-anthology.desktop (Exec=$BIN_PATH)"
