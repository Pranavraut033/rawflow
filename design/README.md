# rawflow design: themes and v1 screens

- `themes.json`: the single source for all colour tokens (default `darkroom/dark`)
- `check_contrast.py`: the checker every variant must pass
- `palettes.png`: every theme variant as swatches, generated from `themes.json`
- `screens/`: Stitch exports (HTML + PNG)
- [HANDOVER.md](HANDOVER.md): notes for building the Tauri UI (phase P5)

Stitch project "rawflow v1" (private): https://stitch.withgoogle.com/projects/1680764556694567620
(this web link is built from the project id; the Stitch tools return no URL)

## Sample screen

Studio dark, Edit grid ([HTML](screens/studio-dark/04-edit-grid.html)). It is the reference for
layout and tone. The small "RAW 14-bit" tag and "bulk grading" line were added by Stitch.

![Studio dark Edit grid](screens/studio-dark/04-edit-grid.png)

## Palettes

![All theme palettes](palettes.png)

## Themes

12 themes, each with dark, light and high-contrast variants. Shipped names are descriptive
and are not product or theme names, because of trademarks. The palettes are adaptations: hues
were taken from memory of each source, not copied from its files, and lightness was changed
where needed to pass the checks. They are not official or exact ports.

| Theme (`id`) | Inspiration |
|---|---|
| Darkroom (`darkroom`) | Original to rawflow: neutral ink greys, safelight-red accent |
| Studio (`studio`) | Visual Studio Code Dark+ / Light+ / High Contrast |
| Harbor (`harbor`) | GitHub Dark / Light / High Contrast (Primer colours) |
| Polar (`polar`) | Nord (arcticicestudio) dark palette and its community light variants |
| Plum (`plum`) | Slack (Aubergine sidebar, light and dark) |
| Graphite (`graphite`) | Adobe Lightroom and the Spectrum design system |
| Canvas (`canvas`) | Figma editor (UI3) light and dark |
| Indigo (`indigo`) | Linear app default light and dark |
| Sandbar (`sandbar`) | Solarized by Ethan Schoonover |
| Nightshade (`nightshade`) | Dracula (light variant after Alucard) |
| Ember (`ember`) | Gruvbox by morhetz |
| Citrus (`citrus`) | Monokai by Wimer Hazenberg |
| Slate (`slate`) | Atom One Dark / One Light |

## Tokens

`bg`, `surface`, `line`, `text`, `muted`, `photo-surround`, `accent`, `on-accent`, `info`, `warning`, `danger`, `danger-button`, `success`. `info` is also the backup/cloud colour. See HANDOVER.md for how each is used.

## Check results

`python3 design/check_contrast.py --md`:

