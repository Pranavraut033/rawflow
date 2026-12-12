#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# K7B bench: per run, four sweeps (drag on): cold thumbnail cache + scroll, then (after a timed pre-warm)
# scroll on, scroll off, scroll on + histogram with every drag frame. Machine state is logged before and
# after each one and CPU%/RSS of K7B and both k7_serve children sampled every 0.5 s.
# Default ROOT is 7 APFS clones (cp -c) of the 70 sample files under tmp/k7b/strip259 (37 x 7 = 259 items);
# the k7b library DB also still holds the samples folder, so the strip shows 259 + 37 = 296 items.
# Usage: ./bench-k7b.sh [runs] > k7b-bench.log 2>&1
# ponytail: ps %cpu on macOS is a decayed average, not a 0.5 s instantaneous figure.
set -u
RUNS=${1:-3}
ROOT=${K7B_ROOT:-/Volumes/ExtSSD/rawflow/tmp/k7b/strip259}
K7B=/Volumes/ExtSSD/rawflow/tmp/k7b
# Recreate the 259-item strip if it was deleted: copy-on-write clones, the samples stay read-only.
if [ -z "${K7B_ROOT:-}" ] && [ ! -d "$ROOT" ]; then
  mkdir -p "$ROOT"
  for i in 1 2 3 4 5 6 7; do
    for f in /Volumes/ExtSSD/rawflow/samples/*; do cp -c "$f" "$ROOT/c${i}_$(basename "$f")"; done
  done
fi
cd "$(dirname "$0")"
SERVE=../target/release/k7_serve
TMP=$(mktemp -d)

state() {
  echo "-- $1 $(date '+%H:%M:%S')"
  echo "load: $(sysctl -n vm.loadavg)  cores: $(sysctl -n hw.ncpu)"
  echo "power: $(pmset -g batt | head -1)"
  pmset -g therm | grep -i 'limit' || true
  memory_pressure | tail -1
  echo "top cpu:"; ps -Ao %cpu,comm -r | sed -n '2,6p'
}

# Thumbnail pre-warm, timed on its own (a warm cache makes this a no-op; warmed_new says which).
prewarm() {
echo "== pre-warm"
t0=$(python3 -c 'import time;print(time.time())')
echo "{\"lib\":\"$ROOT\",\"paired\":false,\"warm\":true}" |
  RAWFLOW_DATA_DIR=$K7B/data RAWFLOW_CACHE_DIR=$K7B/cache "$SERVE" lib |
  python3 -c '
import sys, json, time
t0 = float(sys.argv[1]); h = json.loads(sys.stdin.readline())
items = h.pop("items", [])
print("prewarm wall %.0f ms" % ((time.time() - t0) * 1000), {k: h[k] for k in h},
      "items", len(items), "thumbs", sum(1 for i in items if i.get("thumb")))' "$t0"
}

# Samples "t pid role cpu rss_kb" every 0.5 s while K7B lives.
sample() {
  local pid=$1 out=$2
  while kill -0 "$pid" 2>/dev/null; do
    local t; t=$(python3 -c 'import time;print("%.3f"%time.time())')
    ps -o pid=,%cpu=,rss= -p "$pid" | awk -v t="$t" '{print t, $1, "K7B", $2, $3}'
    for c in $(pgrep -P "$pid" || true); do
      local role=preview
      ps -o args= -p "$c" | grep -q ' lib$' && role=lib
      ps -o pid=,%cpu=,rss= -p "$c" | awk -v t="$t" -v r="$role" '{print t, $1, "k7_serve_" r, $2, $3}'
    done
    sleep 0.5
  done >"$out"
}

summ() {  # summ <samples> <K7B output>: whole-run and in-sweep mean/max per role
  python3 - "$1" "$2" <<'EOF'
import sys, re
rows = [l.split() for l in open(sys.argv[1]) if l.strip()]
out = open(sys.argv[2]).read()
m0 = re.search(r"SWEEP_START ([\d.]+)", out); m1 = re.search(r"SWEEP_END ([\d.]+)", out)
for label, lo, hi in [("whole run", 0, 1e18)] + ([("in sweep", float(m0.group(1)), float(m1.group(1)) + 0.5)] if m0 and m1 else []):
    for role in ["K7B", "k7_serve_preview", "k7_serve_lib"]:
        r = [x for x in rows if x[2] == role and lo <= float(x[0]) <= hi]
        if not r: print(f"proc {label:9} {role:17} no samples"); continue
        cpu = [float(x[3]) for x in r]; rss = [int(x[4]) / 1024 for x in r]
        print(f"proc {label:9} {role:17} n={len(r):3} cpu% mean {sum(cpu)/len(cpu):6.1f} max {max(cpu):6.1f}"
              f"  rss MB mean {sum(rss)/len(rss):7.1f} max {max(rss):7.1f}")
EOF
}

for i in $(seq "$RUNS"); do
  for v in cold:1:0 prewarm warm:1:0 warm:0:0 warm:1:1; do
    if [ "$v" = prewarm ]; then prewarm; continue; fi
    IFS=: read -r cache s h <<<"$v"
    if [ "$cache" = cold ]; then
      # Only the k7b thumbnail cache (hard-coded path), so thumbnail generation overlaps the drag.
      find /Volumes/ExtSSD/rawflow/tmp/k7b/cache/thumbs -maxdepth 1 -name '*.jpg' -delete
    fi
    echo "== run $i cache=$cache scroll=$s hist_while_drag=$h drag=1"
    state before
    K7B_ROOT=$ROOT K7B_SWEEP=1 K7B_SCROLL=$s K7B_HIST=$h K7B_DRAG=1 .build/release/K7B >"$TMP/out" 2>&1 &
    pid=$!
    sample "$pid" "$TMP/samples" &
    spid=$!
    wait "$pid" || echo "K7B exit $?"
    wait "$spid" || true
    grep -v '^$' "$TMP/out"
    summ "$TMP/samples" "$TMP/out"
    state after
  done
done
rm -rf "$TMP"
