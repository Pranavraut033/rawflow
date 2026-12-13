#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Launch the bundled app from a temp folder so macOS does not ask for access to ~/Documents on every
# rebuild: the app, the presets and the library all live outside the repo.
#   mac/scripts/run-temp.sh [data-dir]     (default: $TMPDIR/rawflow-run/data)
# Run mac/scripts/bundle.sh first. Keep the photos there too (macOS asks again on every rebuild for an external
# drive): copy them to $TMPDIR/rawflow-run/samples, then `rawflow library add|scan|hash` with RAWFLOW_DATA_DIR set.
set -eu
repo=$(cd "$(dirname "$0")/../.." && pwd)
tmp=${TMPDIR:-/tmp}
run=${tmp%/}/rawflow-run
data=${1:-$run/data}
mkdir -p "$run" "$data/cache"
# Stop the copy this script started last, and wait so two serves never share a library.
pkill -f "rawflow-run/Rawflow.app/Contents/MacOS/" 2>/dev/null || true
while pgrep -f "rawflow-run/Rawflow.app/Contents/MacOS/" >/dev/null; do sleep 0.2; done
rm -rf "$run/Rawflow.app" "$run/presets"
cp -R "$repo/mac/build/Rawflow.app" "$run/"
cp -R "$repo/presets" "$run/presets"
open -n --env RAWFLOW_DATA_DIR="$data" --env RAWFLOW_CACHE_DIR="$data/cache" \
  --env RAWFLOW_PRESETS_DIR="$run/presets" "$run/Rawflow.app"
echo "$run/Rawflow.app (data: $data)"
