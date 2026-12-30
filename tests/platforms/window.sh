#!/usr/bin/env bash
# Open an app on macOS or Windows, click its button and take pictures into tests/out/platforms.
set -e
cd "$(dirname "$0")/../.."
out=tests/out/platforms
mkdir -p "$out"
case "$(uname)" in
Darwin)
    shot() { screencapture -x "$out/$1.png"; }
    ;;
*)
    shot() { powershell -ExecutionPolicy Bypass -File tests/platforms/shot.ps1 "$out/$1.png"; }
    ;;
esac
for app in counter-js counter-rust issues; do
    PALMOR_CHECK="$out/$app-page.png" "target/debug/$app" > "$out/$app.txt" 2>&1 || true
    "target/debug/$app" >> "$out/$app.txt" 2>&1 &
    pid=$!
    sleep 6
    shot "$app"
    if kill -0 $pid; then echo "$app runs"; else echo "$app has ended"; failed=1; fi
    kill $pid || true
    wait $pid || true
    cat "$out/$app.txt"
done
exit ${failed:-0}
