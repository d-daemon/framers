#!/bin/sh
set -eu

binary="${1:?Usage: package.sh BINARY OUTPUT_DIR VERSION [original|snow]}"
output_dir="${2:?Usage: package.sh BINARY OUTPUT_DIR VERSION [original|snow]}"
version="${3:?Usage: package.sh BINARY OUTPUT_DIR VERSION [original|snow]}"
variant="${4:-default}"
script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
case "$variant" in
    default)
        name="Framers"
        identifier="com.d-daemon.framers"
        icon="$script_dir/framers-snow.icns"
        ;;
    original)
        name="Framers"
        identifier="com.d-daemon.framers"
        icon="$script_dir/framers.icns"
        ;;
    snow)
        name="Framers Snow"
        identifier="com.d-daemon.framers.snow"
        icon="$script_dir/framers-snow.icns"
        ;;
    *)
        printf 'Unknown icon variant: %s\n' "$variant" >&2
        exit 1
        ;;
esac
app_dir="$output_dir/$name.app"

mkdir -p "$app_dir/Contents/MacOS" "$app_dir/Contents/Resources"
install -m 755 "$binary" "$app_dir/Contents/Resources/framers"
architecture="$(/usr/bin/lipo -archs "$binary")"
case "$architecture" in
    arm64|x86_64) ;;
    *) printf 'Expected a single macOS architecture, got: %s\n' "$architecture" >&2; exit 1 ;;
esac
/usr/bin/xcrun clang -fobjc-arc -framework Cocoa -mmacosx-version-min=10.15 \
    -arch "$architecture" "$script_dir/FramersLauncher.m" \
    -o "$app_dir/Contents/MacOS/framers-launcher"
install -m 755 "$script_dir/framers-launcher" "$app_dir/Contents/Resources/framers-launcher"
install -m 755 "$script_dir/framers-session" "$app_dir/Contents/Resources/framers-session"
install -m 644 "$icon" "$app_dir/Contents/Resources/framers.icns"
sed -e "s/@VERSION@/$version/g" \
    -e "s/@BUNDLE_IDENTIFIER@/$identifier/g" \
    -e "s/@BUNDLE_NAME@/$name/g" \
    "$script_dir/Info.plist" > "$app_dir/Contents/Info.plist"
