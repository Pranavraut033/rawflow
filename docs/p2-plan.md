# P2 plan: look engine + editor model

Status: **approved by the owner on 2026-11-26 and built.** See `docs/p2-exit-check.md`. Scope is SPEC §5 P2 only.

**Exit criterion:** golden tests pass, and `rawflow presets validate` (run in CI) rejects a preset with `verified:false` or with no licence.

## 1. Edit model (stored per photo, read by the preset engine)

SPEC §3 says edits are stored as an ordered, versioned list, so that masks can be added later.

- **Storage:** the P1 flat JSON becomes `{"v":1,"ops":[{"op":"basic",…},{"op":"crop",…}]}`.
  - P2 has two op types: `basic` (every slider) and `geometry` (crop, rotate, straighten).
  - Advanced mode can later add new op types without a migration.
- **Upgrading P1 data:** existing P1 edits are read as one `basic` op. `PIPELINE_VERSION` goes to 2, so every P1 export becomes "changed". That is correct, because the look changes.
- **Per photo the index stores:** preset key + strength (0–150%, default 100) + the op list.
- **Sliders and ranges:**
  - `exposure_ev` −3..3
  - `temp`, `tint`
  - `contrast`, `highlights`, `shadows`, `whites`, `blacks`
  - `saturation`, `vibrance`
  - HSL: 8 hues × h/s/l
  - split tone: shadow/highlight hue and sat, balance
  - `clarity`, `fade`, grain amount/size, `vignette`
  - `skew`, `monochrome`
  - geometry: crop (normalised rect + aspect), rotate 90° steps, straighten ±45°

  Sliders run −100..100 unless noted (from `research/editing-presets.md` §5). `edit set` accepts all of them, plus `hsl.orange.s=10` dot keys.

## 2. Pipeline (SPEC §3a order; one function per stage in `render.rs`)

Each stage is placed in the colour space it works in:

1. **Scene-linear** (after normalize): WB shift (temp/tint as channel gains around as-shot), exposure, highlights/shadows/whites/blacks as luminance-masked gains, saturation/vibrance, HSL (in a hue-sector space, smooth weights between the 8 centres), split tone.
2. **Sigmoid** with contrast and skew (the P1 curve, plus skew). It keeps hue by applying the curve to a norm and scaling RGB by the ratio, using a hue-preservation constant of about 0.6.
3. **Display (sRGB encoded):** `.cube` LUT, then `out = mix(in, LUT(in), strength)`, then fade, clarity (local contrast via a box-blur unsharp on luminance), vignette, grain (seeded per photo so re-exports are identical), and monochrome channel mix.
4. **Geometry:** straighten/rotate/crop on the final 8-bit image, then resize, then JPEG.

Maths from darktable (GPL-3.0) may be ported with notices kept. Nothing from RapidRAW.

