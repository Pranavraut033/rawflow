# rawflow v2 — Guidance text (English)

> Companion of `docs/v2/specs/S12-guidance.md` (§2.1, §3.1). Phase 3 converts these tables one to one into
> `app/src/text/en.json` (top level `text_v` 1); the keys are the same. Columns marked "documentation" are not
> converted. Rules: the label is the standard term (blueprint §3.2a item 4); each
> sentence is one sentence of at most 20 words; one example each. The help line shows
> `label: sentence Example: example`. `push` is the pair of values the "?" before/after renders use (S12 §2.1);
> "with" names the companion value used only when the document's resolved value of that field is 0.

## Light

| key | label | sentence | example | push |
|---|---|---|---|---|
| `auto` | Auto | picks a preset and a strength for this photo from what it shows and the camera settings. | a snowy scene gets a bright preset so the snow stays white. | none: no "?"; its explanation is "Why this look" (S10) |
| `basic.exposure_ev` | Exposure | makes the whole photo brighter or darker, like letting in more or less light. | a dark indoor photo looks like daytime when you drag right. | `[-1.5, 1.5]` |
| `basic.contrast` | Contrast | makes the gap between the dark and bright parts bigger or smaller. | a flat, foggy-looking photo gets more punch when you drag right. | `[-60, 60]` |
| `basic.highlights` | Highlights | brings back detail in the brightest parts. | a white sky turns blue again when you drag left. | `[-80, 80]` |
| `basic.shadows` | Shadows | brightens or darkens the dark parts without touching the bright ones. | a face in the shade becomes visible when you drag right. | `[-80, 80]` |
| `basic.whites` | Whites | sets how bright the very brightest points of the photo get. | a dull snow scene looks crisp when you drag right. | `[-80, 80]` |
| `basic.blacks` | Blacks | sets how dark the very darkest points of the photo get. | a washed-out photo gains deep blacks when you drag left. | `[-80, 80]` |
| `basic.skew` | Midtone balance | moves the middle tones toward darker or brighter, leaving the ends alone. | a grey-looking portrait gets lighter skin when you drag right. | `[-80, 80]` |
| `curve` | Tone curve | changes brightness by bending a line from dark (left) to bright (right); red, green and blue have one too. | a gentle S shape gives deeper shadows and brighter highlights. | `curve.luma`: `[[[0,0],[0.25,0.32],[0.75,0.68],[1,1]], [[0,0],[0.25,0.18],[0.75,0.82],[1,1]]]` |

## Colour

| key | label | sentence | example | push |
|---|---|---|---|---|
| `basic.temp` | Temperature | makes the colours warmer (more yellow) or cooler (more blue). | an orange photo taken under house lights looks natural when you drag left. | `[-60, 60]` |
| `basic.vibrance` | Vibrance | boosts dull colours more than strong ones, so skin stays natural. | a grey-blue sky turns bluer while faces stay the same. | `[-80, 80]` |
| `basic.tint` | Tint | shifts the colours toward green or toward magenta. | a green cast from office lights goes away when you drag right. | `[-60, 60]` |
| `basic.wb_preset` | White balance | sets the kind of light the photo was taken in; works on RAW files only. | choose Tungsten for a photo taken under warm house lights. | `["tungsten", "shade"]` |
| `wb_picker` (writes `basic.wb_pick`) | White balance picker | click something that should be grey or white, and the colours are corrected around it. | click a white wall and a yellow cast disappears. | `[[0.8, 1.25], [1.25, 0.8]]` |
| `basic.saturation` | Saturation | makes every colour stronger or weaker by the same amount. | drag fully left and the photo turns black and white. | `[-80, 80]` |
| `basic.hsl` | HSL | changes the hue, saturation or brightness of one colour range, such as only the blues. | make a blue sky deeper without changing skin. | `[-60, 60]` on the open tab's field (`.h`, `.s` or `.l`) of all eight hues |
| `basic.split_tone` | Colour grading | adds a colour of its own to the shadows, the midtones and the highlights. | blue shadows with warm highlights give a film look. | `[{"shadow_hue":220,"shadow_sat":40,"highlight_hue":40,"highlight_sat":40}, {"shadow_hue":40,"shadow_sat":40,"highlight_hue":220,"highlight_sat":40}]` |
| `basic.monochrome` | Black and white | turns the photo into black and white. | a busy, colourful street becomes a calm, graphic picture. | `[false, true]` |

