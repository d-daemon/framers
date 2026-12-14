#!/bin/sh
set -eu

bundle_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
bin_dir="$HOME/.local/bin"
icon_dir="$data_dir/icons/hicolor/256x256/apps"

install -d "$bin_dir" "$data_dir/applications" "$icon_dir"
install -m 755 "$bundle_dir/framers" "$bin_dir/framers"
install -m 644 "$bundle_dir/framers.png" "$icon_dir/framers.png"
cat > "$data_dir/applications/framers.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Framers
Comment=Interactive shell in a terminal frame
Exec="$bin_dir/framers"
Icon=$icon_dir/framers.png
Terminal=true
Categories=System;TerminalEmulator;
EOF

printf 'Installed Framers. Launch it from your applications menu or run: %s/framers\n' "$bin_dir"
