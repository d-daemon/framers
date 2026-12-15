#!/bin/sh
set -eu

script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
source_app="$script_dir/Framers.app"
install_dir="${HOME:?}/.local/share/framers"
destination="$install_dir/Framers.app"

if [ ! -f "$source_app/Contents/Info.plist" ] || [ ! -f "$source_app/Contents/Resources/framers" ]; then
    printf 'Cannot find a complete Framers.app next to the installer: %s\n' "$source_app" >&2
    exit 1
fi
if [ -e "$destination" ] && [ ! -d "$destination" ]; then
    printf 'Cannot install Framers: destination is not a directory: %s\n' "$destination" >&2
    exit 1
fi

mkdir -p "$install_dir"
stage="$(mktemp -d "$install_dir/.framers-install.XXXXXXXX")"
trap 'rm -rf "$stage"' 0
trap 'exit 1' HUP INT TERM
/usr/bin/ditto "$source_app" "$stage/Framers.app"

if [ -e "$destination" ]; then
    backup="$install_dir/.Framers.app.backup.$(basename "$stage")"
    if [ -e "$backup" ] || [ -L "$backup" ]; then
        printf 'Cannot install Framers: backup already exists: %s\n' "$backup" >&2
        exit 1
    fi
    mv "$destination" "$backup"
    if ! mv "$stage/Framers.app" "$destination"; then
        printf 'Installation failed; previous app is at %s\n' "$backup" >&2
        exit 1
    fi
    rm -rf "$backup"
else
    mv "$stage/Framers.app" "$destination"
fi

printf 'Installed Framers at %s\n' "$destination"
