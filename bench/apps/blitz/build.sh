#!/usr/bin/env bash
# Build every baseline variant: build.sh [backend...]
set -uo pipefail
cd "$(dirname "$0")"
root="$(cd ../../.. && pwd)"
export CARGO_TARGET_DIR="$root/target/blitz-base"
mkdir -p "$root/target/bench-bin"
[ $# -gt 0 ] || set -- vello-cpu-softbuffer vello-cpu-pixels vello vello-gpu skia-softbuffer skia-pixels skia
for b in "$@"; do
  for js in "" js; do
    if cargo build -q --profile production --features "$b${js:+,$js}"; then
      cp "$CARGO_TARGET_DIR/production/blitz-base" "$root/target/bench-bin/blitz-$b${js:+-$js}"
      echo "ok $b $js"
    else
      echo "FAILED $b $js"
    fi
  done
done
