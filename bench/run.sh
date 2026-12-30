#!/usr/bin/env bash
# Everything in the report: build, measure, make the tables. Takes about two hours.
# The headless compositor and the tests of the pages need: tools/setup-compositor.sh
set -euo pipefail
cd "$(dirname "$0")/.."
python3 bench/compare.py build
python3 bench/compare.py time
python3 bench/compare.py lang
python3 bench/compare.py memory
python3 bench/report.py
python3 bench/images.py
