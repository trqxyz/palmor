#!/usr/bin/env bash
# Build variants of examples/page: build-page.sh name [cargo arguments...]
set -euo pipefail
cd "$(dirname "$0")/.."
name=$1; shift
cargo build -q --release -p page "$@"
mkdir -p target/bench-bin
cp target/release/page "target/bench-bin/palmor-$name"
