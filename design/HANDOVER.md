# UI handover for phase P5 (Tauri desktop app)

Start with the sample screen, `screens/studio-dark/04-edit-grid.png`, and the palettes in `palettes.png`.

For whoever builds the app. `docs/SPEC.md` is the authority on behaviour. The Stitch screens
show layout and tone only. Where the two differ, follow the spec (see "Mockup errors" below).
The app must not contain logic the CLI lacks (spec §4a).

## Screens and flow

Top bar on every screen: `Import → Cull → Back up → Edit → Export → Free SD card`.

| # | Screen | Primary action | Leads to | Must also handle (not mocked) |
|---|---|---|---|---|
| 01 | Import | Import N photos | Cull | No card, drag in a folder, copy progress, videos (move: copy → verify) |
| 02 | Cull | P keep · X reject · U clear · Z zoom · ←/→ move | Back up | Review grid for suggestions (untick, then Confirm), undo, "nothing flagged", per-face badges (spec §3e) |
| 03 | Back up | Choose destination, then start | Edit (backup keeps running) | Google sign-in, remote list, offline/paused, resume, failed files with retry, remote without hashes, "Keep a local copy instead" |
| 04 | Edit grid | Apply to N selected | Editor, Export | Hover preview, empty filter, undo after apply, creator card from "by @name" |
| 05 | Editor | Quick fixes and sliders | Back to grid | Crop mode, hold to compare, slider reset on double-click, undo/redo, back button (missing in mock) |
| 06 | Export + Free card | Export remaining (N) · Free SD card | Done | Failure details and retry, changed-since-export count, why Free is disabled, card removed mid-delete |

Rejects only hide photos. Nothing is deleted before the Free card confirmation.

## Components

### Photo badges
Two fixed slots on every tile and filmstrip thumbnail. Each is icon + text.

| Slot | State | Colour token | Icon idea |
|---|---|---|---|
| Cull | Kept | `success` | check |
| Cull | Rejected | `danger` | x |
| Cull | Suggested reject | `warning` | sparkle |
| Pipeline | Not backed up | `muted` | cloud-off |
| Pipeline | Backing up | `info` | cloud-arrow |
| Pipeline | Backed up | `info` | cloud-check, only after hash verification |
| Pipeline | Exported | `success` | file-check |
| Pipeline | Changed since export | `warning` | refresh |
| Pipeline | Left | `muted` | clock |

- A photo with no cull decision has an empty cull slot. The mocks show "New"; the spec has no such state.
- The spec lists one pipeline slot, but backup and export are independent facts. See open question 1.
- Put badges on a solid `bg` chip. Never put status text straight on the photo or on
  `photo-surround`; that pair is not contrast-checked and fails in light variants.
- On narrow thumbnails keep the text. Shorten it ("Suggested") and give the full label to assistive tech.

### Count filters
Header chips such as `Kept 273` and `Backed up 273/273`. Each is a toggle button (`aria-pressed`)
with icon, label and live count. Active: `accent` fill with `on-accent` text. Inactive: `surface`
with a `line` border. Counts come from the core index, not from the rows currently rendered.
A filter that matches nothing shows an empty state with "Show all".

### Progress (import, backup, export, delete)
Always: done/total, bytes and time left where known, failed count with details, Cancel.
Never a bare percentage. Use `role="progressbar"` with `aria-valuenow` and `aria-valuetext`
("184 of 287, 0 failed"). Announce milestones and failures through a polite live region, not
every tick. Cancel keeps finished files, and re-running does only what is left.

### Confirm dialog (Free SD card)
This is the only destructive step. Rules are in spec §3c:
- It runs from a fresh `free-card --plan` and applies that plan id. If anything changed, refuse and re-plan.
- Only hash-verified files qualify. If the remote cannot give a hash, refuse and explain.
- The title states the count, size and card name. List what will be removed.
- Ask "Back up rejected photos before deleting?" once.
- Warn when the cloud will be the only copy (once per remote, spec §3c) and offer "Keep a local copy".
- `role="alertdialog"`, focus trapped, initial focus on Cancel, Esc cancels, Enter never deletes.
- Delete uses `danger-button` with white text and sits at the opposite end from Cancel.

`danger-button` is only for actions that destroy files. Reject is reversible, so it gets a
normal outlined button.

### Other
- **Reason chip:** sparkle icon and plain words ("Why: sunset scene · ISO 100 · 35 mm"), with Override next to it. Every AI suggestion has one.
- **Batch apply:** a one-shot button with the count, followed by Undo. There is no sticky sync mode.
- **Strength:** 0–150 %, never disabled by other edits.
- **Presets:** live thumbnail, name, "by @creator · licence".

## Tokens to CSS variables

`design/themes.json` is the single source. Variable name = `--rf-` + token name.

