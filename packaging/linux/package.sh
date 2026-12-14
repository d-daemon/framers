#!/bin/sh
set -eu

binary="${1:?Usage: package.sh BINARY OUTPUT_DIR VERSION}"
output_dir="${2:?Usage: package.sh BINARY OUTPUT_DIR VERSION}"
version="${3:?Usage: package.sh BINARY OUTPUT_DIR VERSION}"
script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

install -m 755 "$binary" "$stage/framers"
install -m 644 "$script_dir/framers.desktop" "$stage/framers.desktop"
install -m 644 "$script_dir/framers.png" "$stage/framers.png"
install -m 755 "$script_dir/install.sh" "$stage/install.sh"
mkdir -p "$output_dir"
tar -czf "$output_dir/framers-v$version-x86_64-unknown-linux-gnu-desktop.tar.gz" -C "$stage" .
