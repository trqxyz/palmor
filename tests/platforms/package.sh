#!/usr/bin/env bash
# Make a new app on macOS or Windows, package it, unpack it, start it and take a picture.
set -e
cd "$(dirname "$0")/../.."
root=$PWD
out=$root/tests/out/package
work=$root/target/package-test
mkdir -p "$out" "$work"
cd "$work"
"$root/target/debug/palmor" new notes --engine "$root"
cd notes
CARGO_TARGET_DIR=$root/target "$root/target/debug/palmor" build
ls -l dist
mkdir unpacked
cd unpacked
case "$(uname)" in
Darwin)
    unzip -q ../dist/*.zip
    plutil -lint Notes.app/Contents/Info.plist
    open Notes.app
    sleep 6
    screencapture -x "$out/app.png"
    pgrep -x notes
    ;;
*)
    powershell -Command "Expand-Archive ../dist/*.zip ."
    ./Notes.exe &
    sleep 6
    (cd "$root" && powershell -ExecutionPolicy Bypass -File tests/platforms/shot.ps1 tests/out/package/app.png)
    kill -0 $!
    ;;
esac
cp ../dist/*.zip "$out"
