#!/usr/bin/env bash
# Install Shirusu for the current user: binary, app-menu entry and icon.
#   ./install.sh               build and install
#   ./install.sh --set-default also make Shirusu the default for every text type it lists
set -euo pipefail
cd "$(dirname "$0")"

# Always here, whatever cargo's own settings say.
cargo build --release --target-dir target
install -Dm755 target/release/shirusu "$HOME/.local/bin/shirusu"
install -Dm644 packaging/shirusu.desktop "$HOME/.local/share/applications/shirusu.desktop"
install -Dm644 packaging/shirusu.svg "$HOME/.local/share/icons/hicolor/scalable/apps/shirusu.svg"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "Installed to ~/.local/bin/shirusu"

if [[ "${1:-}" == "--set-default" ]]; then
    types=$(grep '^MimeType=' packaging/shirusu.desktop | cut -d= -f2 | tr ';' ' ')
    for t in $types; do xdg-mime default shirusu.desktop "$t"; done
    echo "Shirusu is now the default for: $types"
fi
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Note: ~/.local/bin is not on your PATH." ;; esac