**Also fixed in P2:** EXIF copied into exported JPEGs with Orientation=1 (a P1 gap; SPEC §5a #3).

## 3. LUTs

- **Parser:** strict `.cube` reading. It handles `LUT_3D_SIZE` (≤65), `DOMAIN_MIN`/`DOMAIN_MAX` and `TITLE`, caps files at 5 MB, and rejects 1D LUTs and NaNs.
- **Interpolation:** tetrahedral.
- **HaldCLUT → `.cube`:** a converter at `rawflow presets import-lut` (for personal imports and for converting the bundled sources).
- **`lut.input_space`:** only `srgb_display` is accepted in v1.

## 4. Presets: ~14 starter looks + bundled LUTs

- **The 14 looks:** the generic names and recipe sketches from `research/editing-presets.md` §6 (Neon Coast … Night City), written as our own CC0-1.0 parametric presets. No brand or film-stock names.
- **Tuning:** recipes are tuned on your photos via a contact sheet (§6) that you approve. The numbers in the research are only starting points.
- **LUTs**, bundled only after I verify their licence from the primary source:

  | Source | Licence | Plan |
  |---|---|---|
  | Street Monochrome (Ivan Bogachev, @sfi0zy) | CC-BY-4.0 | Check its LICENSE at the repo, record the commit, bundle 1–2 LUTs with full attribution. |
  | t3mujinpack | MIT | Audit `haldcluts/`: what each file is and where it came from. Bundle only if the MIT covers those files. |
  | Pat David / RawTherapee film sims | CC-BY-SA, unconfirmed | **Not bundled** unless a primary-source licence is found. If confirmed: `presets/cc-by-sa/` with its own LICENSE. |
  | Everything else | — | Link out only. |

- **Trademark list:** a word list (`presets/trademark-words.txt`: GTA, Vice City, Portra, Fuji, Kodak, Velvia, Ektar, Cinestill, …) blocks names.

## 5. Schema + validator

- **Docs:** `docs/preset-schema.md` covers preset JSON schema 1 + the attribution schema (research §8). Rust types use `deny_unknown_fields`.
- **CLI:** `rawflow presets list | show <id> | validate <path…>`. `validate` exits 0 when every preset is valid; otherwise it exits 1 and lists the errors per file as JSON. It rejects:
  - a JSON parse or schema error, or an unknown field
  - a value out of range
  - `attribution.verified != true`
  - a missing licence, or one not in {CC0-1.0, CC-BY-4.0, CC-BY-SA-4.0, MIT}
  - a CC-BY-SA preset outside `presets/cc-by-sa/`
  - a trademark word in the name or id
  - a missing LUT file, or one that fails to parse or is too large
  - a duplicate id
  - a file over the size cap
- **Tests:** a fixture folder of known-bad presets, one per rule.
- **`look set <ids> <preset> [--strength s]`:** the manual per-photo preset choice. It's cheap, and the presets are hard to use without it. `look auto` (rules + CLIP) stays in P3.

## 6. Golden-image tests

- **Synthetic chart:** in a unit test, the code generates a 256×128 linear test chart: grey ramp, 24 colour patches, skin tones, saturated primaries, and an over-1.0 highlight strip. Each preset plus a few single-slider edits renders it to a small PNG, which is compared against `tests/golden/*.png` with a tolerance (max ΔE-ish per pixel, plus mean). `RAWFLOW_BLESS=1` regenerates the goldens. They are committed (~14 × ~30 KB).
  - No owner photos go in the repo. The goldens test the maths and catch regressions; they don't judge taste.
- **Real-RAW check:** gated on `RAWFLOW_SAMPLES`. It renders 5 of your ARWs, copied read-only from the card when needed and deleted afterwards, with every preset into a **contact sheet** (one JPEG, presets × photos) for you to judge visually. Nothing gets committed.
- **CI:** a GitHub Actions workflow file (fmt, clippy, tests, `presets validate presets/`). It is written but **not pushed**.

## 7. Order of work

1. Edit model + index migration + `edit set` for all keys (tests).
2. Pipeline stages, one at a time, each with a golden test.
3. `.cube` parser + tetrahedral + strength (tests with an identity LUT and a known LUT).
4. Schema, validator and bad-fixture tests, the trademark list, `presets list/show/validate`, `look set`.
5. The 14 presets, then the contact sheet on 5 real ARWs, then your review, then tuning.
6. LUT licence verification and bundling (Street Monochrome first).
7. EXIF copy, `docs/preset-schema.md`, the CI workflow, and the exit check.

## 8. Needs from you

- **OK on this plan.** In particular:
  - edits move to an ops list
  - `PIPELINE_VERSION` 2 makes all P1 exports "changed"
  - `look set` is added
- **Contact-sheet review** of the 14 looks (step 5). Your eye is the bar.
- **Downloads** (small, MIT/CC-BY sources from GitHub; not the RAWs):
  - the Street Monochrome repo
  - the t3mujinpack repo, for the LUT audit
- **Disk:** about 0.5 GB of build output and test assets, plus about 120 MB for 5 ARWs copied temporarily and deleted after the review.

## 9. Things that look off (flagging, not changing)

1. P2's exit criterion says "CI rejects…", but publishing the repo and CI is owner-only. I'll prove it locally (`presets validate` + tests) and leave the workflow file unpushed.
2. The research names several presets after a vendor look ("Classic Chrome-ish", "Velvet Slide" ≈ Velvia). I'd rename those two to plain descriptions (e.g. "Muted Slide", "Vivid Landscape") to stay clear of trademarks.