| Token | Use |
|---|---|
| `bg` | window |
| `surface` | panels, cards, dialogs |
| `line` | borders and dividers |
| `text`, `muted` | primary and secondary text |
| `photo-surround` | every area behind a photo, nothing else |
| `accent`, `on-accent` | **fill** for primary buttons, current step, selection, and its label |
| `info` | backup and cloud |
| `warning`, `danger`, `success` | status text and icons |
| `danger-button` | destructive button fill (label is `#ffffff`) |

Do not use `accent` as a text colour on `bg` or `surface`; the checker does not test it and it
fails in several variants. Do not derive new colours with opacity or `color-mix()` for text.

```js
export function applyTheme(themes, id, mode) {
  const theme = themes.find(t => t.id === id) ?? themes[0];
  const el = document.documentElement;
  for (const [k, v] of Object.entries(theme.variants[mode])) el.style.setProperty(`--rf-${k}`, v);
  el.style.setProperty('--rf-on-danger', '#ffffff');
  el.style.colorScheme = mode === 'light' ? 'light' : 'dark';
  el.dataset.contrast = mode === 'high-contrast' ? 'more' : 'normal';
}
```

Import the JSON at build time. Do not hand-copy hex values into CSS.

## Theme switching
- Settings: theme (list from the JSON) and appearance: **System**, Light, Dark, High contrast.
- Default: `studio`, System. The file's `default` is `studio/dark`; use it if the system gives no answer.
- System follows `prefers-color-scheme`, and `prefers-contrast: more` selects high contrast. Listen for changes. Check that both queries work in Tauri's macOS WebView.
- The only high-contrast variant per theme is dark. An explicit Light choice stays light.
- Store the choice in app settings and apply it before first paint, so the wrong theme never flashes.
- Run `python3 design/check_contrast.py` in CI. A theme that fails does not ship.

## Accessibility rules
- Status is always icon + text, never colour alone.
- Text contrast is at least 4.5:1, and 7:1 for body text in high contrast.
- The photo surround is neutral grey (R=G=B), with no tint, gradient or translucent overlay.
- Status colours differ in OKLab lightness by at least 0.05.
- Everything works from the keyboard. Show a visible focus ring of at least 3:1 (2 px, in `text` colour).
- Single-key shortcuts (P, X, U, Z) are active only when the photo view or grid has focus, never in text fields (WCAG 2.1.4).
- Sliders are real range inputs with a label, value text and arrow-key steps.
- HSL hue chips carry text labels. Their swatches are the only colours outside the theme.
- Photos have useful alt text (file name and states). Honour `prefers-reduced-motion`.
- Click targets are at least 24×24 px.

## Mockup errors to ignore
Stitch invented or got wrong the following. Do not build them as shown.
- **Dangerous copy:** early light and high-contrast delete dialogs said "This action will format and free memory space…". The exports here are fixed, but the old screens are still in the Stitch project. The app never formats the card. It deletes only the files in the verified plan (spec §3c).
- The dark Edit grid sample has a "RAW 14-bit" tag and a "bulk grading" line that are not in the brief.
- Working-copy path: the spec uses a cache (`~/Library/Caches/rawflow/<shoot>/`); the mock shows `~/Pictures/rawflow/…`.
- Backup path: the spec layout is `<remote>/<YYYY-MM-DD shoot name>/<file>`.
- Export folder: the spec default is `~/Pictures/<name>/<shoot>/`.
- Any "SHA-256" wording (dark Back up) or transfer speed: import hashes use BLAKE3, and Drive verification uses MD5.
- Preset names, creators, licences, file names, EXIF values and counts are sample data. The sample cull counts also do not add up (120 + 9 + 14 ≠ 142).
- "Copied to this Mac" must not suggest a permanent copy when it only means the purgeable cache.
- Pipeline badge "Local" is not a spec state (use "Not backed up", in `muted`).
- A red Reject button (see Components).
- Extra helper text or panels that are not in the screen brief.
- Photos missing from some screenshots (see README) are a mockup fault, not a layout choice.
- Traffic-light dots are drawn by the mock; use the native macOS window controls.

## Open questions
1. Is "pipeline state" one badge showing the furthest state, or must backup and export both stay visible? A photo can be exported but not backed up.
2. What does "Left" mean for a photo that is backed up but not exported? It needs a test with amateurs (research §e).
3. Should the rejects question have a preselected answer? The mock preselects "Yes", the safer choice; the spec does not say.
4. `line` is only 1.2:1 in normal variants. Borders that are the only sign of a control need 3:1 (WCAG 1.4.11). Add a `line-strong` token, or give controls a visible fill?
5. Should all themes ship in v1, or Studio only with the rest later? Each one adds testing.
6. Are the adapted palettes close enough to their inspirations? Hues come from memory of each palette, and lightness was changed to pass contrast.
7. Is the A6100 embedded preview good enough for Zoom (spec §5a, P0)?
8. The final public name is still open (spec §5a #8).
