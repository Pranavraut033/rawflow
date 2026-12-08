#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Byte-equal A/B harness (S11 §2.4).
#   ab-compare.sh <old-ref> <new-ref> <photo-dir>   build both refs, export under 4 settings, compare
#   ab-compare.sh --compare <dir-a> <dir-b>         byte-compare two output trees
# Exit 0 only when every compared file is byte-equal; every other file is named on stdout.
set -euo pipefail

# compare_trees <dir-a> <dir-b>: names each differing or missing file; returns 1 on any.
compare_trees() {
    local a=$1 b=$2 rel bad=0 n=0
    [[ -d $a ]] || { echo "not a folder: $a" >&2; return 2; }
    [[ -d $b ]] || { echo "not a folder: $b" >&2; return 2; }
    while IFS= read -r rel; do
        if [[ ! -f $a/$rel ]]; then
            echo "MISSING $rel (only in $b)"; bad=1
        elif [[ ! -f $b/$rel ]]; then
            echo "MISSING $rel (only in $a)"; bad=1
        elif cmp -s "$a/$rel" "$b/$rel"; then
            n=$((n + 1))
        else
            echo "DIFFER $rel"; bad=1
        fi
    done < <({ (cd "$a" && find . -type f -print); (cd "$b" && find . -type f -print); } | LC_ALL=C sort -u)
    echo "$n files equal ($a vs $b)"
    return $bad
}

if [[ ${1:-} == --compare ]]; then
    [[ $# -eq 3 ]] || { echo "usage: $0 --compare <dir-a> <dir-b>" >&2; exit 2; }
    compare_trees "$2" "$3"
    exit $?
fi

[[ $# -eq 3 ]] || { echo "usage: $0 <old-ref> <new-ref> <photo-dir> | --compare <dir-a> <dir-b>" >&2; exit 2; }
old_ref=$1 new_ref=$2 photos=$(cd "$3" && pwd)
root=$(git rev-parse --show-toplevel)
ab="${CARGO_TARGET_DIR:-$root/target}/ab"
mkdir -p "$ab"

# The worktrees are scratch: remove both on any exit.
cleanup() {
    git -C "$root" worktree remove --force "$ab/wt-old" 2>/dev/null || true
    git -C "$root" worktree remove --force "$ab/wt-new" 2>/dev/null || true
}
trap cleanup EXIT

# build <name> <ref>: worktree at $ab/wt-<name>, release CLI in $ab/target-<name>. The old
# worktree and build dir go first, so a failed build cannot hide behind an old binary.
build() {
    local name=$1 ref=$2 wt="$ab/wt-$1"
    git -C "$root" worktree remove --force "$wt" 2>/dev/null || true
    rm -rf "$wt" "$ab/target-$name"
    git -C "$root" worktree add -f --detach "$wt" "$ref" -q
    # The bundled *.onnx models are never committed (CLAUDE.md): link this checkout's copies in.
    mkdir -p "$wt/crates/core/models"
    for m in "$root"/crates/core/models/*.onnx; do
        if [[ -e $m && ! -e $wt/crates/core/models/${m##*/} ]]; then ln -s "$m" "$wt/crates/core/models/"; fi
    done
    (cd "$wt" && CARGO_TARGET_DIR="$ab/target-$name" cargo build --release -q -p rawflow-cli)
}

# export_all <name>: four settings, each with its own data, cache and photo copy.
export_all() {
    local name=$1 bin="$ab/target-$1/release/rawflow" threads jobs setting dir
    for threads in 1 default; do
        for jobs in 1 default; do
            setting="t$threads-j$jobs"
            dir="$ab/run-$name/$setting"
            rm -rf "$dir"
            mkdir -p "$dir/photos" "$dir/data" "$dir/cache" "$dir/out"
            cp -R "$photos/." "$dir/photos"
            local env=(RAWFLOW_DATA_DIR="$dir/data" RAWFLOW_CACHE_DIR="$dir/cache")
            [[ $threads == 1 ]] && env+=(RAYON_NUM_THREADS=1)
            local args=(--shoot ab)
            env "${env[@]}" "$bin" "${args[@]}" import "$dir/photos" >/dev/null
            local ex=(export --out "$dir/out")
            [[ $jobs == 1 ]] && ex+=(--jobs 1)
            env "${env[@]}" "$bin" "${args[@]}" "${ex[@]}" >/dev/null
        done
    done
}

build old "$old_ref"
build new "$new_ref"
export_all old
export_all new

fail=0
for setting in t1-j1 t1-jdefault tdefault-j1 tdefault-jdefault; do
    echo "== $old_ref vs $new_ref at $setting"
    compare_trees "$ab/run-old/$setting/out" "$ab/run-new/$setting/out" || fail=1
done
for jobs in 1 default; do
    echo "== $new_ref: 1 thread vs default at jobs $jobs"
    compare_trees "$ab/run-new/t1-j$jobs/out" "$ab/run-new/tdefault-j$jobs/out" || fail=1
done
[[ $fail == 0 ]] && echo "A/B: all equal" || echo "A/B: FAILED" >&2
exit $fail
