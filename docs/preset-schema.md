# Preset JSON schema v1

A preset is one `.json` file, plus an optional `.cube` LUT next to it. Presets are **data, never code**. Every bundled or community preset must pass `rawflow presets validate`.

```json
{
  "schema": 1,
  "id": "teal-amber",
  "name": "Teal & Amber",
  "version": "1.0.0",
  "description": "Cinematic teal shadows, amber highlights.",
  "tags": ["cinematic", "colour"],
  "normalize": { "exposure_target_ev": 0.0 },
  "adjust": {
    "exposure_ev": 0, "temp": 0, "tint": 0,
    "contrast": 20, "skew": 0, "highlights": 0, "shadows": 0, "whites": 0, "blacks": 0,
    "saturation": -5, "vibrance": 0,
    "hsl": { "orange": { "h": 0, "s": 0, "l": 10 }, "blue": { "h": -10, "s": 10 } },
    "split_tone": { "shadow_hue": 190, "shadow_sat": 30, "highlight_hue": 35, "highlight_sat": 25, "balance": 0 },
    "clarity": 0, "fade": 0, "vignette": 0, "grain": { "amount": 0, "size": 1 },
    "monochrome": false
  },
  "lut": { "file": "luts/x.cube", "input_space": "srgb_display", "strength": 0.8 },
  "attribution": { "...": "see below" }
}
```

Every `adjust` field is optional; leave out what you don't change. Unknown fields are rejected.

## Fields

| Field | Range | Notes |
|---|---|---|
| `id` | `[a-z0-9-]+` | Unique across the library. Stored per photo as `id@version`. |
| `normalize.exposure_target_ev` | −2..2 | Shifts the auto-exposure target. Use +0.5 for bright, airy looks and −1 for night. |
| `exposure_ev` | −3..3 | Applied after auto-exposure. |
| `temp`, `tint` | −100..100 | `temp` positive warms; `tint` positive goes magenta. |
| `contrast` | −100..100 | Contrast around mid-grey. |
| `skew` | −100..100 | Moves where mid-grey lands on the tone curve. |
| `highlights`, `shadows`, `whites`, `blacks` | −100..100 | Luminance-zoned exposure. |
| `saturation`, `vibrance` | −100..100 | `vibrance` mostly affects colours that are not yet saturated. |
| `hsl.<hue>.h/s/l` | −100..100 | `<hue>` is one of `red orange yellow green aqua blue purple magenta`. `h` ±100 shifts the hue by ±30°. |
| `split_tone.shadow_hue`, `split_tone.midtone_hue`, `split_tone.highlight_hue` | 0..360 | Colour grading. The midtone fields need schema 3. |
| `split_tone.shadow_sat`, `split_tone.midtone_sat`, `split_tone.highlight_sat` | 0..100 | |
| `split_tone.balance` | −100..100 | |
| `clarity`, `vignette` | −100..100 | Negative vignette darkens the corners. |
| `fade` | 0..100 | Lifts the blacks. |
| `grain.amount` | 0..100 | |
| `grain.size` | 0.5..4 | |
| `monochrome` | bool | |
| `lut.file` | relative path | Must stay inside the preset folder. The file must be under 5 MB, with `LUT_3D_SIZE` ≤ 65. |
| `lut.input_space` | `srgb_display` | The only value accepted in v1. |
| `lut.strength` | 0..1.5 | |

## How a preset is applied

- **Strength:** each photo has a strength from 0 to 1.5 (default 1). The photo gets `preset × strength + photo tweaks`. Strength scales every preset slider, the LUT strength and the exposure target. Hues and grain size are not scaled. Strength 0 always gives the neutral baseline.
- **Pipeline order:** see `crates/core/src/render.rs`.
  - Scene-linear: exposure, WB, tone zones, saturation, HSL, mono.
  - Then the sigmoid tone curve.
  - Display-referred: clarity, LUT, split tone, fade, vignette, grain.
  - Then geometry.

## Attribution (required)

```json
"attribution": {
  "authors": [{ "name": "Ivan Bogachev", "role": "creator",
                "links": { "instagram": "https://instagram.com/sfi0zy", "github": "https://github.com/sfi0zy", "website": null, "x": null } }],
  "license": "CC-BY-4.0",
  "license_url": "https://creativecommons.org/licenses/by/4.0/",
  "source_url": "https://github.com/sfi0zy/street-monochrome",
  "source_commit": "<sha>", "retrieved": "2026-11-26",
  "derived_from": [{ "name": "...", "license": "...", "source_url": "...", "changes": "resampled 64^3 -> 33^3" }],
  "copyright": "Copyright (c) 2026 Ivan Bogachev",
  "trademark_note": "…",
  "verified": true, "verified_by": "…", "notes": ""
}
```

Set a link to `null` when it hasn't been verified.

## What `presets validate` rejects

`validate` exits 0 only when every file passes. A preset is rejected for:

- a JSON or schema error, an unknown field, or `schema` other than 1
- an `id` that isn't `[a-z0-9-]+`, an empty name, or a duplicate id
- a value outside the ranges above
- `attribution.verified` not set to `true`
- a missing licence, or one outside `CC0-1.0`, `CC-BY-4.0`, `CC-BY-SA-4.0`, `MIT`
- a CC-BY licence with no author name
- a `CC-BY-SA-4.0` preset that isn't under `presets/cc-by-sa/`
- a word from `presets/trademark-words.txt` in the id or name (game, brand and film-stock names)
- a missing, unparseable or oversized LUT, an input space other than `srgb_display`, or a LUT path outside the folder
- a preset file over 64 KB

Third-party LUT provenance is in `presets/luts/NOTICE.md`.
