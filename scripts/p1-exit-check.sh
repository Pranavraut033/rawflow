#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# P1 exit check (SPEC §5): import → export all → re-export 0 → edit one → 1 changed → re-export 1.
# Uses a throwaway index/cache/export under $WORK, so it never touches real app data or the source.
# Usage: scripts/p1-exit-check.sh <folder-with-ARWs> [work-dir]
set -euo pipefail
SRC=${1:?folder with ARWs}
WORK=${2:-out/p1-check}
[ -e "$WORK" ] && { echo "$WORK exists; remove it or pass another work dir" >&2; exit 2; }
cargo build -q --release
B=target/release/rawflow
export RAWFLOW_DATA_DIR=$WORK/data RAWFLOW_CACHE_DIR=$WORK/cache
LOG=$WORK/log.jsonl
mkdir -p "$WORK"
step() { echo "## $1" >&2; shift; "$B" --json --shoot p1-check "$@" | tee -a "$LOG"; }

step import    import "$SRC"
step export-1  export --only-left --out "$WORK/export"
step export-2  export --only-left --out "$WORK/export"
ID=$(ls "$WORK/cache/p1-check" | grep ARW | head -1 | sed 's/\.ARW$//')
step edit      edit set "$ID" exposure_ev=0.3
step status    status | python3 -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps({"command":"status","counts":d["counts"]}))' | tee -a "$LOG"
step export-3  export --only-left --out "$WORK/export"

python3 - "$LOG" <<'PY'
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1])]
imp, e1, e2, ed, st, e3 = rows[0], rows[1], rows[2], rows[3], rows[5], rows[6]
checks = {
  "import ok, no conflicts": imp["ok"] and not imp["conflicts"],
  "export 1 exported all": e1["exported"] == imp["imported"] and not e1["failed"],
  "export 2 exported 0": e2["exported"] == 0,
  "status after edit: 1 changed": st["counts"]["changed"] == 1,
  "export 3 exported 1": e3["exported"] == 1,
}
print(json.dumps({"photos": imp["imported"], "import_s": imp["seconds"], "export_all_s": e1["seconds"],
                  "jobs": e1["jobs"], "export_again_s": e2["seconds"], "export_one_s": e3["seconds"], "checks": checks}, indent=2))
sys.exit(0 if all(checks.values()) else 1)
PY
