#!/usr/bin/env bash
# Put a backed-up SD card back exactly as it was, so the camera can play it again.
# usage: restore-card.sh <flat-remote> <layout-remote> <card-mount>
#   flat-remote   : folder holding every file flattened (e.g. remote:/DSLR)
#   layout-remote : folder with manifest.tsv (size<TAB>path) + files/ (sidecars, DB, XML)
#   card-mount    : freshly formatted card, e.g. "/Volumes/SONY A6100"
# Afterwards, on a Sony body: Menu > Setup > Recover Image DB.
# ponytail: one rclone call per card folder; fine for a handful of DCIM folders.
set -euo pipefail
FLAT=$1 LAYOUT=$2 CARD=$3
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT

rclone copyto "$LAYOUT/manifest.tsv" "$T/manifest.tsv"
rclone lsf -R --files-only "$LAYOUT/files" > "$T/layout.txt"

# 1. Sidecars/DB files that live only in the layout backup, at their original paths.
rclone copy "$LAYOUT/files" "$CARD" --files-from "$T/layout.txt" --transfers 8

# 2. Everything else comes from the flat backup, grouped by original folder.
cut -f2 "$T/manifest.tsv" | grep -vxFf "$T/layout.txt" > "$T/flat.txt" || true
cut -d/ -f1- "$T/flat.txt" | sed 's|/[^/]*$||' | sort -u | while read -r dir; do
  awk -v d="$dir" -F/ '{f=$NF; p=$0; sub("/[^/]*$","",p); if (p==d) print f}' "$T/flat.txt" > "$T/names.txt"
  echo "→ $dir ($(wc -l < "$T/names.txt") files)"
  rclone copy "$FLAT" "$CARD/$dir" --files-from "$T/names.txt" --transfers 8
done

# 3. Verify every manifest entry is on the card with the right size.
bad=0
while IFS=$'\t' read -r size path; do
  [[ -f "$CARD/$path" && $(stat -f %z "$CARD/$path") == "$size" ]] || { echo "MISSING/WRONG: $path"; bad=1; }
done < "$T/manifest.tsv"
[[ $bad == 0 ]] && echo "OK: $(wc -l < "$T/manifest.tsv" | tr -d ' ') files restored"
exit $bad
