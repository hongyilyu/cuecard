#!/bin/sh
# Installs both programs and adds Cuecard to the app menu, with its icon.
set -eu
cd "$(dirname "$0")/.."

root=${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}
data=${XDG_DATA_HOME:-$HOME/.local/share}
cargo install --path crates/cli --locked --root "$root"
cargo install --path crates/gui --locked --root "$root"
install -Dm644 assets/icon.svg "$data/icons/hicolor/scalable/apps/cuecard.svg"
# Some desktops look for new icons only when this folder changes.
touch "$data/icons/hicolor"
mkdir -p "$data/applications"
# Exec has the full path, because the desktop may not look in cargo's folder.
cat >"$data/applications/cuecard.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Cuecard
Comment=Find a saved prompt and copy it
Exec="$root/bin/cuecard-gui"
Icon=cuecard
Categories=Utility;
StartupWMClass=cuecard
DESKTOP
echo "Installed Cuecard to $root/bin"