HSL tab sentences (no `push`; the "?" uses the `basic.hsl` row):

| key | label | sentence | example |
|---|---|---|---|
| `basic.hsl.tab_hue` | Hue | shifts one colour toward its neighbours, such as green toward yellow. | move green toward yellow for autumn-looking leaves. |
| `basic.hsl.tab_saturation` | Saturation | makes one colour stronger or weaker and leaves the others alone. | tone down a bright red shirt that pulls the eye. |
| `basic.hsl.tab_luminance` | Luminance | makes one colour brighter or darker and leaves the others alone. | darken the blue of the sky so white clouds stand out. |

## Detail

| key | label | sentence | example | push |
|---|---|---|---|---|
| `detail.sharpen.amount` | Sharpening amount | makes edges and fine detail look crisper. | eyelashes and leaf edges look sharper at 1:1 when you drag right. | `[0, 100]` |
| `detail.sharpen.radius` | Sharpening radius | sets how thick the sharpened edges are: small for fine detail, large for soft detail. | use a small radius for hair and a large one for a misty landscape. | `[0.5, 3.0]`, with `detail.sharpen.amount` 80 |
| `detail.sharpen.masking` | Sharpening masking | limits sharpening to clear edges, so smooth areas like sky and skin stay smooth. | a portrait keeps soft skin but sharp eyes when you drag right. | `[0, 90]`, with `detail.sharpen.amount` 80 |
| `detail.nr.luma` | Noise reduction, luminance | smooths the grainy speckle you see in dark or high-ISO photos. | a night photo taken at ISO 6400 looks cleaner when you drag right. | `[0, 80]` |
| `detail.nr.color` | Noise reduction, colour | removes the coloured blotches that appear in dark areas. | red and green specks in a night sky turn plain dark. | `[0, 80]` |
| `detail.nr.detail` | Noise reduction, detail | keeps more of the finest texture while noise reduction works. | skin and fabric keep their fine texture when you drag right. | `[0, 100]`, with `detail.nr.luma` 60 |
| `detail.clarity` | Clarity | adds or removes punch in mid-sized detail and texture. | clouds and rock texture stand out when you drag right. | `[-80, 80]` |
| `detail.dehaze` | Dehaze | cuts through haze and mist by bringing back contrast and colour. | a misty mountain view looks clearer when you drag right. | `[0, 80]` |

## Effects

| key | label | sentence | example | push |
|---|---|---|---|---|
| `effects.vignette` | Vignette | darkens or lightens the corners of the photo. | darker corners draw the eye to a subject in the middle. | `[-80, 80]` |
| `effects.grain.amount` | Grain amount | adds film-like grain on top of the photo. | a clean digital photo looks as if it was shot on film. | `[0, 80]` |
| `effects.grain.size` | Grain size | sets how big the grain specks are. | large grain looks like old, fast film. | `[0.5, 4.0]`, with `effects.grain.amount` 60 |
| `effects.fade` | Fade | lifts the darkest parts toward grey for a soft, faded look. | a photo looks like an old print when you drag right. | `[0, 80]` |

## Geometry

| key | label | sentence | example | push |
|---|---|---|---|---|
| `geometry.crop` | Crop | cuts away the edges to improve the framing or change the shape. | crop to 1:1 for a square post on social media. | `[[0,0,1,1], [0.2,0.2,0.6,0.6]]` |
| `geometry.rotate` | Rotate | turns the photo a quarter turn left or right. | fix a portrait photo that shows up lying on its side. | `[270, 90]` |
| `geometry.flip_h` | Flip horizontal | mirrors the photo from left to right. | text in a mirror selfie reads the right way round. | `[false, true]` |
| `geometry.flip_v` | Flip vertical | mirrors the photo from top to bottom. | turn a photo of a lake reflection the right way up. | `[false, true]` |
| `geometry.straighten` | Straighten | tilts the photo by a small angle to make it level. | a tilted horizon at the beach becomes level. | `[-10, 10]` |

