#!/usr/bin/env bash
# Put a backed-up SD card back exactly as it was, so the camera can play it again.
# usage: restore-card.sh <photos-remote> <layout-remote> <card-mount>
#   photos-remote : folder holding the photos, flat or in trip subfolders (e.g. remote:/Camera);
#                   files are found by name anywhere below it (card names are unique)
#   layout-remote : folder with manifest.tsv (size<TAB>path) + files/ (sidecars, DB, XML)
#   card-mount    : freshly formatted card, e.g. "/Volumes/SONY A6100"
# Afterwards, on a Sony body: Menu > Setup > Recover Image DB.
# ponytail: one rclone call per (trip folder, card folder) pair; fine for tens of trips.
set -euo pipefail
FLAT=$1 LAYOUT=$2 CARD=$3
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT

rclone copyto "$LAYOUT/manifest.tsv" "$T/manifest.tsv"
rclone lsf -R --files-only "$LAYOUT/files" > "$T/layout.txt"
# path<TAB>size: names can repeat across trips (the camera's counter restarts after a format), so match on name+size.
rclone lsf -R --files-only --format ps --separator $'\t' --exclude "_card-snapshots/**" "$FLAT" > "$T/index.txt"

# 1. Sidecars/DB files that live only in the layout backup, at their original paths.
rclone copy "$LAYOUT/files" "$CARD" --files-from "$T/layout.txt" --transfers 8

# 2. Everything else comes from the photos backup: pair each card file with the
#    remote subfolder holding its name, then copy per (remote folder, card folder).
awk -F'\t' 'NR==FNR {l[$1]=1; next} !($2 in l)' "$T/layout.txt" "$T/manifest.tsv" > "$T/flat.tsv"
awk -F'\t' 'NR==FNR { n=$1; sub(".*/","",n); s=$1; if (s ~ /\//) sub("/[^/]*$","",s); else s="."; src[n "\t" $2]=s; next }
     { n=$2; sub(".*/","",n); d=$2; sub("/[^/]*$","",d)
       if (!((n "\t" $1) in src)) { print "NOT IN BACKUP: " $2 > "/dev/stderr"; next }
       print src[n "\t" $1] "\t" d "\t" n }' "$T/index.txt" "$T/flat.tsv" > "$T/pairs.tsv"
cut -f1,2 "$T/pairs.tsv" | sort -u | while IFS=$'\t' read -r src dir; do
  awk -F'\t' -v s="$src" -v d="$dir" '$1==s && $2==d {print $3}' "$T/pairs.tsv" > "$T/names.txt"
  echo "→ $dir from $src ($(wc -l < "$T/names.txt") files)"
  rclone copy "$FLAT/$src" "$CARD/$dir" --files-from "$T/names.txt" --transfers 8
done

# 3. Verify every manifest entry is on the card with the right size.
bad=0
while IFS=$'\t' read -r size path; do
  [[ -f "$CARD/$path" && $(stat -f %z "$CARD/$path") == "$size" ]] || { echo "MISSING/WRONG: $path"; bad=1; }
done < "$T/manifest.tsv"
[[ $bad == 0 ]] && echo "OK: $(wc -l < "$T/manifest.tsv" | tr -d ' ') files restored"
exit $bad
