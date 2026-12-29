#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
root="$(cd ../.. && pwd)"
mkdir -p "$root/target/bench-bin"
for e in quickjs boa v8; do
  CARGO_TARGET_DIR="$root/target/js-engines" cargo build -q --release --features $e
  cp "$root/target/js-engines/release/js-engines" "$root/target/bench-bin/js-$e"
  echo "ok $e"
done