## Optics

| key | label | sentence | example | push |
|---|---|---|---|---|
| `optics.distortion` | Distortion correction | corrects the bending that wide lenses add to straight lines. | a door frame that bows outward becomes straight. | `[false, true]` |
| `optics.distortion_amount` | Manual distortion | straightens bent lines by hand, for lenses the camera does not correct. | drag right when a wall bulges outward, left when it bends inward. Crop after it: the picture moves under the crop. | `[-60, 60]` |

## Presets panel

| key | label | sentence | example | push |
|---|---|---|---|---|
| `strength` | Strength | sets how strongly the chosen preset is applied, from none to extra strong. | at 50 % a bold preset becomes a gentle one. | `[0.25, 1.5]` |

## Tips (`tip.*`)

One line each, with "Don't show again" (`tip.dont_show_again`) and, when the named control is hidden, "Show it"
(`tip.show_it`). Only `text` is converted. The trigger column is documentation that is not converted: triggers live
in code (S12 §2.1 item 4), on the S03 luma histogram of the current document (`N` = sum of `luma`) and S04 metadata;
S12 §2.1 gives order and caps.

| id | trigger (documentation, not converted) | text |
|---|---|---|
| `tip.highlights_clipped` | `200 × luma[255] > N` | The brightest parts have lost their detail; try Light › Highlights, dragged left. |
| `tip.shadows_clipped` | `200 × luma[0] > N` | The darkest parts have lost their detail; try Light › Shadows, dragged right. |
| `tip.dark_photo` | median bin `b` (smallest `b` with `2 × (luma[0] + … + luma[b]) ≥ N`) has `b ≤ 50` | This photo looks dark; try Light › Exposure, dragged right. |
| `tip.high_iso_noise` | EXIF ISO ≥ 3200 and the document's resolved `detail.nr.luma` is 0 | This photo was taken at high ISO; try Detail › More › Noise reduction, luminance. |
| `tip.dont_show_again` | — (button) | Don't show again |
| `tip.show_it` | — (button; opens that group's "More") | Show it |

## Photo notes (`notes.*`)

Notes are objective, style-neutral checks on a photo (never taste). The text lives in core `notes.rs` (`NOTES`); this
table documents it. Exposure notes come from the luma histogram and EXIF; focus notes come from the cull measurement,
so editing can't fully fix them. The trigger column is documentation; the last part of each row is the edit control
that helps, if any.

| id | trigger (documentation) | text |
|---|---|---|
| `notes.highlights_clipped` | `200 × luma[255] > N`; control `basic.highlights` | The brightest parts have lost their detail. |
| `notes.shadows_clipped` | `200 × luma[0] > N`; control `basic.shadows` | The darkest parts have lost their detail. |
| `notes.dark_photo` | median bin `b ≤ 50`; control `basic.exposure_ev` | This photo looks too dark. |
| `notes.bright_photo` | median bin `b ≥ 205`; control `basic.exposure_ev` | This photo looks too bright. |
| `notes.high_iso_noise` | EXIF ISO ≥ 3200 and `detail.nr.luma` is 0; control `detail.nr.luma` | Taken at high ISO, so it may look grainy. |
| `notes.eyes_closed` | cull tag `eyes_closed`, or a main face with `eyes_closed` | Someone's eyes are closed. |
| `notes.eyes_soft` | a main face with `soft` | The eyes look out of focus. |
| `notes.subject_soft` | cull tag `blurry`, basis `faces` or `animals`, no `eyes_soft` | The subject looks out of focus. |
| `notes.photo_soft` | cull tag `blurry`, any other basis | The photo looks blurry. |
| `notes.softer_than_burst` | cull tag `softer` | A similar frame in this burst is sharper. |
| `notes.slow_shutter` | a soft note above and shutter seconds `> 1 / focal length (mm)` | The shutter was slow for this lens, so this may be motion blur. |

## "?" texts (`help.*`)

| key | text |
|---|---|
| `help.no_change` | No visible change on this photo. |
| `help.updating` | Updating… |

## Explained auto (`auto.*`)

Parts of the reason string `{name} {pct}% — {whys}[ · {facts}]` built by `decide` in `crates/core/src/auto.rs`
(lines 230–276); fixed fragments come from `presets/rules.json`. `{…}` are filled from the matched part. Only `text`
is converted; the "part matched" column is documentation, not converted: core's `auto::FRAGMENTS` holds the fragment
→ key map and the parsing rules (S12 §2.2), and the file's `auto.*` keys must equal core's key set.

| key | part matched (documentation, not converted) | text |
|---|---|---|
| `auto.preset` | `^(.*?) (\d+)% — ` | Auto chose the preset {name} at {pct} % strength. |
| `auto.scene` | `{scene} ({p}%)` (`_` shown as a space) | Scene detected: {scene}; Auto is {p} % sure. |
| `auto.no_scene` | `no clear scene` | Auto could not tell what the photo shows, so it chose a neutral look. |
| `auto.rules_only` | `scene detection off (rules only)` | Scene detection is not installed, so Auto used the camera settings only. |
| `auto.focal` | `{n} mm` (after ` · `) | Focal length {n} mm: small numbers are wide views, big numbers are zoomed in. |
| `auto.iso` | `ISO {n}` (after ` · `) | ISO {n}: how much the camera boosted the light; high numbers mean more noise. |
| `auto.warm_light_kept` | `warm light kept` | The warm colour of the light is kept, not corrected away. |
| `auto.snow_bright` | `brightened so snow stays white` | The photo was brightened so the snow looks white, not grey. |
| `auto.wb_checked` | `white balance checked` | The colours were checked and gently corrected for indoor light. |
| `auto.long_exposure` | `long exposure at high ISO (likely night)` | A slow shutter and a high ISO suggest a photo taken at night. |
| `auto.high_iso_soft` | `softer look at high ISO` | The look is applied more gently because high ISO adds noise. |
| `auto.flash` | `flash, white balance as shot` | Flash was used, so the camera's own colour setting is kept. |

A fixed fragment followed by ` ({p}%)` shows its text with ` ({p}%)` kept as written. A part that matches no key is
shown as it is (S12 §2.2).

## Upscale (`upscale.*`)

Model cards (blueprint §3.6b table). `size` and `speed` are runtime templates, not checked for non-empty text.
"after K6": the download size is filled in from `models/upscale.json` (`{size_mb} MB`) once spike K6 picks the file;
"measured on this machine": the app fills in `{s_per_mp} s per output megapixel` from the last run of that method
in this app run, else `upscale.speed_unmeasured`.

| key | label | what it is | download size (`size`) | speed (`speed`) | best for | avoid for |
|---|---|---|---|---|---|---|
| `upscale.standard` | Standard | enlarges with a classic resize filter and light sharpening; it invents nothing. | none: built in | measured on this machine | small enlargements up to about 1.5×, and when the result must stay truthful. | big enlargements: the result stays soft. |
| `upscale.fast` | Fast | a small AI model that guesses the missing detail quickly. | after K6 | measured on this machine | everyday photos, phone or compressed JPEGs, noisy shots, and quick batches. | fine natural texture like leaves, fabric or skin that must stay real: it smooths it. |
| `upscale.detailed` | Detailed | a larger AI model that draws strong, crisp detail. | after K6 | measured on this machine | landscapes, buildings and old low-resolution files. | close portraits (waxy skin), text and regular patterns (invented detail), sharp high-ISO RAW photos (smeared grain). |
| `upscale.faithful` | Faithful | a slower, careful AI model that stays closer to the detail the photo really has. | after K6 | measured on this machine | clean, well-exposed photos going to print. | noisy or heavily compressed photos, and large batches: it is slow. |

| key | text |
|---|---|
| `upscale.honesty` | This model invents plausible detail. |
| `upscale.speed_unmeasured` | Not measured on this machine yet. |
| `upscale.no_runtime` | This build has no AI models. Choose Standard. |
| `upscale.download_prompt` | Download {name} ({size_mb} MB)? Licence: {licence}. It is kept on this computer only. |
