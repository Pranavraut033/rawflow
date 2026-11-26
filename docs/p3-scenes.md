# P3: scene detection and auto look, measured 2026-11-26

- **Shoot:** the owner's 12–13 Sep 2026 A6100 shoot, 259 ARWs (copied read-only from the card into a temp folder).
- **Machine:** M1 Pro, CPU only.
- **Model:** `Xenova/clip-vit-base-patch32` at revision `6b7c523`, `vision_model_quantized.onnx` (89 MB, MIT). The 14 scene prompts come from `presets/scenes.json`, with text embeddings precomputed.

## Speed

| Step | Time |
|---|---|
| `models fetch clip --yes` (89 MB download + BLAKE3 check) | 2 s on this connection |
| `look auto`, first run (preview extraction + CLIP + rules for 259 photos) | 27–35 s |
| Re-runs (scores cached in the index) | 16 s |
| `look auto --no-clip` (rules only) | 15 s |
| `review` (259 renders at 1024 px, 3 jobs) | 332 s |

## Scene picks (min probability 0.35, margin 0.10)

| Scene | Photos |
|---|---|
| kite | 65 |
| people | 41 |
| flowers | 35 |
| none | 31 |
| street | 28 |
| crowd | 27 |
| landscape | 23 |
| indoor | 8 |
| sky | 1 |

- **No more false scenes:** no snow, beach, sunset or night picks in this daytime kite and town shoot. P0's forced top-1 had called 12 photos "snow" and 10 "beach".
- **Spot-checked by eye on per-scene thumbnail sheets:**
  - kite: all kites or people under kites
  - people: train selfies, group shots, portraits
  - indoor: train interiors and a covered terrace
  - street: houses and cobbled streets
  - none: mostly people by the river or in parks, where the scores were close
- **Bug found and fixed:** the embedded preview is stored unrotated. Portrait frames reached CLIP sideways, and sideways frames were labelled "indoor". Previews are now rotated by EXIF before scoring, and the cache key was bumped (`upright-v2`).

## Looks chosen

| Preset | Photos |
|---|---|
| Vivid Landscape | 89 |
| Muted Slide | 55 |
| Warm Negative 400 | 41 |
| True Natural | 39 |
| Clean Bright | 35 |

Every photo has a reason (0 without one).

## Auto-normalize changes (before/after sheet: `out/p3/before-after.jpg`, not committed)

- **Exposure cap:** p99.5 ≤ 4.0 instead of ≤ 1.0. The river and selfie shots are no longer forced dark. DSC01465 (kite, grey sky) only gets +0.2 EV, because its median is already near mid-grey.
- **WB assist (grey-edge):** "full" correction turned a teal-walled room cyan (DSC01406). Full is now limited to about ±20%, and indoor scenes use **assist** (a half correction, only applied when the estimated cast is mild).
