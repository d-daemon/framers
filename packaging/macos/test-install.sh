#!/bin/sh
set -eu

script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
test_root="$(mktemp -d)"
trap 'rm -rf "$test_root"' 0
trap 'exit 1' HUP INT TERM
bundle="$test_root/release bundle"
HOME="$test_root/user home"
export HOME
source_app="$bundle/Framers.app"
destination="$HOME/.local/share/framers/Framers.app"
mkdir -p "$source_app/Contents/Resources" "$HOME"
cp "$script_dir/install.sh" "$bundle/install.sh"
printf 'plist\n' > "$source_app/Contents/Info.plist"
printf 'first release\n' > "$source_app/Contents/Resources/framers"
sh "$bundle/install.sh"
test "$(cat "$destination/Contents/Resources/framers")" = 'first release'

printf 'settings\n' > "$HOME/.local/share/framers/config.toml"
printf 'updated release\n' > "$source_app/Contents/Resources/framers"
sh "$bundle/install.sh"
test "$(cat "$destination/Contents/Resources/framers")" = 'updated release'
test "$(cat "$HOME/.local/share/framers/config.toml")" = 'settings'

rm "$source_app/Contents/Info.plist"
if sh "$bundle/install.sh" 2>"$test_root/error"; then
    printf 'Installer accepted an incomplete app.\n' >&2
    exit 1
fi
grep -q 'Cannot find a complete Framers.app' "$test_root/error"
test "$(cat "$destination/Contents/Resources/framers")" = 'updated release'
