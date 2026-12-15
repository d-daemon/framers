#!/bin/sh
set -eu

script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
test_root="$(mktemp -d)"
bundle="$test_root/release bundle"
HOME="$test_root/user home"
export HOME
destination="$HOME/.local/share/framers/framers"
trap 'rm -f "$bundle/framers" "$bundle/install.sh" "$destination" "$test_root/error"; rmdir "$HOME/.local/share/framers" "$HOME/.local/shares" "$HOME/.config" "$HOME" "$bundle" "$test_root" 2>/dev/null || :' 0
trap 'exit 1' HUP INT TERM

mkdir -p "$bundle" "$HOME"
cp "$script_dir/install.sh" "$bundle/install.sh"
printf 'first release\n' > "$bundle/framers"
sh "$bundle/install.sh"
test "$(cat "$destination")" = 'first release'
test -x "$destination"

printf 'updated release\n' > "$bundle/framers"
sh "$bundle/install.sh"
test "$(cat "$destination")" = 'updated release'

rm "$bundle/framers"
if sh "$bundle/install.sh" 2>"$test_root/error"; then
    printf 'Installer accepted a missing executable.\n' >&2
    exit 1
fi
grep -q 'Cannot read Framers executable:' "$test_root/error"
test "$(cat "$destination")" = 'updated release'

printf 'explicit binary\n' > "$bundle/framers"
sh "$bundle/install.sh" "$bundle/framers"
test "$(cat "$destination")" = 'explicit binary'

rm "$destination"
mkdir "$destination"
if sh "$bundle/install.sh" 2>"$test_root/error"; then
    printf 'Installer accepted a directory as its destination.\n' >&2
    exit 1
fi
grep -q 'destination is a directory:' "$test_root/error"
rmdir "$destination"
