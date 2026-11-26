# P3 plan: dynamic apply (EXIF rules + CLIP)

Status: **proposal, waiting for the owner's OK.** Scope is SPEC §5 P3.

**Exit criterion:** a reason is emitted for every photo, and the owner reviews a reference shoot and records the % accepted without a manual fix. The owner sets the target; the v1 success bar in §3 is ≥80%.

## 1. What "auto look" does per photo

1. **Gather facts.**
   - EXIF: ISO, shutter, aperture, focal length, lens, flash, local hour, AF mode.
   - CLIP scene scores: the embedded 1616×1080 preview against a fixed set of scene prompts. The scores are cached in the index, so a re-run is instant.
2. **Pick a scene, or "none".** The top label must clear a score threshold **and** beat the second-best label by a margin. Otherwise the scene is `none`, and only EXIF rules apply. This fixes P0's "snow" on kites.
   - I'll also add "sky", "kite / flying object", "crowd at an event" and "flowers" as *absorbing* labels. They catch common scenes so they don't get forced into snow or beach.
   - Thresholds are tuned on the 259-photo shoot; the numbers will be recorded.
3. **Apply rules.**
   - Rules live in a data file, `presets/rules.json`, which you can edit and which is validated like presets.
   - Each rule has a condition on EXIF and/or scene, and an outcome: a preset, a strength, normalize tweaks, and a reason fragment.
   - The first matching rule picks the preset. Modifier rules (high ISO, flash, …) may then adjust strength or normalisation.
4. **Store the result:** preset, strength and **reason**, for example *"Golden Hour Boost 80% — sunset scene (0.31), 35 mm, ISO 100"*. It is shown in `status --json` and `look auto` output. It is the "why" chip from `research/ui-ux.md`.
5. **Manual choice wins.** Photos set with `look set` are marked `manual` and are skipped by `look auto`, unless you pass `--force`.

## 2. Proposed default mapping (data, editable; your call)

| Scene / condition | Preset | Normalize tweaks |
|---|---|---|
| sunset / golden hour | Golden Hour Boost 80% | Keep as-shot WB (no auto-WB nudge) |
| night city / neon | Night City | Target −1 EV, gain capped |
| snow | Clean Bright 70% | Target **+1.5 EV** (snow stays white) |
| beach | Clean Bright | Target +0.5 EV |
| landscape / sky | Vivid Landscape 70% | — |
| forest | Cool Negative 60% | WB nudge on, capped |
| portrait / people | Warm Negative 400 60% | — |
| street / city / crowd | Muted Slide 70% | — |
| indoor | True Natural | WB nudge **full** |
| food / flowers | Clean Bright 70% | — |
| none (no confident scene) | True Natural | — |

EXIF modifiers:
- ISO ≥ 3200: clarity and grain capped.
- Flash fired: as-shot WB.
- Exposure ≥ 1/15 s with ISO ≥ 1600 and no scene: treated as night.

## 3. Auto-normalize fixes, also in P3

These address what P0, P1 and the contact sheet showed:
- **Exposure cap:** today's rule (p99.5 ≤ 1.0) can only darken a frame with bright sky; the 210 mm kite shot came out dark. It becomes **p99.5 ≤ 4.0 (2 EV headroom) for the gain cap, keeping the ±2 EV clamp**. The sigmoid already rolls off values above 1.
- **WB assist** (`normalize.auto_wb: off | assist | full`, from research §2): a grey-edge estimate, blended 50% when it is close to as-shot. Sunset, neon and flash turn it off.
- **Golden goldens:** this changes every look slightly. The goldens are re-blessed **once**, with a before/after contact sheet for you, before anything is committed.

## 4. CLIP in the product

- **Text embeddings for the fixed prompts are precomputed** and shipped in the repo as about 30 KB of JSON. Users then need **only the vision model**, not the text model.
- **Vision model download is opt-in** (§5a #6). `rawflow models fetch clip` shows the size and asks, or `--yes` for scripts. It is stored in `~/Library/Application Support/rawflow/models/` and its hash is checked. Without it, `look auto` runs on EXIF rules only and says so in each reason.
- **Toolchain:** `ort` needs Rust ≥ 1.92. I'd pin the workspace to **Rust 1.95** with a `rust-toolchain.toml`, as `spikes/` already is. Your global default stays untouched.
- **Binary:** ONNX Runtime adds about 30 MB to `rawflow`. I'd make it a cargo feature, `clip`, on by default.

## 5. Review tooling, for the exit check

- **Review page:** `rawflow review --out review.html` writes a **local, offline HTML page**. It shows each photo (a 1024 px render of its auto look), its reason and a ✓/✗ toggle, with a live "% accepted" counter. A button copies the rejected ids. It stays a local file and nothing is uploaded, because it contains your photos.
- **Rendering it** needs the RAWs. I copy the 259 ARWs **read-only** from the card into a temp folder (≈6.3 GB, without JPGs), render, then **delete them**. About 45 GB is free.
- **Recording the result:** the % accepted and the rejected ids go into `docs/p3-exit-check.md`. Rejections feed the rule and threshold tuning, and you review again if needed.

## 6. Order of work

1. Index: `reason`, `look_source` (auto/manual) and a `scene_scores` table. `look set` marks photos manual.
2. CLIP in core behind the `clip` feature, precomputed text embeddings, `models fetch` with size, consent and hash.
3. Scene picking with threshold and margin, tuned on the 259 previews. Spot-check numbers go into `docs/p3-scenes.md`.
4. Rules file + validator + engine, `look auto [ids…|--all] [--no-clip] [--force]`. Reasons for every photo (test: no photo without a reason).
5. Auto-exposure cap + WB assist, re-bless the goldens, before/after contact sheet for you.
6. `rawflow review`, the review on the 259-photo shoot, recording % accepted, tuning, done.

## 7. Needs from you

- **OK on this plan**, especially:
  - the scene→preset table (§2)
  - the exposure-cap change (§3)
  - the 1.95 toolchain pin (§4)
- **Model source** (this changes a P0 choice, so I'm asking):
  - **A (recommended):** `Xenova/clip-vit-base-patch32`. This is OpenAI's CLIP ViT-B/32; the model card and the original weights are MIT. It is already hosted, with quantized vision models of about 90–150 MB. No hosting work for you.
  - **B:** keep P0's LAION ViT-B-32 (MIT). No pre-converted copy exists, so **you** would have to publish our converted ONNX somewhere (a GitHub release or a Hugging Face repo) for users to download.
- **The review:** about 20–30 minutes of ✓/✗ on 259 photos, plus your target % (the spec suggests ≥80%).
- **Disk:** about 6.3 GB temporarily during the review, plus about 150 MB for the model.
