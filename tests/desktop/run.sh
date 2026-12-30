#!/bin/sh
# Test dialogs and notifications against a pretend desktop on a private bus.
# Needs dbus-run-session and Python with dbus and gi.
set -e
cd "$(dirname "$0")/../.."
if [ "$1" != inside ]; then
    PALMOR_TEST_DESKTOP=$(mktemp -d)
    export PALMOR_TEST_DESKTOP
    trap 'rm -r "$PALMOR_TEST_DESKTOP"' EXIT
    printf hello > "$PALMOR_TEST_DESKTOP/a ф.txt"
    printf secret > "$PALMOR_TEST_DESKTOP/b ф.txt"
    dbus-run-session -- "$0" inside
    exit
fi
python3 tests/desktop/desktop.py "$PALMOR_TEST_DESKTOP" &
desktop=$!
trap 'kill $desktop' EXIT
sleep 0.5
cargo test -p palmor --features testing --test desktop
