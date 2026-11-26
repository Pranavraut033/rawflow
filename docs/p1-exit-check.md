# P1 exit check: results (measured 2026-11-26)

**Result: all 5 checks pass.**

- **Command:** `scripts/p1-exit-check.sh samples/shoot-2026-09-12 out/p1-check`, using a release build. It uses a throwaway index and cache under `out/p1-check/` and never touches real app data or the source.
- **Machine:** Apple M1 Pro, 16 GB RAM.
- **Shoot:** the owner's 12–13 Sep 2026 kite-festival shoot from the A6100: **259 ARWs + 259 paired camera JPGs**, 10.5 GB. It was copied read-only from the card. The spec asks for 300 photos; this is the closest real shoot on the card.

| Step | Result | Time |
|---|---|---|
| `import` | 259 imported, 259 JPEG pairs, 0 conflicts, 10.5 GB copied with BLAKE3 hashing and re-verified | 48.9 s |
| `export --only-left` (1st) | **259 exported**, 0 failed, `--jobs 3` | **389.8 s (6 min 30 s, ≈1.5 s/photo)** |
| `export --only-left` (2nd) | **0 exported** | 0.0 s |
| `edit set DSC01406 exposure_ev=0.3` → `status` | **changed = 1** (exported 258, left 0) | — |
| `export --only-left` (3rd) | **1 exported** | 1.3 s |

- The whole script took 7 min 22 s of wall time.
- Exports are full-size (6000×4000, or 4000×6000 for portrait shots) sRGB JPEGs at q90: 1.2 GB for 259 files.
- The cache adds 9.8 GB.

## Re-checked at the final commit

After the 259-photo run I made these fixes:
- edit fields changed to f64
- export refuses to overwrite files it didn't write (exit 4)
- JSON on usage errors
- import hashes whenever the source path changes

Then I re-ran the script on the 5-file sample (`samples/p0-5`): **all 5 checks pass**. Exporting 5 photos took 8.0 s, re-export exported 0, and after the edit exactly 1 was re-exported (1.6 s). Peak RSS for `export --jobs 3` was 2.2 GB.

## Checked by hand

- **Overwrite refusal:** pointing `--out` at the cache, where the camera's `DSC….JPG` files live, is refused with exit 4, and the camera JPG is unchanged (same md5).

- **Orientation:** the portrait shots export as 4000×6000.
- **Bad edits are rejected:** an out-of-range edit (`contrast=200`) exits with code 2 and changes nothing.
- **Same edit, same state:** setting `exposure_ev=0.30` again over `0.3` leaves `changed` at 0, because the edit JSON is canonical.
- **Blown skies:** they were pink (WB tint on clipped channels). P1 now fades near-clip pixels to neutral (`desaturate_highlights`). Proper highlight reconstruction is P2.

## Not measured / not done in P1

- **The default paths** (`~/Library/...`, `~/Pictures/rawflow`) were not exercised: the check uses env overrides so it is repeatable.
- **Copying EXIF** into the exported JPEGs.
- **Looks:** only the auto-normalize plus the "True Natural" preset is applied. The owner has not judged how the looks come out. That belongs to P3's acceptance bar.
