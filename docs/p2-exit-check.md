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

The owner reviews the contact sheets (`out/p2-contact/`, not committed: they contain the owner's photos). Tuning the recipes from that feedback is the remaining step. Goldens are re-blessed (`RAWFLOW_BLESS=1`) only after an intended change.

## Bundled LUTs

Licences were verified at the source repos:
- Street Monochrome ×2: CC-BY-4.0
- t3mujinpack ×3: MIT, with generic names

The Pat David / RawTherapee film simulations are not bundled, because no primary-source licence was found. See `presets/luts/NOTICE.md`.
