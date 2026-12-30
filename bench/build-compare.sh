#!/usr/bin/env bash
# Release builds of everything in the comparison. A framework that does not build is reported
# and left out. For Flutter set FLUTTER to its command, or unpack the SDK to .cache/flutter.
set -uo pipefail
cd "$(dirname "$0")/.."
target=$PWD/target
json=aaf127c04cb31c406e5b04a63f1ae89369fccde6d8fa7cdda1ed4f32dfc5de63
flutter=${FLUTTER:-$PWD/.cache/flutter/bin/flutter}
mkdir -p "$target/bench-bin" "$target/bench-lang"

step() {
  local name=$1; shift
  if "$@" >"$target/build-$name.log" 2>&1; then echo "ok      $name"; else echo "FAILED  $name: see target/build-$name.log"; fi
}
palmor() { cargo build --release -p compare && cp "$target"/release/compare-{js,rust,lang} "$target/bench-bin/"; }
rust_app() { (cd "bench/apps/$1" && CARGO_TARGET_DIR=$target/compare-$1 cargo build --release); }
qt() { cmake -S bench/apps/qt -B "$target/compare-qt" -DCMAKE_BUILD_TYPE=Release && cmake --build "$target/compare-qt" -j; }
# shellcheck disable=SC2046
gtk() { gcc -O2 bench/apps/gtk/main.c -o "$target/bench-bin/compare-gtk" $(pkg-config --cflags --libs gtk4) -lm; }
electron() { (cd bench/apps/electron && npm ci && { [ -d node_modules/electron/dist ] || node node_modules/electron/install.js; }); }
flutter_app() { (cd bench/apps/flutter && "$flutter" --suppress-analytics build linux --release); }
cpp() {
  [ -f "$target/bench-lang/json.hpp" ] || curl -sSfL -o "$target/bench-lang/json.hpp" \
    https://github.com/nlohmann/json/releases/download/v3.12.0/json.hpp
  echo "$json  $target/bench-lang/json.hpp" | sha256sum -c &&
    g++ -O3 -std=c++20 -I"$target/bench-lang" bench/lang/tasks.cpp -o "$target/bench-lang/tasks-cpp"
}
go_lang() { (cd bench/lang/go && go build -o "$target/bench-lang/tasks-go" .); }
rust_lang() { cargo build --release -p tasks && cp "$target/release/tasks" "$target/bench-lang/tasks-rust"; }

[ $# -gt 0 ] || set -- probe palmor blitz tauri slint egui qt gtk electron flutter cpp go rust
for name in "$@"; do
  case $name in
    probe) step probe cargo build --release -p wlprobe ;;
    palmor) step palmor palmor ;;
    blitz) step blitz bench/apps/blitz/build.sh vello-cpu-softbuffer,js ;;
    tauri | slint | egui) step "$name" rust_app "$name" ;;
    flutter) step flutter flutter_app ;;
    go) step go go_lang ;;
    rust) step rust rust_lang ;;
    *) step "$name" "$name" ;;
  esac
done
