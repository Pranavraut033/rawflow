#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# K7 bench: N sweeps (drag on, then off) with machine state logged before and after each one,
# because a busy Mac taints the numbers. Usage: ./bench.sh <raw> [runs] > k7-bench.log
set -eu
RAW=${1:?raw file}; RUNS=${2:-3}
cd "$(dirname "$0")"
state() {
  echo "-- $1 $(date '+%H:%M:%S')"
  echo "load: $(sysctl -n vm.loadavg)  cores: $(sysctl -n hw.ncpu)"
  echo "power: $(pmset -g batt | head -1)"
  pmset -g therm | grep -i 'limit' || true
  memory_pressure | tail -1
  echo "top cpu:"; ps -Ao %cpu,comm -r | sed -n '2,6p'
}
for i in $(seq "$RUNS"); do
  for d in 1 0; do
    echo "== run $i drag=$d"
    state before
    K7_DRAG=$d K7_OPEN="$RAW" K7_SWEEP=1 .build/release/K7 2>&1 | grep -v '^$'
    state after
  done
done
