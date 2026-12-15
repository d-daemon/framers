#!/bin/sh
set -eu

script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
source_binary="${1:-$script_dir/framers}"
install_dir="$HOME/.local/share/framers"
destination="$install_dir/framers"

if [ "$#" -gt 1 ]; then
    printf 'Usage: %s [BINARY]\n' "$0" >&2
    exit 1
fi
if [ ! -f "$source_binary" ] || [ ! -r "$source_binary" ]; then
    printf 'Cannot read Framers executable: %s\n' "$source_binary" >&2
    exit 1
fi
if [ -d "$destination" ]; then
    printf 'Cannot install Framers: destination is a directory: %s\n' "$destination" >&2
    exit 1
fi

mkdir -p "$install_dir"
temporary_binary="$(mktemp "$install_dir/.framers.XXXXXX")"
trap 'rm -f "$temporary_binary"' 0
trap 'exit 1' HUP INT TERM
install -m 755 "$source_binary" "$temporary_binary"
mv -f "$temporary_binary" "$destination"

printf 'Installed Framers at %s\n' "$destination"
