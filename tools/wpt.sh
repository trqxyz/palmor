#!/bin/sh
# Run the chosen part of the web-platform-tests on an engine folder and save its results.
#   tools/wpt.sh engine bench/results/wpt.json
# The first run downloads the needed folders of WPT (about 130 MB) into .cache/wpt.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
engine=$(cd "$root/${1:-engine}" && pwd)
out=${2:-}
suites="css/css-flexbox css/css-grid css/css-position css/css-backgrounds css/css-text css/css-transforms css/css-ui css/css-overflow css/css-sizing css/css-values css/css-tables css/CSS2/normal-flow css/CSS2/floats"
wpt="$root/.cache/wpt"
commit=$(cat "$root/engine/wpt/WPT_COMMIT")
if [ ! -d "$wpt/css/css-flexbox" ]; then
  mkdir -p "$wpt"
  git -C "$wpt" init -q
  git -C "$wpt" sparse-checkout set --cone $suites css/support css/fonts css/reference css/CSS2/support fonts resources images common
  git -C "$wpt" fetch -q --depth 1 --filter=blob:none https://github.com/web-platform-tests/wpt.git "$commit"
  git -C "$wpt" checkout -q FETCH_HEAD
fi
case "$engine" in "$root/engine") target="$root/target/engine" ;; *) target="$root/target/engine-other" ;; esac
cd "$engine"
WPT_DIR="$wpt" CARGO_TARGET_DIR="$target" cargo run --release -q -p wpt $suites 2>&1 | grep -E "PASSED|CRASHED|TIMED|RUN" || true
[ -z "$out" ] || python3 "$root/tools/wpt_summary.py" "$engine/wpt/output/wptreport.json" "$(case "$out" in /*) echo "$out" ;; *) echo "$root/$out" ;; esac)"
