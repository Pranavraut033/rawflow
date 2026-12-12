#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Every ENGINEERING §1 gate, one line per gate in $LOG/summary.txt, full output in $LOG/<gate>.log.
# Usage: tools/phase-gates.sh <phase>   (logs to /Volumes/ExtSSD/rawflow/p<phase>-gates/)
set -u
phase="${1:?phase number}"
root="$(cd "$(dirname "$0")/.." && pwd)"
LOG="/Volumes/ExtSSD/rawflow/p${phase}-gates"
mkdir -p "$LOG"
: > "$LOG/summary.txt"

export CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target
export RAWFLOW_SAMPLES=/Volumes/ExtSSD/rawflow/samples
export RAWFLOW_SAMPLES_SEP=/Volumes/ExtSSD/rawflow/samples-sep
export RAWFLOW_SAMPLES_MAKERS=/Volumes/ExtSSD/rawflow/samples-makers
export RAWFLOW_DATA_DIR=/Volumes/ExtSSD/rawflow/gate-data
export RAWFLOW_NO_SKIP=1
export RAWFLOW_AB=1
# Tests leave temp dirs behind; keep them off the nearly full internal disk.
export TMPDIR=/Volumes/ExtSSD/rawflow/tmp
mkdir -p "$TMPDIR"

fails=0
run_gate() { # name, dir, command...
  local name="$1" dir="$2"; shift 2
  local t0=$SECONDS
  if (cd "$dir" && "$@") >"$LOG/$name.log" 2>&1; then
    echo "PASS $name ($((SECONDS - t0)) s)" | tee -a "$LOG/summary.txt"
  else
    echo "FAIL $name ($((SECONDS - t0)) s) — see $LOG/$name.log" | tee -a "$LOG/summary.txt"
    fails=$((fails + 1))
  fi
}

run_gate fmt "$root" cargo fmt --all --check
run_gate clippy-default "$root" cargo clippy --all-targets -- -D warnings
run_gate clippy-no-default "$root" cargo clippy --all-targets --no-default-features -- -D warnings
run_gate clippy-failpoints-ts "$root" cargo clippy -p rawflow-core --all-targets --features failpoints,ts -- -D warnings
run_gate test-workspace "$root" cargo test --no-fail-fast
run_gate test-core-no-default "$root" cargo test -p rawflow-core --no-default-features --no-fail-fast
run_gate test-failpoints "$root" bash -c 'fp=(); for f in crates/core/tests/fp_*.rs; do fp+=(--test "$(basename "$f" .rs)"); done; cargo test -p rawflow-core --features failpoints "${fp[@]}" -- --test-threads=1'
if ls app/src-tauri/tests/fp_*.rs >/dev/null 2>&1; then
  run_gate test-app-failpoints "$root" bash -c 'fp=(); for f in app/src-tauri/tests/fp_*.rs; do fp+=(--test "$(basename "$f" .rs)"); done; cargo test -p rawflow-app --features failpoints "${fp[@]}" -- --test-threads=1'
fi
run_gate cases-all-homed "$root" cargo test -p rawflow-core --test cases cases_all_homed
run_gate cases-dry-run "$root" cargo test -p rawflow-core --test cases "cases_dry_run_phase${phase}" -- --ignored --nocapture
run_gate presets "$root" cargo run -q -p rawflow-cli -- presets validate presets
run_gate app-typecheck "$root/app" npm run typecheck
run_gate app-lint "$root/app" npm run lint
run_gate app-test "$root/app" npm test
run_gate app-bindings "$root/app" npm run bindings:check
run_gate contrast "$root" python3 design/check_contrast.py

echo "$fails failed" | tee -a "$LOG/summary.txt"
exit "$fails"
