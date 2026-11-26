# P2 exit check: results (2026-11-26)

**Exit criterion (SPEC §5): golden tests pass, and the validator rejects a preset with `verified:false` or a missing licence. Both met.**

| Check | Result |
|---|---|
| `cargo test` | All pass: 16 unit tests, plus 3 golden tests (41 golden PNGs: 19 presets + 22 single-slider renders of a synthetic chart). The golden tests also check that every slider changes the output and that strength 0 is neutral. |
| `rawflow presets validate` on `unverified.json` + `no-licence.json` | **exit 1** with the messages "attribution.verified must be true" and "attribution.license is missing" |
| The other bad fixtures (bad licence, CC-BY-SA outside `cc-by-sa/`, trademark word, unknown field, out of range, missing LUT, bad id) | Each rejected for its own reason (`presets::tests`) |
| `rawflow presets validate presets` | exit 0: 19 presets, 0 invalid |
| CI | `.github/workflows/ci.yml` runs fmt, clippy, tests and `presets validate presets`. Written, **not pushed** (owner only). |

## End-to-end on real files

The test used 3 ARW+JPG pairs copied read-only from the card and deleted afterwards.

- `scripts/p1-exit-check.sh` still passes under `PIPELINE_VERSION` 2.
- `look set … teal-amber --strength 0.7` turned 2 photos into "changed".
- `edit set DSC01664 hsl.orange.s=-20 straighten=2` was accepted.
- The re-export redid all 3 photos in 4.8 s.
- exiftool shows Model `ILCE-6100`, DateTimeOriginal, ISO and Orientation "Horizontal (normal)" on the exports. The straightened portrait came out at 3803×5704.

## Looks

**The owner reviewed the contact sheets (all 19 looks on 5 of their A6100 shots) on 2026-11-26 and approved every look as it is.** The sheets are in `out/p2-contact/` and are not committed, because they contain the owner's photos. Goldens are re-blessed (`RAWFLOW_BLESS=1`) only after an intended look change.

## Bundled LUTs

Licences were verified at the source repos:
- Street Monochrome ×2: CC-BY-4.0
- t3mujinpack ×3: MIT, with generic names

The Pat David / RawTherapee film simulations are not bundled, because no primary-source licence was found. See `presets/luts/NOTICE.md`.

## Fixes after review (same day)

These were re-checked on 3 card photos; the copies were deleted afterwards.

- **Editing a preset marks its photos "changed".** Edit hashes now use a fingerprint of the preset's content (its JSON plus LUT bytes) instead of `id@version`. Raising `teal-amber`'s contrast turned its 2 exported photos into **changed = 2** with no version bump. There is a unit test for it too.
- **Mono presets fade in with strength** instead of switching on at 0.5. `film-grain-mono` now uses its LUT at 1.0, because at 0.8 colour leaked through. Only that golden was re-blessed.
- **EXIF in exports:**
  - PixelX/YDimension are set to the exported size (3803×5704 for a straightened portrait).
  - The camera's unrotated thumbnail (IFD1) is dropped.
  - Orientation is 1.
- **Trademark check** matches whole words now ("acros" no longer blocks "across"), and `fujifilm` is added to the list.
- **`look set`** checks every id before changing anything, so an unknown preset exits 2.
- **Duplicate ids** have a test fixture.
- **Re-measured:** 3 photos with `mono-hicon-street` (clarity on) exported in 7.5 s with `--jobs 3`, peaking at **2.1 GB** RSS. That is unchanged from P1.
