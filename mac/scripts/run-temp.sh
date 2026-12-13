#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Launch the bundled app from a temp folder so macOS does not ask for access to ~/Documents on every
# rebuild: the app, the presets and the library all live outside the repo.
#   mac/scripts/run-temp.sh [data-dir]     (default: $TMPDIR/rawflow-run/data)
# Run mac/scripts/bundle.sh first.
set -eu
repo=$(cd "$(dirname "$0")/../.." && pwd)
run=${TMPDIR:-/tmp}/rawflow-run
data=${1:-$run/data}
mkdir -p "$run" "$data/cache"
pkill -f "$run/Rawflow.app/Contents/MacOS/RawflowApp" 2>/dev/null || true
rm -rf "$run/Rawflow.app" "$run/presets"
cp -R "$repo/mac/build/Rawflow.app" "$run/"
cp -R "$repo/presets" "$run/presets"
open -n --env RAWFLOW_DATA_DIR="$data" --env RAWFLOW_CACHE_DIR="$data/cache" \
  --env RAWFLOW_PRESETS_DIR="$run/presets" "$run/Rawflow.app"
echo "$run/Rawflow.app (data: $data)"