| Theme | text/bg | muted/bg | on-accent/accent | min status ratio | status ΔL | result |
|---|---|---|---|---|---|---|
| Studio dark | 11.25 | 6.38 | 6.4 | 5.2 | 0.064 | pass |
| Studio light | 16.48 | 6.19 | 6.31 | 5.0 | 0.058 | pass |
| Studio high-contrast | 21.0 | 13.08 | 8.18 | 7.27 | 0.068 | pass |
| Harbor dark | 16.02 | 6.5 | 4.63 | 5.66 | 0.063 | pass |
| Harbor light | 15.8 | 6.11 | 4.52 | 5.29 | 0.058 | pass |
| Harbor high-contrast | 20.54 | 14.19 | 7.6 | 7.22 | 0.068 | pass |
| Polar dark | 10.84 | 7.42 | 6.24 | 4.63 | 0.056 | pass |
| Polar light | 10.84 | 6.4 | 5.19 | 5.11 | 0.059 | pass |
| Polar high-contrast | 16.32 | 12.08 | 7.83 | 5.58 | 0.068 | pass |
| Plum dark | 11.17 | 7.38 | 11.0 | 5.03 | 0.061 | pass |
| Plum light | 16.99 | 6.26 | 14.0 | 4.93 | 0.058 | pass |
| Plum high-contrast | 21.0 | 14.73 | 10.96 | 7.51 | 0.063 | pass |
| Graphite dark | 12.18 | 7.09 | 5.39 | 5.04 | 0.061 | pass |
| Graphite light | 15.91 | 5.17 | 5.39 | 4.91 | 0.057 | pass |
| Graphite high-contrast | 21.0 | 14.45 | 10.29 | 7.55 | 0.063 | pass |
| Canvas dark | 13.36 | 7.95 | 4.62 | 4.63 | 0.060 | pass |
| Canvas light | 17.4 | 5.74 | 4.62 | 4.71 | 0.057 | pass |
| Canvas high-contrast | 21.0 | 14.88 | 11.11 | 7.6 | 0.064 | pass |
| Indigo dark | 14.72 | 6.77 | 4.7 | 5.82 | 0.062 | pass |
| Indigo light | 15.71 | 5.77 | 4.7 | 4.8 | 0.057 | pass |
| Indigo high-contrast | 21.0 | 14.31 | 10.0 | 7.62 | 0.064 | pass |
| Sandbar dark | 5.61 | 5.38 | 4.64 | 4.68 | 0.061 | pass |
| Sandbar light | 12.05 | 5.36 | 4.62 | 4.6 | 0.057 | pass |
| Sandbar high-contrast | 17.46 | 13.78 | 5.96 | 6.68 | 0.063 | pass |
| Nightshade dark | 13.36 | 8.15 | 5.9 | 4.66 | 0.060 | pass |
| Nightshade light | 15.89 | 5.72 | 6.24 | 4.6 | 0.058 | pass |
| Nightshade high-contrast | 19.52 | 14.64 | 10.99 | 7.14 | 0.065 | pass |
| Ember dark | 10.75 | 6.77 | 6.61 | 4.64 | 0.061 | pass |
| Ember light | 10.22 | 5.74 | 6.12 | 4.62 | 0.057 | pass |
| Ember high-contrast | 16.8 | 11.11 | 11.24 | 6.42 | 0.064 | pass |
| Citrus dark | 13.94 | 7.26 | 9.58 | 4.6 | 0.061 | pass |
| Citrus light | 14.21 | 6.08 | 5.1 | 4.63 | 0.057 | pass |
| Citrus high-contrast | 19.49 | 14.24 | 12.56 | 6.98 | 0.064 | pass |
| Slate dark | 8.86 | 5.65 | 6.51 | 4.68 | 0.062 | pass |
| Slate light | 10.86 | 5.09 | 4.62 | 4.65 | 0.057 | pass |
| Slate high-contrast | 19.05 | 13.58 | 10.24 | 6.8 | 0.065 | pass |

The table shows a summary. The script checks every rule below and exits 1 on any failure.

## Check rules

- `text` on `bg` and `surface`: at least 4.5:1, or 7:1 in high contrast
- `muted` and each status colour on `bg` and `surface`: at least 4.5:1
- `on-accent` on `accent`: at least 4.5:1
- White text on `danger-button`: at least 4.5:1
- `line` on `bg`: at least 1.2:1 (decoration), or 3:1 in high contrast
- `photo-surround` is neutral grey (R=G=B)
- Status colours (`info`, `warning`, `danger`, `success`) differ in OKLab lightness by at least 0.05

Not checked: colours on `photo-surround`, `accent` used as text, focus rings, and control
borders against `surface`.

## Screens

Other themes have palettes only; the owner dropped per-theme screens. These Studio screens were
made before that. Light and high-contrast cover the three priority screens. Each variant was
generated separately from a text prompt, so layouts differ somewhat between variants.
Take behaviour and wording from the spec and HANDOVER.md, not from the mockups.

