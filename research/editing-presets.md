# Editing pipeline and initial preset library: research (2026-11-26)

Scope: a Tauri 2 / Rust desktop RAW editor (MIT) that decodes with LibRaw. Pages were accessed 2026-11-26. If a fact is not cited, it is my own engineering recommendation and is labelled that way.

---

## 1. Pipeline recommendation (step order)

1. **Preview path.** Extract the embedded JPEG with `unpack_thumb()` and `dcraw_make_mem_thumb()`. Use it for the culling grid and as the input to CLIP scene detection. LibRaw's sample calls the functions in that order ([mem_image_sample.cpp](https://sources.debian.org/src/libraw/0.21.5b-1/samples/mem_image_sample.cpp)). `unpack_thumb()` returns the largest thumbnail and `unpack_thumb_ex(i)` returns the i-th ([LibRaw Changelog](https://sources.debian.org/data/main/d/darktable/5.0.1-2/src/external/LibRaw/Changelog.txt)). I did not verify the size of the A6100 ARW preview. Check `imgdata.thumbnail` on real files.
2. **Decode to linear, scene-referred 16-bit RGB.** Settings are in section 3. Use `half_size` for interactive previews and full size for export ([LibRaw datastruct](https://www.libraw.org/docs/API-datastruct-eng.html)).
3. **White balance.** Start from the camera's as-shot multipliers. You can optionally correct them toward an estimator such as grey-world or grey-edge (section 2), then apply the result through `user_mul` or in your own linear stage.
4. **Exposure normalize.** Apply a scalar gain in linear space (percentile or mid-grey targeting, section 2), with highlight reconstruction before or alongside it.
5. **Preset scene-referred adjustments.** These are exposure offset, WB shift, saturation/vibrance and HSL, all applied in linear working space (recommendation).
6. **Tone map** with one curve only: sigmoid or AgX. darktable says to use exactly one display transform ([darktable sigmoid](https://docs.darktable.org/usermanual/4.8/en/module-reference/processing-modules/sigmoid/), [darktable AgX](https://docs.darktable.org/usermanual/development/en/module-reference/processing-modules/agx/)).
7. **Encode to display (sRGB/Rec.709 gamma), then apply the creative .cube LUT** with a strength blend. darktable places lut 3D after filmic by default and notes that "Cube files are usually related to Rec. 709" ([darktable lut 3D](https://docs.darktable.org/usermanual/stable/en/module-reference/processing-modules/lut-3d/)).
8. **Display-referred finishing.** This covers grain, vignette, clarity and the light per-photo fixes.
9. **Export** as 8-bit sRGB JPEG.

Rationale: auto-normalize runs before the look, so the same LUT receives similar input on every photo. That is what lets one preset behave consistently across 300 RAWs. darktable's exposure automatic mode is designed for exactly this kind of batch use: it is "particularly useful for automatically altering a large number of images to have the same exposure" ([darktable exposure](https://docs.darktable.org/usermanual/stable/en/module-reference/processing-modules/exposure/)).

---

## 2. Auto-normalize method

**Exposure**
- **Primary method: percentile to target.** darktable's automatic exposure "computes the exposure shift needed to move a chosen percentile to a chosen target level", with the target set in EV relative to the white point ([darktable exposure](https://docs.darktable.org/usermanual/stable/en/module-reference/processing-modules/exposure/)).
- **Suggested v1 values (my own, not sourced):**
  - Compute luminance on a downsampled linear image and exclude clipped pixels.
  - Set gain so that the median, or a log-average, lands at about 0.18 linear (scene mid-grey).
  - Clamp the result to ±2 EV.
  - Also cap gain so that the 99.5th percentile does not exceed about 1.0 before the tone map.
- **Log-average alternative.** Unreal's histogram auto-exposure takes the average of a log-luminance histogram, treats it as mid-grey, and discards outlier bins ([Unreal 4.25 blog](https://www.unrealengine.com/en-US/tech-blog/how-epic-games-is-handling-auto-exposure-in-4-25)).
- **Avoid LibRaw's own auto-brighten** (`no_auto_bright=0`, `auto_bright_thr` default 1% clipped). It runs on the output histogram and you do not control it. Set `no_auto_bright=1` and do exposure yourself ([LibRaw datastruct](https://www.libraw.org/docs/API-datastruct-eng.html)).

**White balance**
- **Baseline: camera as-shot** (`use_camera_wb=1`). If the camera multipliers are missing, LibRaw falls back to auto or daylight WB ([LibRaw datastruct](https://www.libraw.org/docs/API-datastruct-eng.html)).
- **Estimators** all fit a single framework (Minkowski norm and derivative order):
  - Grey-world assumes the average reflectance is achromatic.
  - White-patch (max-RGB) assumes the maximum response comes from a white surface.
  - Grey-edge assumes the average edge difference is achromatic.
  - Sources: [van de Weijer, Gevers, Gijsenij 2007](https://thoth.inrialpes.fr/people/vandeweijer/papers/ColorConstancyIP.pdf) and [Gijsenij et al. JOSA 2009](https://ivi.fnwi.uva.nl/isis/publications/2009/GijsenijJOSA2009/GijsenijJOSA2009.pdf).
- **LibRaw also offers grey-world** (`use_auto_wb`, "averaging over the entire image") ([LibRaw datastruct](https://www.libraw.org/docs/API-datastruct-eng.html)).
- **v1 recommendation (my own, not sourced):**
  - Use as-shot WB.
  - Compute a grey-edge estimate.
  - Apply it only when it differs from as-shot by less than a threshold, blended at about 50%.
  - Otherwise keep as-shot.
  - Make the auto-correction per-preset toggleable: "golden hour" presets should keep the warmth.

**Failure modes**
| Scene | Exposure failure | WB failure | Mitigation (recommendation) |
|---|---|---|---|
| Snow / beach | Mid-grey targeting renders snow grey and underexposed. Photographers add +2 to 3 EV in sun ([Canon](https://www.usa.canon.com/learning/training-articles/training-articles-list/photographing-snow), [Photography Life](https://photographylife.com/what-is-middle-gray)) | White-patch is fine; grey-world goes blue or neutral | CLIP "snow" tag raises the target by +1.5 EV |
| Sunset / golden hour | Silhouettes get lifted | Grey-world and grey-edge neutralize the warm cast the user wanted | CLIP "sunset" tag disables the WB correction and keeps as-shot |
| Night / neon | Gain is driven by a few lights, or the dark sky is lifted into noise | Mixed sources, so no single illuminant fits | Lower the target (−1 EV), cap the gain, keep as-shot WB |
| Dominant colour (forest, stage) | Mostly fine | Grey-world fails on a single-colour scene, a known limit of its assumption ([van de Weijer 2007](https://thoth.inrialpes.fr/people/vandeweijer/papers/ColorConstancyIP.pdf)) | Prefer grey-edge and cap the correction |

---

## 3. LibRaw settings

All field names below are from the [LibRaw datastruct docs](https://www.libraw.org/docs/API-datastruct-eng.html).

| Field | Meaning (per docs) | Export setting | Preview setting |
|---|---|---|---|
| `output_bps` | 8 or 16 bit | 16 | 16 (or 8 for speed) |
| `gamm[0], gamm[1]` | Gamma curve; default is BT.709; sRGB is `1/2.4, 12.92` | `1.0, 1.0` for linear output (common practice, **not stated in docs**; verify) | same |
| `no_auto_bright` | Disables histogram auto-brighten | 1 | 1 |
| `output_color` | 0 raw, 1 sRGB, 2 Adobe, 3 Wide, 4 ProPhoto, 5 XYZ, 6 ACES, 7 DCI-P3, 8 Rec.2020 | 4 (ProPhoto) or 8 (Rec.2020) linear as working space, converted to sRGB at the end | 1 is acceptable |
| `highlight` | 0 clip, 1 unclip, 2 blend, 3–9 rebuild | 2 (blend) as default. Try 3–5 for bright skies, which is slower | 0 or 2 |
| `user_qual` | 0 linear, 3 AHD, 4 DCB, … | 3 (AHD) or 4 (DCB) for the Bayer A6100 | 0, or use `half_size` |
| `half_size` | 50% output, skips demosaic | 0 | 1 |
| `use_camera_wb` / `use_auto_wb` / `user_mul` | As-shot, grey-world, or manual multipliers | `use_camera_wb=1`, then override via `user_mul` | same |
| `bright` | Brightness multiplier (1.0 default) | 1.0; apply exposure in your own code | 1.0 |

Unverified: whether the `rsraw` and `libraw-rs` crates expose every field above, particularly `gamm` and `user_mul`. Check their bindings before committing to either crate.

---

## 4. LUT handling

- **Format.** A `.cube` file declares `LUT_3D_SIZE N`, and `DOMAIN_MIN` / `DOMAIN_MAX` default to 0 and 1 ([AgX LUT format reference](https://zhjngli.github.io/AgX/reference/concepts/lut-format.html)). Some applications, such as Resolve, reportedly ignore the DOMAIN keywords ([FFmpeg ticket 10431](https://fftrac-bg.ffmpeg.org/ticket/10431)). I could not retrieve Adobe's spec PDF, so these points rest on secondary sources.
- **Expected input.** Photo and creative `.cube` LUTs are usually display-referred Rec.709/sRGB ([darktable lut 3D](https://docs.darktable.org/usermanual/stable/en/module-reference/processing-modules/lut-3d/)). Camera "log" LUTs instead expect log input and belong early in the pipeline, between demosaic and the input profile (same source). v1 should accept only display-referred LUTs. Add a `lut.input_space` field so log LUTs can be supported later.
- **HaldCLUT.** The RawTherapee and G'MIC collections ship as HaldCLUT PNGs, and G'MIC also offers `.cube` zips ([G'MIC color presets](https://gmic.eu/color_presets/)). Convert HaldCLUTs to `.cube` at import time.
- **Interpolation.** darktable offers tetrahedral (its default), trilinear and pyramid ([darktable lut 3D](https://docs.darktable.org/usermanual/stable/en/module-reference/processing-modules/lut-3d/)). Use tetrahedral.
- **Strength slider.** Compute `out = mix(in, LUT(in), strength)` in the same display-encoded space. 0 gives the original and 1 gives the full LUT ([OpenRV-web LUT docs](https://lifeart.github.io/openrv-web/docs/color/lut.html)). This cannot be stored in the LUT file itself; it has to happen in code ([Shotcut forum](https://forum.shotcut.org/t/lut-intensity-or-opacity-strength/10519)). The CLIP and EXIF rules can then modulate strength per photo.

**Tone mapping (keep it simple)**
- **Sigmoid.** It pivots on mid-grey and has contrast and skew controls, and contrast does not move mid-grey. Its preserve-hue option avoids "yellow sunsets or cyan skies" ([darktable sigmoid](https://docs.darktable.org/usermanual/4.8/en/module-reference/processing-modules/sigmoid/)).
- **AgX** is derived from Blender's display transform (Sobotka, Eary_Chow, et al.) and tone-maps in a custom primaries space ([darktable AgX](https://docs.darktable.org/usermanual/development/en/module-reference/processing-modules/agx/)).
- **Recommendation for v1:** a sigmoid with `contrast` and `skew` exposed, plus a hue-preservation constant of about 0.5–0.7. AgX can come in v2.

---

## 5. Preset JSON v1 fields

This list is my own recommendation, kept deliberately minimal. Parameters marked (scene) apply before the tone map; parameters marked (display) apply after it.

```json
{
  "schema": 1, "id": "golden-coast", "name": "Golden Coast", "version": "1.0.0",
  "normalize": {"exposure_target_ev": 0.0, "auto_wb": "assist|off|full"},
  "adjust": {
    "exposure_ev": 0.0, "temp_shift": 0, "tint_shift": 0,
    "contrast": 0, "skew": 0, "highlights": 0, "shadows": 0,
    "blacks": 0, "whites": 0,
    "saturation": 0, "vibrance": 0,
    "hsl": {"orange": {"h":0,"s":0,"l":0}, "blue": {"h":0,"s":0,"l":0}},
    "split_tone": {"shadow_hue":0,"shadow_sat":0,"highlight_hue":0,"highlight_sat":0,"balance":0},
    "fade": 0, "clarity": 0, "grain": {"amount":0,"size":1}, "vignette": 0,
    "monochrome": false
  },
  "lut": {"file": "luts/x.cube", "input_space": "srgb_display", "strength": 0.8},
  "rules": [{"if": {"clip": "sunset"}, "then": {"lut.strength": 0.6, "normalize.auto_wb": "off"}}],
  "attribution": { }
}
```

Ranges (recommendation): sliders run from −100 to 100, and `exposure_ev` from −3 to 3. The field set roughly mirrors the Lightroom basic panel, so that a future XMP importer has something to map into.

---

## 6. Initial preset list (with recipe sketches)

**Status of the recipes.** The values are my starting points and are not sourced. Tune them on real A6100 files.

**Trend evidence.**
- Film looks, "true-to-life" colour and cinematic grading are the recurring 2026 themes. These come from vendor blogs, which have a commercial interest ([Imagen](https://imagen-ai.com/post/best-lightroom-presets-professional-photographers/), [Lou & Marks 2026](https://loumarkspresets.com/blogs/lightroom/2026-photo-editing-trends-for-photographers), [FilterPixel 2026](https://filterpixel.com/blog/trending-photo-editing-styles-of-2026-the-complete-guide-to-photography-edits)).
- Teal-orange is cited as popular ([ON1](https://www.on1.com/blog/photo-editing-styles/)).
- I found no evidence of a "GTA 6 look" trend among photo presets. Coverage is about the game's own lighting and photo mode ([TechRadar](https://www.techradar.com/gaming/gta-6-players-hail-the-games-photo-mode-as-a-cinematography-simulator-pro-lighting-tools-help-capture-its-graphically-beautiful-world), [GamesRadar](https://www.gamesradar.com/games/grand-theft-auto/yes-its-okay-to-get-very-excited-about-a-small-new-look-at-gta-6s-stunning-vice-city/)).

**Naming.** Use only generic names. "GTA", "Vice City", "Portra" and "Fuji" are third-party trademarks. G'MIC ships film names only with a non-affiliation and fair-use disclaimer ([G'MIC](https://gmic.eu/color_presets/)). A safer route is descriptive naming, for example "Warm Negative 400".

| # | Shipped name | Inspiration | Recipe sketch |
|---|---|---|---|
| 1 | Neon Coast | Vice-City neon sunset | temp +15, tint +10 (magenta); split tone shadows 280° (violet) sat 25, highlights 30° (orange) sat 35; vibrance +25; orange sat +15; blue hue −10 toward cyan; contrast +15; sigmoid skew −0.1; CLIP "sunset/city-night" raises strength |
| 2 | Teal & Amber | Cinematic teal-orange | split tone shadows 190° sat 30, highlights 35° sat 25; orange lum +10; blue/aqua sat +10, hue toward teal; contrast +20; sat −5 |
| 3 | Warm Negative 400 | Portra-like | contrast −10; fade +10; temp +5; orange hue +3 and sat −5 (skin); green sat −15; highlights −20; grain 15. Or a CC-BY-SA film LUT at 0.7 (section 7) |
| 4 | Cool Negative | Fuji 400H/Pro-like | tint −5 (green); greens hue toward teal; shadows lifted +10; sat −10; highlights soft −25 |
| 5 | Classic Chrome-ish | Muted slide | sat −20; contrast +15; blue sat −15; red hue +5; shadows deep (blacks −10) |
| 6 | Velvet Slide | Velvia-like landscape | vibrance +30; contrast +25; blue/green sat +15; whites −10 |
| 7 | Moody Dark | Moody | exposure −0.5; blacks +15 (fade); highlights −30; sat −25; green hue toward olive, green lum −20; split shadows 200° sat 10 |
| 8 | Clean Bright | Airy / true-to-life | exposure target +0.5; contrast −10; shadows +25; sat −5; vibrance +10; WB assist "full" |
| 9 | True Natural | Neutral baseline | normalize only; sigmoid default; no LUT. Useful for testing |
| 10 | Mono Classic | B&W | monochrome; channel weights R .35 G .5 B .15; contrast +20; grain 20 |
| 11 | Mono Hi-Con Street | Street B&W | monochrome; contrast +40; blacks −15; clarity +20; vignette −15. Or the CC-BY street-monochrome LUT (section 7) |
| 12 | Golden Hour Boost | Sunset portraits | auto WB off; temp +10; orange sat +10 lum +5; highlights −20 |
| 13 | Faded Retro | Y2K / disposable | fade +25; contrast −15; tint +5; sat −10; grain 30; vignette −20 |
| 14 | Night City | Night neon | normalize target −1 EV; highlights −40; blue hue toward cyan; magenta sat +15; contrast +10 |

---

## 7. Redistributable preset sources

### A. Verified redistributable (licence read at the author's own repository)

| Name | Author | Links | Licence (SPDX) | Source | Format | Notes |
|---|---|---|---|---|---|---|
| t3mujinpack (51 film emulations) | João Almeida ("started by") | site joaoalmeidaphotography.com, project t3mujinpack.github.io; X/IG handles unknown | MIT (`LICENSE.txt`) | [github.com/t3mujin/t3mujinpack](https://github.com/t3mujin/t3mujinpack) | `.dtstyle`, plus a `haldcluts` folder (contents not inspected) | `.dtstyle` stores darktable module parameter blobs, so it does not translate directly; use it as a reference only. Check what the `haldcluts` folder actually holds and where it came from. Film names are trademarks |
| Street Monochrome | Ivan Bogachev | Instagram [@sfi0zy](https://instagram.com/sfi0zy) | CC-BY-4.0 | [github.com/sfi0zy/street-monochrome](https://github.com/sfi0zy/street-monochrome) | `.dtstyle` and LUT files | Attribution required; compatible with MIT bundling as a separately licensed asset |

### B. Licence stated by an aggregator; upstream unconfirmed

| Name | Author | Licence claimed | Source | Format | Notes |
|---|---|---|---|---|---|
| HaldCLUT Presets (film: B&W, instant, negative, slide; PictureFX; print) | Pat David (films), Marc Roovers (PictureFX), Juan Melara (print) | CC-BY-SA-4.0, stated in the README | [NatronGitHub/clut](https://github.com/NatronGitHub/clut) (fork: [cyangraphics/clut](https://github.com/cyangraphics/clut)) | HaldCLUT | The PictureFX thread shows only per-project permission ("kindly accepted that I add his CLUTs into G'MIC"), not a licence ([pixls](https://discuss.pixls.us/t/picturefx-a-free-haldclut-set/1950)). Pat David's blog is CC-BY-SA-4.0 site-wide, but no LUT-specific licence is stated ([patdavid.net](https://patdavid.net/2015/03/film-emulation-in-rawtherapee/)). His handle may be `@patdavid`; this is inferred from a share link only. Treat as likely CC-BY-SA, pending confirmation |
| RawTherapee Film Simulation Collection | Pat David, others | Unverified. I could not reach RawPedia (404), and the distro READMEs I found state no licence ([Salix README](https://download.salixos.org/sbo/15.0/graphics/rawtherapee-haldclut/README)). A converted .cube pack claims CC-BY-SA-4.0 ([lavky](https://lavky.com/handmade/visual-arts/luts/?product=VR243296)) | rawtherapee.com download | HaldCLUT | Check the LICENSE file inside the zip before bundling |

### C. Free, but licence unclear: link out only

| Name | Author | Why unclear | Source |
|---|---|---|---|
| G'MIC colour preset packs (Kyler Holland, Ohad Peretz, Eric Ellerbrock, EditingCorp, Berat, J.T. Semple, etc.) | Various | Only the sample photos (CC-BY-SA-2.0) and the G'MIC software (CeCILL) carry licences; no CLUT licence is stated | [gmic.eu/color_presets](https://gmic.eu/color_presets/) |
| PIXLS.US colour LUTs | PIXLS.US contributors | The thread states intent ("free", "open-source pack") but names no licence | [pixls thread](https://discuss.pixls.us/t/help-to-create-a-set-of-pixls-us-color-luts/14422) |
| PictureFX | Marc Roovers | Permission granted per project; no licence | [digicrea.be](http://www.digicrea.be/haldclut-set-style-a-la-nik-software/) |
| Q-DDL 800+ LUTs | Q-DDL | CC-BY-4.0 is claimed only by a secondary article (2020); the primary domain is unreachable | [CGPress](https://cgpress.org/archives/800-free-luts.html) |
| lucasbuick/Film-Luts | unknown | A search snippet claims MIT, but the repo returned 404 and it may repackage G'MIC LUTs | unverifiable |
| dtstyle.net | Various | No terms found | n/a |
| Spectral Film LUT (generator tool, MIT) | JanLohse | The tool is MIT; whether it ships LUTs is unclear. You could generate your own LUTs with it | [GitHub](https://github.com/JanLohse/spectral_film_lut) |

### D. Paid

Mastin Labs and RNI are paid film-look preset vendors ([Imagen](https://imagen-ai.com/post/best-lightroom-presets-professional-photographers/)).

### Famous photographers

I found no well-known photographer who has released presets under an open licence.

### Lightroom XMP translation

The basic `crs:` parameters (exposure, contrast, HSL, split toning, tone curve) can be approximately mapped onto the section 5 fields. darktable's importer handled crop, exposure, blacks, vignette, clarity, tone curve, HSL, split-toning and grain in 3.6, and its documentation says results will never be identical ([darktable sidecar import 3.6](https://docs.darktable.org/usermanual/3.6/en/overview/sidecar-files/sidecar-import/), [stable](https://docs.darktable.org/usermanual/stable/en/overview/sidecar-files/sidecar-import/)). Camera profiles and Adobe's process-version maths are not reproducible.

---

## 8. Attribution schema

This schema is my own recommendation.

```json
"attribution": {
  "authors": [{"name": "Ivan Bogachev", "role": "creator",
               "links": {"website": null, "x": null, "instagram": "https://instagram.com/sfi0zy", "github": "https://github.com/sfi0zy"}}],
  "license": "CC-BY-4.0",
  "license_url": "https://creativecommons.org/licenses/by/4.0/",
  "source_url": "https://github.com/sfi0zy/street-monochrome",
  "source_commit": "<sha>", "retrieved": "2026-11-26",
  "derived_from": [{"name": "...", "license": "...", "source_url": "...", "changes": "converted HaldCLUT→cube 33³; renamed"}],
  "copyright": "Copyright (c) 2026 Ivan Bogachev",
  "trademark_note": "Film names indicate inspiration only; no affiliation.",
  "verified": true, "verified_by": "...", "notes": ""
}
```

Use SPDX identifiers (`MIT`, `CC-BY-4.0`, `CC-BY-SA-4.0`, `CC0-1.0`, or `LicenseRef-Unknown`). CI should reject any bundled asset whose `verified` field is false.

---

## 9. Risks / open questions

1. **ShareAlike.** CC-BY-SA LUTs, including `.cube` conversions of them, remain CC-BY-SA. Keep them in a separate `assets/luts-cc-by-sa/` directory with their own LICENSE, or offer them as an on-demand download. The MIT licence covers code only.
2. **RawTherapee and Pat David licence.** This is unconfirmed from a primary source. Email the authors or open the zip's README before shipping.
3. **Trademarks.** "GTA 6", "Vice City", film stock names and "Fuji" simulation names should not appear in preset names ([G'MIC disclaimer](https://gmic.eu/color_presets/)).
4. **Unverified technical points:** linear output via `gamm={1,1}`, the A6100 thumbnail resolution, `rsraw`/`libraw-rs` parameter coverage, and the Adobe `.cube` spec text.
5. **LUT input mismatch.** Third-party LUTs expect a particular tone curve; most were built on top of Lightroom or Resolve output. Results after our sigmoid will differ, so default strength to about 0.7.
6. **Auto-WB on intentional casts.** Rules keyed on CLIP tags (sunset, neon, stage) must be able to turn the correction off. Measure the CLIP false-positive rate on real shoots.
7. **Trend claims** rest on vendor blogs from 2025–2026 and may be outdated. I could not confirm the GTA 6 photo-look trend or whether the game has been released.
