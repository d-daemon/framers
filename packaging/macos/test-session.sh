#!/bin/sh
set -eu

script_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' 0
trap 'exit 1' HUP INT TERM

mkdir "$tmp/active"
sh "$script_dir/framers-session" "$tmp/active" sh -c \
    'printf "%s" "$1" > "$2"; sleep 2' sh 'argument with spaces' "$tmp/argument" &
session=$!
attempts=0
while [ ! -f "$tmp/active/pid" ]; do
    if [ "$attempts" -ge 20 ]; then
        printf '%s\n' "Session did not start." >&2
        exit 1
    fi
    sleep 0.1
    attempts=$((attempts + 1))
done
kill -0 "$session"
test ! -f "$tmp/active/finished"
wait "$session"
test -f "$tmp/active/finished"
test "$(cat "$tmp/argument")" = 'argument with spaces'

mkdir "$tmp/failed"
if sh "$script_dir/framers-session" "$tmp/failed" /usr/bin/false; then
    printf '%s\n' "A failing session unexpectedly succeeded." >&2
    exit 1
fi
test -f "$tmp/failed/finished"