| Screen | Dark | Light | High contrast |
|---|---|---|---|
| 01 Import | [png](screens/studio-dark/01-import.png) · [html](screens/studio-dark/01-import.html) ¹ | not made | not made |
| 02 Cull | [png](screens/studio-dark/02-cull.png) · [html](screens/studio-dark/02-cull.html) | [png](screens/studio-light/02-cull.png) · [html](screens/studio-light/02-cull.html) ² | [png](screens/studio-high-contrast/02-cull.png) · [html](screens/studio-high-contrast/02-cull.html) ² |
| 03 Back up | [png](screens/studio-dark/03-backup.png) · [html](screens/studio-dark/03-backup.html) ² | not made | not made |
| 04 Edit grid | [png](screens/studio-dark/04-edit-grid.png) · [html](screens/studio-dark/04-edit-grid.html) (sample) | [png](screens/studio-light/04-edit-grid.png) · [html](screens/studio-light/04-edit-grid.html) ² | [png](screens/studio-high-contrast/04-edit-grid.png) · [html](screens/studio-high-contrast/04-edit-grid.html) ² |
| 05 Editor | [png](screens/studio-dark/05-editor.png) · [html](screens/studio-dark/05-editor.html) | not made | not made |
| 06 Export + Free card | [png](screens/studio-dark/06-export-free-card.png) · [html](screens/studio-dark/06-export-free-card.html) | [png](screens/studio-light/06-export-free-card.png) · [html](screens/studio-light/06-export-free-card.html) | [png](screens/studio-high-contrast/06-export-free-card.png) · [html](screens/studio-high-contrast/06-export-free-card.html) |

¹ Thumbnails are placeholders with a purple tint, not photos. That tint is not part of the theme.

² **Photos are missing.** These screens use `lh3.googleusercontent.com/aida/…` image links, which
redirect (HTTP 302) when fetched without signing in, so the screenshot and the HTML show alt text
instead. Dark Cull and Editor use `/aida-public/` links, which loaded (HTTP 200). An edit and a plain
regeneration did not fix it. Passing the working links as exact image sources did fix the sample
screen; the other affected screens were not re-exported. Layout and colours can be reviewed, but how photos look against the
light and high-contrast surrounds cannot.

### About the exports
- The HTML is as Stitch produced it. It loads Tailwind, fonts and any images from the network, so it is a reference, not app code.
- PNGs are Stitch's 2x screenshots. Their size is not exactly 1440×900, and some have blank space below the window.
- Beyond the theme tokens, the HTML has macOS traffic-light colours, HSL hue swatches and a few Stitch-made hover or gradient shades. Use `themes.json`, not colours read from the HTML.

### In the Stitch project
It also holds drafts and image assets. These match the exports here:

- "Studio dark v3 - 04 Edit grid" (the sample)
- "Studio dark v2 - …" 01 Import, 03 Back up and 05 Editor
- "Studio dark - …" 02 Cull and 06 Export
- "Studio light - …" and "Studio high-contrast - …" 02 Cull and 04 Edit grid
- "Studio light v2 - 06" and "Studio high-contrast v2 - 06"

Do not use the older 06 screens in light and high-contrast: their delete dialog wrongly says the
card will be formatted. A last batch of regenerations (01, 02, 03 and 04) was requested just
before per-theme screens were dropped. They may appear in the project; they were not exported or
reviewed.

## Regenerating screens and adding themes

Stitch, as seen while making these screens:

- **Timeouts:** a generate or edit call can time out and still finish. Do not retry at once. `get_project` (`screenInstances`) showed every new screen; `list_screens` left some out.
- **Colours:** the auto-made design system invented its own palette. What worked: a design system whose `designMd` lists the exact tokens, plus a prompt that demands literal Tailwind arbitrary values (`bg-[#1e1e1e]`).
- **Invented content:** Stitch adds panels and wording, including wrong delete-dialog copy. State that the quoted strings are the only text allowed, then read the text in the exported HTML. Checking colours alone misses this.
- **Images:** `/aida/` links need a sign-in and show as alt text. Asking for "publicly loadable" images is not reliable (it worked for one of three screens). On the sample screen, giving working `/aida-public/` links as the exact `src` values worked.
- **Review:** open every screenshot. A finished call does not mean the photos rendered.
- **Export:** `download_file` returns HTML text and base64 image data. Write the files from the saved tool results with a script; do not retype them.

New themes: keep a clear lightness order for the status colours. In dark and high-contrast it is
`danger` < `info` < `success` < `warning` (darkest first); in light it is reversed. Space them
about 0.06 apart in OKLab so rounding stays above the 0.05 minimum, then run the checker.
