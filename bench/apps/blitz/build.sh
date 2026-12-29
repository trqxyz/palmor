#!/usr/bin/env bash
# Build the baseline variants: build.sh [backend[,js]...]
# JS adds the same amount to every backend, so it is only built for two of them.
set -uo pipefail
cd "$(dirname "$0")"
root="$(cd ../../.. && pwd)"
export CARGO_TARGET_DIR="$root/target/blitz-base"
mkdir -p "$root/target/bench-bin"
[ $# -gt 0 ] || set -- vello-cpu-softbuffer vello-cpu-softbuffer,js vello-gpu vello-gpu,js \
  vello-cpu-pixels vello skia-softbuffer skia-pixels skia
for b in "$@"; do
  if cargo build -q --profile production --features "$b"; then
    cp "$CARGO_TARGET_DIR/production/blitz-base" "$root/target/bench-bin/blitz-${b/,/-}"
    echo "ok $b"
  else
    echo "FAILED $b"
  fi
done
