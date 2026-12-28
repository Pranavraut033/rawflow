# S10 — Views

> Status: accepted (2026-12-07) after review and one fix-up round; Q4 and Q5 decided by the orchestrator. Types, commands and codes are S01–S09's. This sheet adds the control ids, the
> default control set, the adaptive panel rules, the keyboard map and one section per view. A view that needs a
> command, type or code that S01–S09 lack says `OPEN: needs <what>`; §7 lists them.

## 1. Purpose

Fix what each screen of the desktop app shows and does: its states, its one obvious next step, the commands it
calls (S09 names), its keys and accessibility. Phase 3 builds the Edit view, Start and the Library workspace's empty, offline and open-folder states (S09-A22, A31); Phase 4 builds the rest of the Library view; each
other view is built from its wireframe brief once the owner approves the wireframe (blueprint §3.2, CLAUDE.md).

## 2. Behaviour

### 2.1 Workspaces and views (decided)

(Mac app, owner 2026-12-23: Library and Edit are a switch in the middle of the toolbar; at its right, in the order of a trip's flow,
Card, Export, Backups, Presets, Settings, the open one marked. Back goes to the view before.)
Three fixed workspaces in the top bar, no free docking: **Library**, **Edit**, **Export / Sync**. Presets, Settings and
Card open in the main window with a Back button (Esc also goes back); Card opens from the top bar ("Import from card…",
⇧⌘I); Upscale… is a dialog, opened from the photo context menu and the Photo menu (⌥⌘U). Views:

| View | Where | Wireframe |
|---|---|---|
| Start | v1 migration progress, start-up errors (S09 §2 start-up); first run opens Library's empty state | brief only |
| Library | folders sidebar, grid, filter bar, info panel | `design/wireframes/v2-edit-library.html` (drawn; the built Tauri Library is the approved layout, owner 2026-12-13) |
| Edit | presets left, tool strip, photo centre on neutral grey, edit groups right, filmstrip bottom, help line. **Mac app:** changed by S15 §3.1 | same file |
| Presets | manage, import, share (file, code, QR), credit and lineage, "Community — coming soon" | brief only |
| Export | settings (S08), plan, run, results | brief only |
| Sync | setup, plan → confirm → apply, conflicts (`losers`), status | brief only |
| Settings | theme, learning mode, layout reset, "Show everything", paths, about and licences | brief only |
| Card | import from card, cull suggestions, backup, free card: the v1 two-step flows as screens (plan → confirm → apply; never a skip) | brief only |
| Upscale… | dialog for the standalone action (S12; built in Phase 7) | brief only |

Export and Sync are two tabs of the Export / Sync workspace. Each view has a section in §2.7.

### 2.2 Control ids (decided; S09 `panel_layout`, `control_usage` and S12's text use them)

A **control** is the unit the panel shows, hides, pins or promotes. Its id is the S01 §3.2 path it edits; a composite
control (one editor over several fields) has the path prefix; two controls are not a field. Rows are in panel order;
"More" rows keep this order inside their group. Ids are stable; renaming one is a breaking change. The table is the core's
`edit::panel()`, which the Mac app draws. The Tauri app keeps its own older copy (`app/src/controls.ts`) until it catches
up: there Temperature, Tint and the two white balance controls are in Colour, with only Temperature at the front, Subject
light has no control, Saturation is under "More", and Detail, Effects and Optics can be pinned and promoted.

| Id | Label | Group | Placement |
|---|---|---|---|
| `auto` (S05 item 13) | Auto | Light | front |
| `basic.exposure_ev` | Exposure | Light | front |
| `basic.contrast` | Contrast | Light | front |
| `basic.highlights` | Highlights | Light | front |
| `basic.shadows` | Shadows | Light | front |
| `normalize.subject_lift` (needs the subject model; without it a line says so, with a button to Settings › Extras that is a keyboard stop) | Subject light | Light | front |
| `basic.whites` | Whites | Light | More |
| `basic.blacks` | Blacks | Light | More |
| `basic.skew` | Midtone balance | Light | More |
| `curve` (composite: luma, r, g, b) | Tone curve | Light | More |
| `basic.wb_preset` | White balance (short: Preset) | White balance | front |
| `wb_picker` (writes `basic.wb_pick`) | White balance picker | White balance | front |
| `basic.temp` | Temperature | White balance | front |
| `basic.tint` | Tint | White balance | front |
| `basic.vibrance` | Vibrance | Colour | front |
| `basic.saturation` | Saturation | Colour | front |
| `basic.hsl` (composite: 24 fields; Hue, Saturation, Luminance tabs) | HSL | Colour | More |
| `basic.split_tone` (composite: 7 fields; a choice of Shadows, Midtones, Highlights, then its Hue and Strength, and Balance) | Colour grading | Colour | More |
| `basic.monochrome` | Black and white | Colour | More |
| `detail.sharpen.amount` | Sharpening amount | Detail | always |
| `detail.sharpen.radius` | Sharpening radius | Detail | always |
| `detail.sharpen.masking` | Sharpening masking | Detail | always |
| `detail.nr.luma` | Noise reduction, luminance | Detail | always |
| `detail.nr.color` | Noise reduction, colour | Detail | always |
| `detail.nr.detail` | Noise reduction, detail | Detail | always |
| `detail.clarity` | Clarity | Detail | always |
| `detail.dehaze` | Dehaze | Detail | always |
| `effects.vignette` | Vignette | Effects | always |
| `effects.grain.amount` | Grain amount | Effects | always |
| `effects.grain.size` | Grain size | Effects | always |
| `effects.fade` | Fade | Effects | always |
| `geometry.crop` (crop tool, ratios, lock, swap) | Crop | Geometry | crop tool |
| `geometry.rotate` (rotate 90 buttons) | Rotate | Geometry | crop tool |
| `geometry.flip_h` | Flip horizontal | Geometry | crop tool |
| `geometry.flip_v` | Flip vertical | Geometry | crop tool |
| `geometry.straighten` | Straighten | Geometry | crop tool |
| `optics.distortion` | Distortion correction | Optics | always |
| `optics.distortion_amount` | Manual distortion | Optics | always |
| `strength` (S01's document strength) | Strength | outside the groups | never hidden |

`retouch.spots` (`ControlKind::Retouch`) and every `geometry.` control are in the core's `edit::panel()` table so that a
control owns each field, but they are not panel controls: the retouch and crop tools edit them. The panel has no Geometry
section, and `library::panel` leaves them out of the layout, "Show everything" and usage counts; a pin stored before that
is ignored. "Go to" a geometry control opens the crop tool.

Detail, Effects and Optics have no front control and White balance has nothing under "More": open, each of the four always
shows all of its controls in table order, whatever is pinned or hidden. Pin and Unpin are not offered there and nothing in
them is promoted; a pin stored earlier is kept and ignored. `strength` sits with the presets panel. `normalize.exposure_target_ev` and `normalize.auto_wb` have no control:
Auto and the WB "Auto" choice set them (S01 §3.2, S05). "More" opens in place, one click, and stays open for that group
until the app quits.

**Headings and short names.** Controls of one tool share a heading (`group`): Sharpening, Noise reduction, Clarity and
haze. In colour grading `group` is the choice the slider belongs to (Shadows, Midtones, Highlights); Balance has none and always
shows. A row shows its `short` name where the heading or tab
above says the rest ("Amount", "Red", "Hue", "Strength"); VoiceOver and the tooltip have the full label. **Resets of a composite.** Each
HSL and colour-grading slider resets itself (button, double-click, Backspace, menu); the Reset beside the composite's heading
resets all of them, and is off when there is nothing to reset. The eight colours of an HSL tab take one line each: name,
slider, value, reset. In learning mode the "?" of HSL and of colour grading is beside the heading, so the lines keep their width.

**Black and white mix (Mac app).** While the picture is fully grey (`shown` of `basic.monochrome` is 1, so a preset's counts,
but not at a Strength that leaves colour), the HSL control shows its eight Luminance sliders only, under the name "Black and
white mix" and the line "Make each colour lighter or darker", with no tabs. They are the same `basic.hsl.<hue>.l` values as
in colour. Hue and saturation values set before stay in the document and still act, because HSL runs before the grey mix
(S02 §3.3): the line then says "Your HSL Hue and Saturation changes act here too. Reset clears them.", and Reset clears all
24 values. While Saturation (`shown`) is −100 there is no colour left to mix, and the line says "Raise Saturation to use the
mix" instead.

**Colour tracks.** `PanelControl.track` holds the colours of a slider's track, evenly spaced from low to high:
Temperature, Tint, Vibrance, Saturation, the 24 HSL sliders and the three colour-grading hues. They show what the slider does,
not what it makes of this photo. A track with colours has no accent fill, only a notch at the control's origin; the
preset's tick stays.

**Edited sections.** `FineTune.edited` lists the sections the photo has values of its own in: those whose header Reset
would change it (`edit::edited_sections`, S05 §3.3). Curves and photo-only values count; a stored default, what the preset
sets and `normalize.auto_wb` (Auto's, with no control) do not. A closed section in the list says "Edited" in its header; an open one has its
Reset there, off when the section is not in the list. Both follow an edit once it is saved.

**Slider steps and reset.** Step 1 for every ±100 and 0..100 field; 0.05 EV for exposure; 0.1 for sharpening radius,
grain size and straighten; 1° for hues. An arrow key moves one step; ⇧-arrow moves 10 steps. Reset (double-click,
Backspace, context menu "Reset") sets the S01 §3.2 default (`optics.distortion` → on).

### 2.2a Fine-tune values (decided, owner 2026-12-14)

**Mac app:** changed by S15 §3.1: the tabs are now entries in the column of tools.

The Edit right column has the tabs Look, Fine-tune, Details and History. Look has the preset in use and Strength at its
top, which does not scroll; under them Photo notes, Auto, Copied edits (only while something is copied), search, shelves,
preset cards (the neutral look first, S06 item 9) and Save / Share / Import. Picking a card stays on Look; a card's context
menu adds it to or removes it from the favourites. Fine-tune has the histogram, the clipping switches and
the panel menu ("…") at its top, which does not scroll; under them Photo notes and the §2.2 sections, Light first. Photo
notes, in Look and Fine-tune, is one line with the number of notes until it is opened. Details holds the close-ups, the
description and the file's facts. Nothing is rendered for the close-ups while their fold is not on screen. The core command `edit_fine_tune` (core `edit::fine_tune(doc)`; the api row is S09 §3.1's) gives, for the
document over its preset, each panel field's values, so no front end does preset arithmetic:

- **Per field** (`FineField`): `base` (the preset alone at the document's strength: the tick), `own` (the photo's stored
  value, absent = none), `shown` (the value the render uses: the slider position and the value text), `unset` (`shown`
  when `own` is absent), `offset`, `own_lo`/`own_hi`, `live` and `seed`. A switch is 0/1. The front end writes only
  the photo's own value: `own = snap(position − offset)`, clamped to `own_lo...own_hi` (S01 §3.2, the range
  `EditDoc::validate` takes); the preset stays live. `shown` of a field is `own.map { offset + own } ?? unset`, except
  that for the nine 0..100 add-fields (S01 §3.2 note) `shown` is that sum floored at 0, and `offset` is the sum before
  the floor.
- **Fixed track, true total in the text.** The slider track stays the panel's range (`edit_panel` `lo..hi`, 0..100 for
  the nine fields) and `own` stays in its own range. A total past the track (strength above 1, or `base + own` past
  the end) pins the knob at the end and the tick at the end; the value text shows the true total, unclamped.
- **Unset.** Writing 0 or removing `own` (Reset) returns a control to its tick: `shown = unset = base`. A live split hue
  with no own hue has `unset` 0, which is what the render uses.
- **Negative own on the 0..100 add-fields.** A photo may lower its preset's value: own −30 over a preset fade of 40 at
  strength 1 shows 10; own −30 with no preset shows 0. The knob stops at 0; a preset itself stays 0..100.
- **Split hues** are live only while the photo has its own saturation on that side (`live`), and a first own saturation
  also writes the side's hue (`seed`: the hue the preset shows), so the hue does not jump. A saturation that is reset, or
  at 0 when the edit is saved, takes the photo's own hue of that side along: the render does not use it.
- **Black and white** set by the preset is shown on and locked ("From the preset"; `live` false): S01 §3.3 is a `max` rule.
- **Info lines** (read-only, `FineTune`; read for every tab): in Look, over Strength, the preset's name, its LUT as
  "Colour table, NN%" (`lut`), or "This photo's preset is not installed."; in Details `target_ev` as "Exposure target";
  under the White balance heading `auto_wb` as "Auto white balance: off, gentle or full".
- **Preset curve.** The preset's curve per channel (`FineTune.curve`, the renderer's own table at strength
  clamp(s, 0, 1), `None` when the channel is absent) is drawn as a dashed line under the photo's curve.
- A preset that is not installed is not an error: `preset_missing` is true and the bases are the neutral preset's
  (S05-A33). Photo-only controls (Subject light, white balance choice and picker, crop, rotate, flips, straighten, both distortion controls) show the
  document as before and are not in `fields`.

| Path(s) | Blend | `base` | `shown` | `offset` | `unset` | `live` |
|---|---|---|---|---|---|---|
| `basic.exposure_ev`, `basic.contrast`, `highlights`, `shadows`, `whites`, `blacks`, `skew`, `temp`, `tint`, `vibrance`, `saturation`; the 24 `basic.hsl.<hue>.{h,s,l}`; `basic.split_tone.balance`; `detail.clarity`; `effects.vignette` | `add` | P × s | base + own | base | base | true |
| `basic.split_tone.shadow_sat`, `.midtone_sat`, `.highlight_sat`; `detail.sharpen.amount`, `detail.nr.luma`, `.color`, `detail.dehaze`; `effects.fade`, `effects.grain.amount` (the nine) | `add` | max(P × s, 0) | max(P × s + own, 0) | P × s | base | true; the saturations carry `seed` {their hue} while own is absent or 0 and the photo has no own hue on that side |
| `basic.split_tone.shadow_hue`, `.midtone_hue`, `.highlight_hue` | `split_hue` | P, not scaled | own saturation of that side ≠ 0 ? own ?? 0 : P | 0 | live ? 0 : P | own saturation of that side ≠ 0 |
| `basic.monochrome` | `max` | P × clamp(s, 0, 1) | max(own, base) | 0 | base | base = 0 |
| `detail.sharpen.radius`, `effects.grain.size` | `replace` | P ?? the render default (1.0) | own ?? base | 0 | base | true |
| `detail.sharpen.masking`, `detail.nr.detail` | `replace` | P ?? the render default (0; 50) | own ?? base | 0 | base | true |

P is the preset's value (absent = 0) and s the document strength. `strength`, `curve.*` and the photo-only paths are not
in `fields`; `fields` is in panel order.

The Mac tabs, ticks and locked switches are judged in the real window (S10-A64), not by the core cases.

### 2.3 Coverage of tier M (blueprint §3.1; an item without a home is `OPEN`)
| M item | View | Element |
|---|---|---|
| Crop + aspect presets; rotate 90; flip H/V; straighten | Edit | tool strip and Geometry group: `geometry.*` |
| Exposure, contrast, highlights, shadows, whites, blacks; tone curve (luma + RGB) | Edit | Light group sliders; `curve` editor under "More" |
| WB temp/tint, WB presets, grey-point picker | Edit | `basic.temp`, `basic.tint`, `basic.wb_preset`, `wb_picker` (tool strip button too) |
| Saturation, vibrance, HSL | Edit | Colour group |
| Sharpening, noise reduction (luma, colour), clarity | Edit | Detail group |
| Vignette, grain, fade; LUT; Sony distortion | Edit | Effects group; LUT is carried by the preset, no control of its own; `optics.distortion` |
| Zoom, pan, 1:1 | Edit | photo area: scroll zooms, drag pans, Z toggles Fit and 1:1, tool strip "1:1" |
| Before/after (hold and split) | Edit | `\` hold, Y split, top-bar "Before / After" |
| Histogram, clipping warnings | Edit | right panel: histogram and two switches (J toggles both) |
| EXIF panel | Edit, Library | EXIF line (Tauri Edit), Details tab (Mac Edit), Info card (Library): `library_metadata`, `library_details` |
| Undo/redo + history | Edit | top-bar Undo and Redo; History list in the presets panel |
| Reset per slider, reset all | Edit | double-click or Backspace on a control; group "Reset"; action bar "Reset" (`library_reset`) |
| Copy/paste edits with a picker; apply to selected | Edit, Library | action bar and selection panel: Copy, Paste, "Paste edits…", "Apply to N selected" |
| Open folder, grid, ratings 0–5, pick/reject, sort, filter | Library | "Add folder…", grid, selection panel, sort menu, filter chips |
| Filmstrip | Edit | bottom strip, with the same filter and sort as the grid |
| JPEG/PNG/TIFF input | Library | those files are tiles like RAW files; filter term "kind" |
| 50+ built-in presets, favourites, search | Edit, Presets | presets panel (groups, ★ Favourites, search field); Presets list |
| Hover preview, strength | Edit | hover on a preset (`preview_hover`); `strength` slider |
| Save own, share by file / code / QR, import | Edit, Presets | "Save as preset…", "Share…", "Import…"; share by QR: `share_qr_png` |
| Remix lineage and credit; "Community — coming soon" | Presets | credit card with lineage; a row that does nothing when activated |
| Sync of edits, ratings, presets, originals; Drive, OneDrive Personal, any rclone remote | Sync | setup, plan, confirm, run, status |
| Upscale: Standard or a downloaded model, model cards | Upscale… | dialog: `upscale_models`, `upscale_fetch`, `upscale_run` |
| Export: JPEG, quality, resize, naming, metadata strip, only-what-changed, 16-bit TIFF/PNG | Export | settings form (S08): `format`, scope "Only what changed" |
| Explained auto | Edit | Auto button; its reason in the help line and "Why this look" |
| Essentials-first panel, adaptive panel with reset, learning mode, shortcut map | Edit, Settings | §2.2 and §2.4; panel menu; Settings switch; `?` overlay |
| Import from card, cull suggestions, backup, free card | Card | the four steps: `card_import`, `card_cull`, `card_backup_plan` / `_apply`, `card_free_plan` / `_apply` |
| A trip's next step; past backups, check, restore | Library, Export, Card, Backups | `library_trip_status` (`next`, `also`; S13 §3.8); `backup_runs`, `backup_check`, `backup_restore_plan` / `_apply` (S13 §3.10–3.11) |

### 2.4 Adaptive panel (decided, blueprint §3.2a item 2)
- `control_usage[id]` (local) counts **app runs** in which the user changed that control at least once (a committed
  change, S05). It is written once per control per run, at that control's first committed change, so it grows by at
  most 1 per run. Only a change made with that control counts; a preset, Auto, paste or group reset does not.
- At start only: every More control (never one of White balance, Detail, Effects or Optics, §2.2) with count ≥ 3 that is not in `hidden` and not already front is promoted, at
  most 2 per start (highest count first, ties by the table order of §2.2). Promotion appends the id to `promoted` (the
  record that drives the notice and Undo) **and** to the end of `pinned`.
- **Front order** per group: default controls in table order, minus `hidden`; then the group's non-default ids in
  `pinned` order. `pinned` is the one ordered list, append-only, so nothing visible moves. A re-pinned default goes
  back to its default slot. With none left (hidden by another device or an older rawflow) the group shows its defaults.
- One quiet notice (a card in the panel, never a dialog), shown the first time the Edit view opens in that run:
  "Added Whites and HSL to the panel because you use them often. Undo". For one control: "Added Whites to the panel
  because you use it often. Undo". Undo removes those ids from `pinned` and `promoted` and adds them to `hidden` (never promoted again). The notice
  goes away on Undo, on Close, or at the next start.
- Pin/unpin by hand (not in White balance, Detail, Effects and Optics, and no Unpin for the last control before "More") from each control's context menu and from the "Customise" list (reachable by Tab): pin appends to
  `pinned` (removes from `hidden`); unpin removes the id from `pinned` and adds it to `hidden`; the control then shows
  under "More". A hand change shows at once; it re-reads `settings_get`, applies that one change to the fresh
  `panel_layout` and writes it. The UI ignores ids it does not know and keeps them when it writes.
- **Show everything** appends every panel control id (§2.2) to `pinned` and clears `hidden`. **Reset layout** clears `pinned`,
  `hidden`, `promoted`, raises `panel_layout.reset_gen` by 1, zeroes this device's counts and, in the same step, sets
  this device's `control_usage_gen` to the new `reset_gen`. Both show a notice with Undo, which restores the previous
  `panel_layout` and counts (and `control_usage_gen`), kept in memory for that run.
- **Sync:** `panel_layout` is synced, `control_usage` is not. A layout that arrives from another device (S09
  `settings_changed`) is applied at the next start, never mid-session. At start, when `panel_layout.reset_gen`
  differs from local `control_usage_gen`, this device zeroes its counts and stores the new gen, so a Reset on one
  device is not undone by promotion on another.
- Usage counts are never sent anywhere (S09 §3.7). The panel never changes by itself during a session.

### 2.5 Keyboard map (decided keys first; each key has one action)

The table is shipped as data in `app/src/keys.json`, which the key handler and the native menu both read; Tab, ⇧Tab, Space and Esc are platform keys, not menu items. ⌘Z, ⇧⌘Z, ⌘C, ⌘V and ⌘A are handled by the app outside text fields; the native Edit menu keeps the standard Undo, Redo, Cut, Copy, Paste and Select All items for text (STATE entry 73).
Every key is also a menu item in the macOS menu bar. ⌘-combinations are menu accelerators; native menus show a bare key
as text only and do not register it, the web layer handles it. No key is one of ⌘Q, ⌘W, ⌘H, ⌘M, ⌘Tab, ⌘Space.

| Key | Action | Key | Action |
|---|---|---|---|
| G | Library grid | E | Edit (loupe) |
| ← / → | previous / next photo (photo or filmstrip focused) | 0–5 | rating (Edit: the open photo) |
| P / X / U | pick / reject / unflag | ⌘Z / ⇧⌘Z | undo / redo: the edit; in Library the last rating or flag; in the crop tool its own steps |
| ⌘C / ⌘V | copy / paste edits (S05) | ⇧⌘V | paste with picker |
| \\ (hold) | before while held | Y | before/after split toggle |
| Z | fit ↔ 1:1 | J | clipping warnings toggle |
| R | crop tool | ⌘E | export (Export tab) |
| ? | shortcut map overlay | ⌘, | settings |
| Enter | open the focused photo in Edit | ⌘O | Add folder… |
| ⌘A / ⇧⌘A | select all / none (grid, filmstrip) | A | Auto |
| W | white balance picker | ⌘+ or ⌘= / ⌘− | zoom in / zoom out |
| Backspace | reset the focused control to its S01 default | ⌥← ⌥→ ⌥↑ ⌥↓ | pan by 10 % of the view when zoomed past Fit |
| ⇧← / ⇧→ | extend the selection (on a slider: 10 steps) | ⇧⌘I | Import from card… (Card) |
| ⌥⌘U | Upscale… | B | retouch tool (Mac app) |
| [ / ] | retouch open: smaller / larger brush | H | retouch open: show or hide the spots |
| Backspace (retouch open) | remove the selected spot | M | masks tool (Mac app) |
| Backspace (masks open, on the photo or a mask's row) | delete the selected mask | | |
| ⌘[ / ⌘] | rotate left / right | ⌥⌘R | reset all |
| ⌘F | focus the preset search | ⇧⌘P | Presets |
| ⌥⌘S | Export / Sync workspace, Sync tab | Esc | close dialog or overlay; Back from Presets, Settings, Card |
| ⌃1 … ⌃5 | open version 1 to 5 of the photo, by its place in the strip (Mac app, Edit; from any focus but a text field) | | |
| Tab / ⇧Tab | next / previous focus stop | Space | on a button or switch: press it; on a focused tile: toggle its selection |

Single-letter keys, digits, Enter and bare ← → act only while focus is on the grid, the filmstrip or the photo canvas,
and no dialog is open. In a text field the standard editing keys (including ⌘Z) act on the text. On a focused slider
← → nudge it and do not change the photo. Every action reachable by key is also reachable by mouse, and the other way.

**Mouse on the photo (Mac app).** A double-click goes from Fit to 1:1 with the clicked point kept under the pointer, and from
any other zoom back to Fit. It is no edit, and does nothing under Crop, Retouch, Masks and the white balance picker. The shortcut
sheet lists it, and the preset card's context menu, beside the keys.

**Selection.** Click selects one; ⇧-click selects a range; ⌘-click toggles; ⇧-arrow extends; Space toggles the focused
tile. **Keyboard routes for mouse actions.** Preset preview runs on keyboard focus as well as on hover. The white
balance picker: Enter picks the centre of the view, and ⌥-arrows move the view first.

### 2.6 Speed (blueprint §3.6c item 4)
Grid and filmstrip mount only visible items plus S04's prefetch (±20); thumbnails come from S04's cache through the
asset protocol; nothing decodes on the UI thread; preview frames follow S03's latest-wins rule. Gate: a
1,000-photo folder scrolls with no dropped frame on the owner's Mac (frame time recorded, S11).

### 2.7 Views
Every view obeys: one obvious next step per state (blueprint §3.2a item 5); status as icon + text, never colour alone;
colours only from `design/themes.json` tokens; minimum window 1100 × 700 (S09). Errors use the surface of S09 §3.4
(§4). Job progress shows done of total, failed count and Cancel, with `role="progressbar"`, `aria-valuenow` and
`aria-valuetext` (HANDOVER). "Help line" is the strip at the bottom of the window.

#### 2.7.1 Start
- **Purpose, regions.** Shows v1 migration progress and start-up errors before a workspace opens. One centred card on `bg`: message, progress bar, buttons.
- **States → next step.** loading (`library_migrate_v1` running; "done of total") → Cancel not offered (not cancellable). first run (no v1 data, `last_folder` unset) → Start is skipped: Library opens on its empty state (S09 §2.8). normal, after migration → S01's summary line "Imported edits from N shoots (M photos). K skipped — show details." and "Continue". error → S01's text with Quit; Retry for `E_LIBRARY_BUSY` and a failed migration.
- **Commands, events.** `library_migrate_v1`, `library_folders`, `settings_get`, `local_get` (`last_folder`); `job_progress`, `job_done`, `job_failed`.
- **Keys, access.** Enter presses the default button; Esc does nothing. The message has `role="status"`; on error the first button takes focus. **Brief:** draw the card in three states (migration progress, summary with Continue, error with Retry and Quit), 480 × 240 px, centred.

#### 2.7.2 Library
- **Purpose, regions.** Find, rate and select photos. Top bar; left Folders (`library_folders`, offline folders marked "offline") and Smart lists (Not yet edited: edited no; Edited, not exported: edited yes and export state `left` or `changed`; Suggested rejects: the result of `card_cull`); centre filter chips (no number on a chip), the result count in the grid header, sort, thumbnail size and the grid; right selection actions and Info card; bottom help line. Wireframe: `design/wireframes/v2-edit-library.html`.
- **States → next step.** empty, no folder → "Add folder…"; once a folder is added `last_folder` is set at once, the scan job starts and the grid fills as `library_changed` arrives, without waiting for `job_done`. empty, folder without photos → "No photos here. Choose another folder." with "Add folder…". empty, filter without match → "No photo matches" with "Show all". loading → names and base thumbnails at once, a neutral tile until a thumbnail exists; a rating, flag or edit on a `Pending` photo runs `library_ensure_hashed` first (one at a time; on `E_JOB_BUSY` the UI waits for the next `job_done`, never fails), the tile shows a spinner after 200 ms, and actions on that photo queue in order and apply after its hash; `E_FILE_UNREADABLE` drops that photo's queued actions, the tile shows "Unreadable" and one toast names the count; next step: keep browsing. normal → select, then "Open in Edit". error: "cannot open" tile (S04) → open another photo. offline folder → shown with its last contents; "Reconnect the drive" in the help line. busy: a scan or hash job shows "Reading folder… n of total, k failed" in the top bar with Cancel; milestones go to a `role="status"` live region, errors to `role="alert"`.
- **Status chips (Mac app; asked for in the approved flow plan, wording and layout still to be judged by the owner).** Under a trip's name in Folders, at most two chips from `Trip.status` (`library_trips`): the core's `next` first (To cull, To edit, N to export, To back up, Card can be freed, Done), then at most one other fact (N to export when the card can go first, or Backed up: RAW files, edits and exports all saved). Read again after every job, change and window focus. A folder added with "Add folder…" is no trip and has none. The open trip's step bar is over the grid (S13 §3.8).
- **Commands, events.** `library_add_folder`, `library_remove_folder`, `library_folders`, `library_scan`, `library_hash_pending`, `library_ensure_hashed`, `library_query`, `library_thumbnail`, `library_export_state`, `library_export_counts`, `library_set_rating` (N photos = N calls; S09 has no batch rating command), `library_set_flag`, `library_metadata`, `workflow_apply_preset_batch`, `workflow_paste_batch`, `workflow_auto_batch`, `library_undo_batch`, `job_cancel`, `settings_get`, `settings_set` (`show_paired_jpegs`), `local_set` (`last_folder`), `card_cull`; `library_changed`, `photo_hashed`, `job_*`, `settings_changed`.
- **Keys, access.** Arrows move the focused tile; ⇧-arrow, Space, ⌘A, ⇧⌘A select (§2.5); Enter or E opens Edit; 0–5, P, X, U on the selection; ⌘Z and ⇧⌘Z undo and redo the last rating or flag on every photo it changed (kept in memory until the folder changes), and a toast says what was undone and on how many photos; a change on more than one photo shows a toast with Undo; ⌘O; ⇧⌘I; ⇧⌘V and ⌘V on the selection. Grid is one tab stop with arrow-key movement; each tile's label is file name, rating and states; badges are icon + text on a solid `bg` chip; filter chips are toggle buttons with `aria-pressed`; targets ≥ 24 × 24 px.

#### 2.7.3 Edit
**Mac app:** changed by S15 §3.1: the layout, the tools, the version strip (now a menu) and the focus order below.

- **Purpose, regions.** Edit one photo. Top bar (Undo, Redo, Before / After, sync status, Export…); left presets panel (search, groups, `strength`, Save / Share / Import, History); tool strip (Crop, Level, Rotate, Flip, WB picker, 1:1); centre photo on `photo-surround` with the action bar (Auto, Copy edits, Paste edits…, Apply to N selected, Reset); right histogram, clipping switches, EXIF line, "Why this look", edit groups (§2.2), Panel menu (Customise, Show everything, Reset layout, learning mode), in the Mac app the four tabs of §2.2a; filmstrip; help line.
- **States → next step.** empty, no photo → "Choose a photo in the filmstrip, or press G for the grid." loading → the base thumbnail at once, replaced by the render; spinner on the photo after 200 ms; next step: wait. A `Pending` photo shows the embedded preview (S03) and its sliders enable after its hash. normal → "Auto", then fine-tune. error banner on the photo (§4) → the banner's action, or another photo; rating and flag still work. newer or unreadable document → controls disabled (S05 §2.16); next step "Reset" for unreadable. offline photo → "Offline" badge, edits still work. busy: a batch job shows progress in the top bar with Cancel.
- **Commands, events.** `preview_backend`, `preview_open`, `preview_close`, `preview_render`, `preview_hover`, `preview_histogram`, `preview_explain`, `preview_pick_white`, `library_state`, `library_commit`, `library_undo`, `library_redo`, `library_reset`, `library_restore`, `library_history`, `library_set_rating`, `library_set_flag`, `edit_reset_group`, `edit_before_doc`, `edit_origin_label`, `edit_fine_tune`, `library_query`, `library_thumbnail`, `library_ensure_hashed`, `library_metadata`, `preset_list`, `preset_from_edit`, `preset_install`, `preset_update`, `share_*`, `workflow_paste_batch`, `workflow_apply_preset_batch`, `workflow_auto_batch`, `library_undo_batch`, `auto_reason_parts`, `settings_get`, `settings_set`, `local_set` (`control_usage`); `library_changed`, `preview_notice`, `settings_changed`, `sync_status`, `job_*`. Auto and paste on the active photo commit through `library_commit` (S05 items 9 and 13) and show a returned error (e.g. `E_DOC_NEWER`) in the help line; Auto first runs the core auto-look (`OPEN: needs a one-photo Auto command, e.g. workflow_auto`). ⌘Z after it calls `library_undo` on that photo (one commit is one history entry, S05). "Save as preset…", "Share…" and "Import…" open the Presets dialogs over Edit; their errors appear there.
- **Crop and Level.** Crop has 9 pointer targets: the frame (move), 4 edges and 4 corners. It has a ratio menu (the list from `preview_crop_frame`), Swap (`edit_crop_swap`) and Lock. Picking a ratio fits the largest frame at that ratio centred in the current one (`edit_crop_fit`) and turns Lock on; Free turns Lock off. Lock sends the ratio with every nudge (`edit_crop_nudge` `ratio`). Level is a joystick that writes `geometry.straighten` (−45..45, step 0.1). While cropping or levelling, the photo is rendered with `preview_render` `uncropped` and shows the whole turned picture; the area outside the kept frame is faded. Leaving the tool keeps the crop: Done, R, another tool, Adjust, another photo or version, another view, Copy, Paste and Auto. Only Esc and Cancel drop it. The whole session is one commit; an unchanged crop is none, and a frame over the whole picture is no crop. While the tool is open, undo and redo step through its own changes (a drag, a run of nudges, a slider, a ratio, a swap, a turn, a flip, Reset all) and never through the photo's history, and reset all is the tool's own.
- **Retouch (Mac app).** One tool, three modes: Heal, Clone (copies the source as it is, where Heal matches colour and light) and Red-eye. Opening it ends Before and the split, which stays off while it is open, and a click adds nothing while Before shows. It takes the place of the right panel, as Crop does: Reset all, the mode, Size (1–100, a thousandth of the photo's width each), Soft edge, Show spots, the list of spots, Cancel and Done. A click on empty photo adds a spot (`preview_retouch_point`, and for heal and clone `preview_retouch_source`); a click on a ring selects it; a drag on the solid ring moves the spot with its source, on the dashed ring only the source; elsewhere a drag pans when zoomed in. Rings are drawn from `preview_retouch_marks`. Each gesture is one commit. Cancel puts back the spots there were when the tool opened, as one more commit; Done, B, another tool and leaving the photo keep them. At most 64 spots.
- **Masks (Mac app).** Changes part of the photo. It takes the place of the right panel, as Retouch does, and ends Before and the split in the same way. Top to bottom: Delete all; Add (Linear, Radial, Brush, People, Sky); the list of at most 8 masks, each with on/off and a menu with Duplicate, Reset adjustments and Delete; Show mask; the brush's Size and Soft edge while it is on; Exposure, Highlights, Shadows, Temperature and Amount; More with Contrast, Whites, Blacks, Tint, Saturation, Brightness from and to; Area with an oval's Soft edge, "Add with brush", "Erase with brush" and Invert; Cancel and Done. Every change is one `edit_local` (S05 item 19) on the document as it is then, one at a time.
  - *On the photo.* Linear has a handle at each end and one between them that moves both; Radial has its centre and four ends, which size and turn it. Handles are drawn from `preview_local_marks` and moved through `preview_local_points`. With the brush on a drag paints: the app draws the path, and the core stores the stroke on release. Elsewhere a drag pans when zoomed in. A gesture, on the photo or on a slider, is one commit, which waits for the core's last answer.
  - *Show mask* tints the selected mask. It goes on by itself for a new mask and for one whose adjustments are all 0 when its shape is moved or painted, and off when an adjustment or Amount moves.
  - *People and Sky.* Without the people model, People adds nothing and shows the download of Settings › Extras. A mask that is not in the picture says why in its row: the download is missing, no person was found, or another model made it. Sky needs no download: the core places a linear mask over the sky, and the list calls it Linear.
  - *Selection.* Turning a mask on or off and Reset adjustments leave the selected mask and the brush as they are; a copy is selected, with the brush off.
  - *Leaving.* Cancel puts back the masks there were when the tool opened, as one more commit; Done, M, another tool and leaving the photo keep them. Another photo or version opens once the last change is answered and saved. With no answer for about 10 s the photo opens and a message says that the change was not saved; a version stays open.
- **Versions strip (Mac app).** One row over the photo, the same height in every state. A photo with one version shows only "+"; with 2 or more, a chip per version in slot order (the open one selected), "+", and at the right "3 of 5"; at 5 the "+" goes. A click opens a version, "+" adds a copy of the open edit and starts its rename, a double-click renames (Return or leaving the field saves, Esc cancels, a refusal is a toast). The context menu has Rename, Duplicate, "Copy edits from" (on the open chip only, since the open version takes the edits) and Delete version…, which asks first; Photo › Version in the menu bar does the same for the open version. A pending commit is saved before the version command goes, and if that save fails the version stays open. The strip is off, but shown, under Retouch, Masks and the picker and during a batch. Under Crop it works, and the crop is kept in the version being left. The filmstrip marks a photo with 2 or more versions with the count. Rules and errors: S05 item 18.
- **Keys, access.** §2.5: E, G, ⌃1 … ⌃5, ← →, ⌘Z, ⇧⌘Z, ⌘C, ⌘V, ⇧⌘V, `\`, Y, Z, J, R, A, W, ⌘+, ⌘=, ⌘−, ⌥-arrows, ⌘[, ⌘], ⌥⌘R, ⌘F, 0–5, P, X, U. Every slider is a range input with label, value text and arrow steps (§2.2); double-click or Backspace resets it; "?" per control (S12 text); the help line is a polite live region; crop handles, corner handles included, have key equivalents (arrows move, Shift = larger step); photo alt text is file name and states; `prefers-reduced-motion` stops transitions. The strip is a group "Versions": ← → move along it, Return opens, Esc goes to the photo; a chip reads "B&W, version 2 of 3, selected". Focus order: top bar, presets panel, tool strip, versions strip, photo, action bar, right panel (top to bottom), filmstrip, help line.

#### 2.7.4 Presets
- **Purpose, regions.** Manage the preset collection. Left groups (My presets, built-in groups, "Community — coming soon", a row that does nothing when activated); centre list with live thumbnails, name, "by @creator · licence"; right detail: credit and lineage, usage count, Favourite, Hide, Delete, Update, Share…; top Import….
- **States → next step.** empty, no own preset → "No presets of your own yet. Save one from the Edit view." and the built-ins listed. loading → rows appear, thumbnails fill in. normal → pick a preset; Share…. error → import dialog with the owning sheet's text; "Presets with problems" list in a dialog (S06). busy: none (all quick commands).
- **Commands, events.** `preset_list`, `preset_install`, `preset_update`, `preset_delete`, `preset_from_edit`, `library_preset_usage`, `share_credit`, `open_external` (after the UI's confirm dialog with the full URL), `share_import_path`, `share_export_path`, `share_to_code`, `share_from_code`, `share_qr_png` (share by QR), `settings_get`, `settings_set` (`favourite_presets`, `hidden_presets`, `author_name`); `settings_changed`.
- **Keys, access.** ⇧⌘P opens; ⌘F search; Esc back. Preset text and file names render as text, never HTML (S09 §3.8); lineage is a list, not a picture; confirm dialogs follow HANDOVER (focus trapped, Esc cancels). **Brief:** draw the list view, the share dialog (file, code, QR tabs; QR too long state), the import dialog (file chooser, paste code, error) and the credit card; 1100 × 700.

#### 2.7.5 Export
- **Purpose, regions.** Write finished files. Left: settings form (`dest`, `format`: JPEG, 16-bit TIFF, 16-bit PNG; `quality`, `resize`, `enlarge`, `name`, `metadata`, `scope`, `every_version` (Mac app: "Export every version"), `jobs`; S08), centre: plan summary (count, "n unchanged skipped", warnings), right or bottom: run progress and results.
- **States → next step.** empty, scope holds 0 photos → "Nothing to export. Choose photos in Library, or change the scope." and "Go to Library". normal → "Export N photos". loading (planning) → "Checking…" → wait. busy (running) → progress with Cancel. done → results list with failures and "show details"; next step "Open folder" or "Export more"; Mac app: the trip's next step from `library_trip_status` as the main button, those two as links. error → §4.
- **Commands, events.** `settings_get`, `settings_set` (`export_settings`), `local_get`, `local_set` (`export_dest`), `export_plan`, `export_run`, `library_export_counts`, `job_cancel`; `job_progress`, `job_done`, `job_failed`, `library_changed`.
- **Keys, access.** ⌘E opens the tab; Enter runs when the run button has focus. Each field has a label and its inline error text next to it; progress as §2.7. **Brief:** draw empty, plan ready (with the `format` choice), running (progress, Cancel), done with 2 failures, error on `dest`; two columns, form 360 px wide.

#### 2.7.6 Sync
- **Purpose, regions.** Keep edits and originals in step with a cloud drive. Top: status line (`SyncStatus`); left: setup (provider choice, "Connect"); centre: plan list (what will change, in S07's texts) with "Sync"; right: preset-deletion proposals with S07's Delete / Keep buttons; conflicts (`losers`) as a read-only list that links to the photo's History; "Could not sync (n)" list; "Cloud files": originals that are only in the cloud, each with "Download original" and "Remove from cloud…"; "Cloud trash" with "Empty cloud trash…". Each destructive action runs plan → an `alertdialog` with S07's counts and texts → apply as a job.
- **States → next step.** empty, not set up → "Connect a cloud drive". busy, setup → "Waiting for sign-in…" with Cancel. normal, planned → "Review" then confirm dialog then "Sync". busy, running → progress, the Sync button shows the running sync. offline → help line, "Try again". error → §4.
- **Commands, events.** `sync_setup`, `sync_plan`, `sync_status`, `sync_list`, `sync_run`, `sync_answer`, `sync_keep_in_cloud`, `sync_remove_from_cloud_plan`, `sync_remove_from_cloud_apply`, `sync_empty_trash_plan`, `sync_empty_trash_apply`, `sync_download_original`, `sync_set_folder_originals`, `sync_set_mode`, `job_cancel`; `sync_status`, `job_*`, `library_changed`.
- **Keys, access.** ⌥⌘S opens the tab. Every destructive step uses `role="alertdialog"`, focus trapped, first focus on Cancel, Enter never confirms the destructive choice (HANDOVER). **Brief:** draw not set up, sign-in wait, plan with a conflict list, "Cloud files" and "Cloud trash" regions, confirm dialog, and the result after apply with a hash skipped for `E_SYNC_LAST_COPY`, running, offline; centre list 640 px wide.

#### 2.7.7 Settings
- **Purpose, regions.** Change app settings. One column: Appearance (`theme`: System, Light, Dark, High contrast), Learning mode (switch), Panel (Show everything, Reset layout), Photos (`show_paired_jpegs`), Credit (`author_name`), Extras (Mac app: each optional model with what it is for, size, licence, state and Download, Cancel or "Remove…" with a confirmation; nothing downloads without a click), Library copies (Mac app: last copy, the list, "Restore…" with a confirmation, S04 items 35–38), Paths (`app_paths`: data, cache and log folders), About and licences (text bundled with the app).
- **States → next step.** normal only; a change applies at once. error → inline by the control (`E_ARG`); the old value stays. Extras: not installed → Download; downloading → "40 of 176 MB" with Cancel, which goes back to Download; failed or offline → the core's sentence with "Try again"; installed → "Installed" and "Remove…"; "Not available in this build". One download at a time; it goes on when Settings is left. (`S10-A74`)
- **Commands, events.** `settings_get`, `settings_set`, `local_get`, `local_set`, `app_paths`; `models_status`, `model_fetch`, `model_remove`; `settings_changed`.
- **Keys, access.** ⌘, opens; Esc back. The UI also keeps the effective theme in `localStorage`; a bundled script loaded before the app bundle (allowed by S09's CSP) reads it and sets the theme class before first paint, and `settings_changed` keeps that copy in step. Each switch has a label and state text. **Brief:** draw the column in the four themes' modes at 560 px wide, with the notice shown after Reset layout.

#### 2.7.8 Card
- **Purpose, regions.** Run the v1 card flows as screens: Import, Cull, Back up, Free card. Step bar on top; one step per screen; each destructive step is plan → confirm → apply, never a skip.
- **States, commands.** `card_import`, `card_cull`, `card_backup_plan`, `card_backup_apply`, `card_free_plan`, `card_free_apply`; `job_*` for progress; errors arrive as `E_V1` with v1's text (S09 §3.3). HANDOVER §Screens lists what each step must handle: no card, progress, failed files with retry, offline, "Keep a local copy instead".
- **Any trip, one flow (owner, 2026-12-23).** Back up and Free card work on any trip of the Library, not only this session's import. Back up covers RAW files, edits and exports; the exports destination is asked each time, `backup_dest_exports` preselected. An empty free-card plan with `freed` means done, not "nothing can be freed". The step bar and the primary button show `TripStatus` and never work out a step themselves (S13 §3.8).
- **Mac app.** Card holds Import, Cull and Free card; Back up is a screen of its own, opened from the step bar.
- **Backups.** Past backups (`backup_runs`), newest first, with their state; `backup_check` for one or all (`unreachable` = the drive is not connected, not damage); restore is plan → confirm → apply and says how many photos keep their current edits.
- **Keys, access.** P, X, U, Z, ← → in Cull as in §2.5; Esc back. Free-card confirm: `role="alertdialog"`, initial focus on Cancel, Enter never deletes, danger button at the far end (HANDOVER). **Brief:** draw the step bar, each step's empty, running and error state, and the confirm dialog; 1100 × 700.

#### 2.7.9 Upscale…
- **Purpose, regions.** Enlarge one or more photos. A dialog: source photos, scale, engine (Standard or a downloaded model), model card, Cancel and "Enlarge".
- **States, commands.** `upscale_models` (model list and cards), `upscale_fetch` (download, job), `upscale_run` (job), `upscale_output_size` (size shown before the run), `local_get` (`export_dest`, the default `dest_dir`); `job_*`. Built in Phase 7. States: no model → "Standard" only and "Download a model"; downloading → progress with Cancel; ready → "Enlarge".
- **Keys, access.** Esc closes. Focus trapped, initial focus on the first field. **Brief:** draw the dialog with no model, model downloading, ready, error; 520 × 360 px.

## 3. Data and API contract

Settings used: `theme`, `learning_mode`, `panel_layout`, `control_usage`, `control_usage_gen` (S09 §3.7), plus the keys named
in §2.7. One new command, `edit_fine_tune` (S09 §3.1; core `edit::fine_tune`, §2.2a), and its `FineTune` type; no new error code. Each `OPEN` in this sheet is for the orchestrator. Error surfaces follow
S09 §3.4; this sheet moves one, with its reason: `E_ARG` from `open_external` shows as a toast, because that call has no
control to show it by.

## 4. Failure modes

Every view can also receive `E_IPC_ARG` and `E_INTERNAL` (toast "Something went wrong. Please try again."; the window
stays open) and `E_JOB_BUSY` on a job command (toast "This is already running."; the running job continues; the UI's own `library_ensure_hashed` waits for the next `job_done` instead). Below:
the other codes per view. "Text" is the `message` of the owning sheet.

| View | Codes | The user sees | State left |
|---|---|---|---|
| Start | `E_LIBRARY_NEWER`, `E_LIBRARY_IO`; `E_LIBRARY_BUSY`; migrate `job_failed` | start screen: S01's text and Quit; Retry too for `E_LIBRARY_BUSY` and `job_failed` | nothing written; no workspace opens |
| Start | `E_MIGRATE_ROW` | summary line "K skipped — show details."; details in a dialog | workspace opens |
| Library | `E_FOLDER_MISSING`, `E_FOLDER_DENIED`, `E_FOLDER_NESTED` | dialog with the text | folder list unchanged; a missing folder shows offline |
| Library | `E_FILE_UNREADABLE`, `E_FORMAT_UNSUPPORTED`; `E_PHOTO_UNKNOWN` | "cannot open" tile ("Unreadable" on a pending photo); toast on an action or with the text; one toast names the count of dropped queued actions | tile stays in the grid; grid read again; that photo's queued actions dropped |
| Library | `E_LIBRARY_BUSY` | dialog with S01's text | view read again at the next success or window focus |
| Library | `E_DOC_NEWER`, `E_DOC_PARSE`, `E_BATCH_STALE`, `E_FILE_UNREADABLE`, `E_PHOTO_UNKNOWN`, `E_DECODE_UNSUPPORTED`, `E_DECODE_CORRUPT`, `E_RENDER_IO` (auto batch) skipped in a batch | "show details" dialog after the batch | other photos changed; Undo offered |
| Library | `E_ARG`, `E_PRESET_MISSING`, `E_DOC_INVALID`, `E_DOC_RANGE` refusing a whole batch | dialog with the text | no photo changed; no Undo |
| Edit | `E_DOC_NEWER`, `E_DOC_PARSE` | banner on the photo with S01's text | controls disabled (S05 §2.16); rating and flag work |
| Edit | `E_PRESET_MISSING` | banner on the photo with S01's text | controls keep working (S05-A33) |
| Edit | `E_DOC_INVALID`, `E_DOC_RANGE`, `E_ARG` | inline by the control | nothing committed; control shows the stored value |
| Edit | `E_DECODE_UNSUPPORTED`, `E_DECODE_CORRUPT`, `E_LUT_MISSING`, `E_RENDER_IO`, `E_RENDER_ENCODE` | banner on the photo | last good frame or base thumbnail stays |
| Edit | `E_PICK_UNUSABLE`; `E_PREVIEW_GPU_LOST` | help line (the last once, `preview_notice`) | nothing changed; slower preview continues |
| Edit | `E_FILE_UNREADABLE` | banner on the photo with S04's text | nothing written; rating and flag still work |
| Edit | `E_HISTORY_UNKNOWN` | toast "That history entry no longer exists." | nothing written; History list read again |
| Edit | `E_PREVIEW_MEMORY` | banner by `context` (S03's two texts) | `open`: no session created, base thumbnail shown; `level`: session open, last good frame stays |
| Edit | `E_PREVIEW_SESSION` | nothing; the photo is opened again | drawn frame stays; logged |
| Edit | `E_PREVIEW_SUPERSEDED` | nothing; the answer is dropped | drawn frame stays; no other action |
| Edit | `E_LIBRARY_BUSY` | dialog with S01's text | the re-read wins; the control returns to the stored value |
| Edit | any Presets code from "Save as preset…", "Share…", "Import…" | in the Presets dialogs opened over Edit (rows below) | as the Presets rows |
| Presets | `E_PRESET_INVALID`, `E_PRESET_NEWER`, `E_SHARE_CORRUPT`, `E_SHARE_NEWER`, `E_SHARE_TOO_LARGE`, `E_SHARE_ARCHIVE`, `E_QR_NOT_FOUND` | import dialog with the text | nothing installed |
| Presets | `E_SHARE_QR_TOO_LONG`, `E_SHARE_LUT`, `E_PRESET_RESERVED_ID` | share dialog; "Presets with problems" list | nothing written |
| Presets | `E_PRESET_BUILTIN`, `E_PRESET_UNKNOWN`, `E_PRESET_IO`; `E_ARG` from `open_external` | toast; for `why: "exists"` a replace prompt; `E_ARG` toast (moved, §3) | list read again; nothing opens |
| Export | `E_EXPORT_SETTING`, `E_EXPORT_NAME`, `E_EXPORT_DEST`; (Phase 7) `E_UPSCALE_NO_MODEL` by the Enlarge method | inline by the control | nothing written; setting not saved |
| Export | `E_EXPORT_DISK_FULL`, `E_EXPORT_BUSY` | dialog | finished files stay (S08) |
| Export | `E_EXPORT_WOULD_OVERWRITE`, `E_EXPORT_OFFLINE`, `E_EXPORT_PLAN`, `E_MODEL_MISSING` (S08 item 22); per-photo `E_DOC_*`, `E_PRESET_MISSING`, `E_FILE_UNREADABLE`, `E_FORMAT_UNSUPPORTED`, `E_PHOTO_UNKNOWN`, `E_DECODE_*`, `E_LUT_MISSING`, `E_RENDER_IO`, `E_RENDER_ENCODE`, and (Phase 7) `E_UPSCALE_TOO_LARGE`, `E_UPSCALE_MEMORY`, `E_UPSCALE_NO_MODEL`, `E_UPSCALE_HASH`, `E_ARG` (from `output_size`) | "show details" dialog after the run | other photos exported |
| Export | `E_LIBRARY_IO`, `E_LIBRARY_BUSY` | dialog with S01's text | plan: nothing written; run: stops, written files stay (S08 §4) |
| Sync | `E_SYNC_OFFLINE`; `E_SYNC_BUSY` | help line; nothing (the button shows the running sync) | nothing synced; a running sync continues |
| Sync | `E_SYNC_AUTH` (with its sign-in button), `E_SYNC_QUOTA`, `E_SYNC_RCLONE`, `E_SYNC_NEWER` | dialog | nothing written on a failed setup |
| Sync | `E_SYNC_SIDECAR_INVALID`, `E_SYNC_VERIFY`, `E_SYNC_ORIGINAL_MISMATCH` | "Could not sync (n)" list in a dialog | other photos synced |
| Sync | `E_SYNC_DOWNLOAD`; `E_SYNC_PLAN`; `E_SYNC_LAST_COPY` | toast; the plan's confirm dialog; result dialog after the apply job (S10-A54) | nothing removed for that hash; others removed |
| Sync | `E_LIBRARY_IO`, `E_LIBRARY_BUSY` | dialog with S01's text | the call fails as a whole; nothing synced by it |
| Sync | `E_PHOTO_UNKNOWN`, `E_ARG` (unknown folder, plan item or answer key) | toast with S01's text | nothing written; view read again |
| Settings | `E_ARG`, `E_EXPORT_SETTING` | inline by the control | nothing written; `rev` unchanged |
| Settings | `E_MODEL_OFFLINE`, `E_MODEL_DOWNLOAD`, `E_MODEL_HASH`, `E_MODEL_DISK`; `E_JOB_BUSY` for a model | the core's sentence in the model's row, a toast when Settings is not open; after a refusal the list is read again, and a row that turns out installed or downloading shows that instead | no part of the file stays; a removal refused leaves the model |
| Card | `E_V1` (S09 §3.3) | v1's text in the step's error area | as v1: nothing is deleted before the confirmed apply |
| Upscale… | `E_UPSCALE_NO_MODEL`, `E_UPSCALE_DOWNLOAD`, `E_UPSCALE_HASH`, `E_UPSCALE_MEMORY`, `E_UPSCALE_TOO_LARGE` | S12's text in the dialog; surfaces per S12 | dialog stays open; no output written |
| Upscale… | `E_ARG` (dest folder inside app data); `E_EXPORT_BUSY`, `E_LIBRARY_BUSY`, `E_EXPORT_DISK_FULL`, `E_RENDER_IO` | inline by the folder; dialog with the owning sheet's text (S12 §4) | dialog stays open; no output written; tmp and lone sidecar removed |

## 5. Acceptance cases

Cases are component tests unless the text says "checklist". S11 decides the final split.

| Id | Case |
|---|---|
| S10-A1 | First run (empty library, no v1 data, `last_folder` unset): the app opens Library's empty state with "Add folder…", not Start; `learning_mode` is true. Pressing the button opens the folder dialog. After a folder is added, `last_folder` is set at once, the scan job starts and tiles appear on `library_changed` before `job_done`. |
| S10-A2 | Start with a library at `schema_version` 2 (`E_LIBRARY_NEWER`): Start shows S01's text and Quit only; no Retry; no workspace in the tab order. |
| S10-A3 | Start with `E_LIBRARY_BUSY`: S01's text, Retry and Quit; after the lock is released, Retry opens Library. |
| S10-A4 | Migration `job_progress` 0 of 1 then `job_done`: the progress bar has `aria-valuenow` 0 then 1 and `aria-valuetext` "0 of 1"; then the summary line with the numbers of `MigrationReport`; "Continue" opens Library. |
| S10-A5 | Library with no folders (`last_folder` unset, no v1 data): "Add folder…" is shown and has focus; no grid; filter chips hidden; the grid header shows no count. |
| S10-A6 | Library with a filter "rating ≥ 5" and no match: "No photo matches" and "Show all"; pressing it clears the filter and the grid shows all photos. |
| S10-A7 | `library_add_folder` of a folder inside an added folder: dialog with `E_FOLDER_NESTED` text; the folder list is unchanged. |
| S10-A8 | A folder whose path is gone: listed with "offline" text and its last photos; `library_scan` gives `E_FOLDER_MISSING` and a dialog; nothing is removed. |
| S10-A9 | A 0-byte RAW in a folder: its tile shows "cannot open" (icon + text) and stays after a re-read. |
| S10-A10 | Edit opened with no active photo: the sentence "Choose a photo in the filmstrip, or press G for the grid." and no controls enabled. |
| S10-A11 | Edit on a corrupt RAW (`E_DECODE_CORRUPT`): banner on the photo with the text; base thumbnail stays; keys 3 and P still set rating 3 and pick. |
| S10-A12 | Edit on a photo with a newer document (`E_DOC_NEWER`): every edit control is disabled; rating and flag work; Auto, Paste and Reset all are disabled. |
| S10-A13 | Presets with no own preset: "No presets of your own yet. Save one from the Edit view."; built-ins are listed; activating "Community — coming soon" changes nothing. |
| S10-A14 | Import of a PNG with no preset QR code (`E_QR_NOT_FOUND`): import dialog with the text; `preset_list` is unchanged. |
| S10-A15 | Export with `scope` holding 0 photos: "Nothing to export…" and "Go to Library"; the run button is disabled. |
| S10-A16 | Export with a `dest` that does not exist (`E_EXPORT_DEST`): text inline by the `dest` field; the run button is disabled until the field is valid. |
| S10-A17 | Sync not set up: "Connect a cloud drive" is the only primary button; with `E_SYNC_OFFLINE` the help line shows its text and "Try again" is shown. |
| S10-A18 | `E_SYNC_AUTH` during `sync_setup`: dialog with the text and its sign-in button; after Cancel the Sync view shows "not set up". |
| S10-A19 | Settings, mocked wrapper: choosing "Dark" calls `settings_set` for `theme`, applies at once and updates the `localStorage` copy; a `settings_changed` for `theme` updates that copy; an invalid value shows `E_ARG` inline and keeps the old theme. Checklist (real window): after a restart there is no flash of the wrong theme before first paint. |
| S10-A20 | Edit on first run (counts empty): front controls are exactly Auto, Exposure, Contrast, Highlights, Shadows, Subject light (Light); Preset, picker, Temperature, Tint (White balance, which has no "More"); Vibrance, Saturation (Colour); Detail, Effects, Optics show a header only, and opening one shows all its controls in table order. All four without "More" do so also with one of their controls in `pinned` or `hidden`. "More" appears only when it hides two or more controls behind at least one front control; otherwise every control of the section is at the front (owner, 2026-12-14). |
| S10-A21 | "More" in Light shows Whites, Blacks, Midtone balance, Tone curve in that order after one click; it stays open when another group is used; after a restart it is closed. |
| S10-A22 | Changing Whites 10 times in one run: `control_usage["basic.whites"]` rises by 1 in that run. |
| S10-A23 | Counts Whites 2, then a run in which Whites changes (3): at the next start Whites is in `promoted` and at the end of `pinned`, and shows last in Light's front list; Exposure and the other front controls keep their places. With count 2 nothing is promoted. |
| S10-A24 | Counts Clarity 9, Whites 5, HSL 4, Blacks 3: start promotes Whites and HSL only (Clarity is in Detail, which always shows everything); the notice reads "Added Whites and HSL to the panel because you use them often. Undo"; the next start promotes Blacks. |
| S10-A25 | Counts Blacks 3, Whites 3, HSL 3: start promotes Whites and Blacks (table order); HSL waits for the next start. |
| S10-A26 | Pressing Undo on the notice: Whites and HSL leave `promoted` and `pinned`, enter `hidden`, show under "More"; with counts 9 at the next start neither is promoted. |
| S10-A27 | Context menu on HSL, "Pin": HSL is in `pinned` and last in Colour's front list at once. "Unpin" on Contrast: Contrast is in `hidden` and shows under "More"; pinning it again removes it from `hidden`. The menu of a White balance, Detail, Effects or Optics control has neither, and "Customise" does not list them. With only one control of Colour before "More" that one has no "Unpin" and its "Customise" switch is off limits; the others have "Pin". A stored layout with every front control of Colour in `hidden` shows the default ones. |
| S10-A28 | "Show everything" with `hidden` = [Contrast] and `pinned` = [HSL]: `pinned` holds every panel control id of §2.2 (not `strength`, geometry or the spots), `hidden` is empty, every control is in front; Undo on the notice restores `pinned` = [HSL] and `hidden` = [Contrast]. |
| S10-A29 | "Reset layout" with pinned HSL, hidden Contrast, promoted Whites, `reset_gen` 0 and counts {Whites 4}: the three arrays are empty, `reset_gen` is 1, counts are 0, `control_usage_gen` is 1 in the same step, the default set shows; Undo on the notice restores the three arrays, the counts, `reset_gen` 0 and `control_usage_gen` 0. |
| S10-A30 | Device A resets (`reset_gen` 1). Device B has `control_usage_gen` 0 and Whites 5. B starts with the new layout: counts become 0, `control_usage_gen` becomes 1, nothing is promoted. |
| S10-A31 | While the app runs, a `settings_changed` with `panel_layout` and a Whites count that reaches 3 change nothing on screen; after a restart the remote layout shows and the count is used. |
| S10-A32 | Keys with focus in the preset search field: typing "p", "x", "e", "g", "z" and "3" adds those characters; no flag, rating or view changes; ⌘Z undoes the text, not the edit. |
| S10-A33 | Library keys: G Library, E Edit, Enter opens the focused photo, ← → move, 0–5 rate (3 sets rating 3 on all selected), P, X, U set the flag, ⌘Z puts back the last rating or flag of every photo it changed and ⇧⌘Z sets it again, ⌘A selects all, ⇧⌘A none, ⌘O opens the folder dialog. |
| S10-A34 | Edit keys: `\` shows before while held and the photo returns on release; Y toggles the split; Z toggles Fit and 1:1; J toggles both clipping overlays; R opens crop, and R again keeps it; 0–5 rate the open photo; A runs the core auto-look on the active photo and commits it through `library_commit` with origin `auto` (one commit; a returned error shows in the help line); W starts the picker; ⌘+, ⌘= and ⌘− zoom; ⌥-arrows pan by 10 % of the view when zoomed past Fit; ⌘[ and ⌘] rotate; `library_history` is unchanged by `\`, Y, Z, J. |
| S10-A35 | ⌘Z after that Auto calls `library_undo` on that photo (one history entry); ⌘Z and ⇧⌘Z undo and redo the active photo; at the start of history the help line says "Nothing to undo"; ⌘C then ⇧⌘V opens the picker with the six default groups ticked; with none ticked the Paste button is disabled. |
| S10-A36 | ⌘E opens the Export tab; ⌥⌘S the Sync tab; ⌘, Settings; ⇧⌘P Presets; Esc returns from each; `?` opens the shortcut overlay listing every row of §2.5; Esc closes it and focus returns to the previous element. |
| S10-A37 | A test over the §2.5 table: no key combination appears twice; none is ⌘Q, ⌘W, ⌘H, ⌘M, ⌘Tab or ⌘Space; each has a menu item; bare keys are not registered as menu accelerators. |
| S10-A38 | A focused exposure slider at 0: → gives +0.05 EV, ⇧→ gives +0.5 EV, neither changes the photo; Backspace and double-click each commit the S01 default (one commit, origin `edit`); on `optics.distortion` reset gives "on". |
| S10-A39 | Focus order in Edit (Tab from the top bar): top bar, presets panel, tool strip, versions strip (Mac app), photo, action bar, right panel top to bottom, filmstrip, help line; the focus ring is 2 px in the `text` colour, contrast ≥ 3:1 with its neighbours. **Mac app:** order changed by S15 §3.1. |
| S10-A40 | Checklist, contrast: for the four theme modes (System follows the OS, Light, Dark, High contrast) `python3 design/check_contrast.py` passes; body text ≥ 4.5:1 (7:1 in High contrast); every status is icon + text; no `accent` text on `bg`. |
| S10-A41 | Checklist, speed gate: a 1,000-photo folder scrolled top to bottom in 5 s on the owner's Mac shows no frame longer than the display's refresh interval (no missed vsync) (the rate is recorded); the recorded frame times go to S11's report. Component test: with 1,000 items at most visible + 40 tiles are mounted. |
| S10-A42 | Edit with 3 photos selected, "Apply to 3 selected" after copying: the picker opens; the result line reads "Pasted to 3 photos. 0 skipped — show details." (S05 §2 item 10) with an "Undo" action; Undo calls `library_undo_batch` and the action disappears. |
| S10-A43 | Layout order: defaults in table order minus `hidden`, then added ones. HSL is pinned; at the next start Whites is promoted: Colour shows Vibrance, Saturation, HSL; Light shows its defaults then Whites; HSL has not moved. A re-pinned Contrast returns to its default slot. |
| S10-A44 | An unknown id "zz.future" is in the synced `panel_layout`: the UI shows no control for it; a hand pin of HSL re-reads `settings_get`, writes `pinned` with HSL and "zz.future" both kept. |
| S10-A45 | A remote `panel_layout` arrives (`settings_changed`) mid-session; then the user pins HSL by hand: the written layout is the remote one plus HSL (fresh read), HSL shows at once, the remote additions show only after restart. |
| S10-A46 | The promotion notice shows the first time Edit opens in a run, not in Library; it disappears on Undo, on Close, and at the next start. |
| S10-A47 | Export with `format` Tiff16 chosen (JPEG, 16-bit TIFF, 16-bit PNG offered): after `export_plan` every plan item's name ends in `.tif`; `settings_set` stored `export_settings.format`. |
| S10-A48 | A dialog is open over Edit; focus is on the photo canvas behind it; pressing X, 3, ← does nothing to the photo's flag, rating or position; after the dialog closes X rejects. |
| S10-A49 | Keyboard only, grid: focus the first tile, Space, ⇧→ four times (5 selected), press 3: five `library_set_rating` calls with 3; ⇧-click, ⌘-click and click give the range, toggle and single selection. |
| S10-A50 | Freshly scanned folder of 20 pending photos: ⌘A then 3 queues a rating per photo behind `library_ensure_hashed`; on `E_JOB_BUSY` the UI waits for the next `job_done`; spinners show after 200 ms; all 20 end with rating 3 and no error toast. |
| S10-A51 | A pending photo opened in Edit shows the embedded preview at once; sliders are disabled until its hash arrives, then enabled. |
| S10-A52 | An unreadable pending file with a queued rating: `E_FILE_UNREADABLE` drops the queued action; the tile shows "Unreadable"; one toast names "1 photo". |
| S10-A53 | Sync, remove from cloud: select a cloud-only original, "Remove from cloud…": `sync_remove_from_cloud_plan` runs, an `alertdialog` shows S07's counts, first focus is Cancel; confirm runs `sync_remove_from_cloud_apply` as a job. |
| S10-A54 | `sync_remove_from_cloud_apply` over two hashes, one with no local file: the job's result lists that hash skipped with `E_SYNC_LAST_COPY` and S07's message, shown in a dialog; the other is removed. |
| S10-A55 | "Download original" on a cloud-only file runs `sync_download_original` as a job with progress; on `job_done` the row leaves "Cloud files". |
| S10-A56 | Device A resets (`reset_gen` 1), changes Whites once, restarts: the count stays 1 (`control_usage_gen` already equals `reset_gen`) and is not zeroed. |
| S10-A57 | Tone curve points (core `edit_curve`): a moved interior point stays between its neighbours (at least 1/1024 apart) and the end points keep x; a point is inserted in x order, never past 16 points or within 1/1024 of another; "Add point" goes to the widest gap (first wins ties); only interior points are removed; a channel back to the diagonal is absent from the document, also after Reset; the drawn samples are the render's own curve table. |
| S10-A58 | Crop nudge (core `edit_crop_nudge`): Move keeps the size inside 0..1; Left and Top keep the far edge; no side gets smaller than 0.05; values are rounded to 1e-4; every result validates as `geometry.crop`; an invalid rect is refused with `E_DOC_INVALID`. |
| S10-A59 | Rotate (core `edit_rotate`): a quarter turn left or right from any stored angle gives (angle ± 90) mod 360, 0 stored as absent, other geometry kept. |
| S10-A60 | Composite controls in `edit_panel`: each control lists the document paths it owns (`fields`): Reset makes them absent and a use of any of them counts for the control; Auto owns none; white balance shows "As shot", "Daylight", "Cloudy", "Shade", "Tungsten", "Fluorescent", "Flash"; HSL has tabs Hue, Saturation, Luminance with 8 sliders each ("Red hue" … "Magenta luminance", -100..100); colour grading has Shadow hue, Shadow strength, Midtone hue, Midtone strength, Highlight hue, Highlight strength, Balance. |
| S10-A61 | Fine-tune values (core `edit::fine_tune`, §2.2a) equal the render: over every bundled preset, strengths 0, 0.5, 1 and 1.5 and random own values, each field's `shown` is the field of `edit::resolve`, `base` is the same with the strength alone, `unset` is the same with the field's own value removed, and the blend rule of the §2.2a table holds; the preset curve is the renderer's table at clamp(s, 0, 1); `lut` is the LUT strength × s; `target_ev` and `auto_wb` are the resolved `normalize`; a preset that is not installed is not an error (`preset_missing`, neutral bases). The explain labels of a single `add` or `replace` control are the totals of the two pushed documents (S12-A13). |
| S10-A62 | Every `edit_panel` field is exactly one of: a fine-tune field with the blend of the §2.2a table, a `curve.*` path, or photo-only; `strength` is not a field; `fields` is in panel order. |
| S10-A63 | Drag, clamp, seed and fallbacks: writing `own = clamp(snap(target − offset))` shows the target within half a step; another strength keeps `own` and moves `shown` by the change of `base`; removing `own` shows `base`; own −40 over a 0..100 add-field with base 40 shows 0 and −101 is refused with `E_DOC_RANGE`; base 150 on a ±100 field shows totals past the track; a split hue is live only with an own saturation and the saturation carries the hue as `seed` unless the photo has its own hue; a preset black and white is not live; replace fields fall back to 1.0, 0, 50 and 1.0 and are never scaled; `preset::from_edit` with all groups, resolved at strength 1, equals `shown` for every in-range `add` and `replace` field (a saved preset value is clamped to the track, so a total past it is not kept) except own `temp` and `tint` (the WB group is never saved). |
| S10-A64 | Manual, in the real `Rawflow.app`: the Look and Fine-tune tabs; picking a card stays on Look; the ticks move when Strength changes; Reset returns a control to its tick; a split hue is disabled while its own saturation is 0, with "From the preset"; black and white is locked on under a black and white preset; the ghost curve is drawn; undo and Auto both update the totals. |
| S10-A65 | Crop corners (core `edit::crop_nudge`): TopLeft, TopRight, BottomLeft and BottomRight move two edges at once; the result is exactly the x and w of the Left (or Right) nudge by `dx` with the y and h of the Top (or Bottom) nudge by `dy`; Move and the four edges are unchanged (fixed values in S10-A58). |
| S10-A66 | Locked crop nudge (core `edit::crop_nudge_lock`): with a crop-fraction ratio `frac` (w/h) every result validates and keeps `frac` within 1e-3 (no drift over repeated nudges); the edge opposite the handle (both for a corner) stays put and the other axis of an edge handle keeps its centre (to 1e-4); no side gets smaller than 0.05; Move is the unlocked Move; a rect more than 2e-3 off `frac` is first fitted to it; `frac` outside 0.05–20 is refused with `E_DOC_RANGE`. |
| S10-A67 | Ratio fit and swap (core `edit::crop_fit`, `crop_swap`, `crop_ratios`): fit gives the largest rect at the ratio centred in the given one (one side as before, ratio within 1e-3, 1e-4 grid; a side under 0.05 grows about the centre to 0.05 and the rect shifts inside); swap turns "a:b" into "b:a" (free: inverts the pixel shape and stays free; original and 1:1 stay) with the largest rect at the new ratio centred on the old centre, so two swaps of a full frame return `[0, 0, 1, 1]`; an unknown id is `E_DOC_INVALID`, a fraction outside 0.05–20 `E_DOC_RANGE`; the menu is the 13 ids of `CROP_RATIOS` in order, with fractions (a:b)/aspect and entries outside 0.05–20 left out. |
| S10-A68 | Manual, in the real `Rawflow.app`: Crop and Level (§2.7.3). Drag the frame, the 4 edges and the 4 corners; pick a ratio, Swap and Lock; turn the level joystick (← → 0.1, ⇧ 1.0, double-click and Backspace reset); the area outside the kept frame is faded while cropping and levelling. |
| S10-A69 | Edited sections (core `edit::edited_sections`, `FineTune.edited`): with a preset and no own values, or only stored defaults (contrast 0, "As shot", a diagonal curve, distortion on), or only `auto_wb` from Auto, the list is empty; contrast, one curve point or subject light gives `light`; a picked white or a white balance preset gives `wb`; one HSL value gives `colour`; sharpening radius 1.0 (the preset's when absent) gives `detail`; distortion off gives `optics`. |
| S10-A70 | Colour tracks (core `edit::panel`): exactly Temperature, Tint, Vibrance, Saturation, the 24 HSL sliders and the three colour-grading hues have a `track` of three or more stops. Temperature runs from blue to amber, Tint from green to magenta, a saturation from grey to its colour, a luminance from dark to light, an HSL hue 30° either side of its colour, and a split hue once round the wheel. |
| S10-A71 | Fine-tune tab (Mac app): the panel's headings are Photo notes, Light, White balance, Colour, Detail, Effects, Optics, in that order; Photo notes starts closed and ↓ meets its line, and once open each "Go to" is a stop, warnings first; "Edited" and Reset follow `FineTune.edited`, Reset is off while the answer is on its way and stays on when there was none; without the people model the button in Subject light's place is a stop, and Return opens Settings; `edit_fine_tune` is also read with Look open; no `preview_faces` goes out until Details shows the close-ups. |
| S10-A72 | Double-click on the photo (Mac app): from Fit the zoom is exactly 1 and the clicked picture point stays under the pointer, or as near as the picture's edge allows; from any other zoom, below Fit too, it is Fit; the document is unchanged and no `library_commit` goes out; with Crop, Retouch, Masks or the white balance picker on nothing changes. |
| S10-A73 | Look tab (Mac app): with a preset ↓ from the tabs meets Strength, then Photo notes; without one Strength is no stop. "Add to favourites" on a card saves `favourite_presets` with `settings_set`: the stored ids and the new one; quick changes are saved in order; a refused save takes the change back; while the stored list has not been read nothing is saved. |
| S10-A74 | Settings › Extras (Mac app): nothing is downloaded before a click, and a second click starts no second one. After the people model is installed or removed, Subject light's row follows at once and the open photo is drawn in a new session, without a restart. A Cancel counts also before the job has its id and is no error. A failure shows the core's words, and is said in a toast when Settings is not open; when the model turns out to be downloaded, or being downloaded, by another rawflow the row shows that and no failure. Downloads count whole megabytes. |
| S10-A75 | Colour grading (Mac app): raising Shadow strength from 0 over a preset also writes the shown hue. Reset of that slider, and moving it back so that its own value is 0, leave neither saturation nor hue in the saved document, and nothing of it reads as edited; a drag through 0 and on keeps the hue. |
| S10-A76 | Colour grading (Mac app): with Shadows, Midtones or Highlights chosen, the stops after the choice are the Hue and Strength of those tones, then Balance, and no slider of the other tones. |
| S10-A77 | Black and white mix (Mac app): while Black and white is on, by the photo or its preset at full strength, the mixer is called "Black and white mix" and its stops are the eight Luminance sliders without tabs. A hue or saturation value of the photo's own is named in the line and turns Reset on, which clears it too; at Saturation −100 the line says to raise it. A preset's black and white at 0.2 keeps the tabs. With colour back, the tab chosen before is open again. |
| S10-A78 | Retouch modes (Mac app): Heal, Clone and Red-eye in that order; ← → step through them and stop at the ends; Clone's tooltip says how it differs from Heal; the list counts each kind by itself. |
| S10-A79 | Masks, handles and words (Mac app): a handle is hit at its place and not beside it; moving one gives the shape the core stores, radii in photo widths also on a photo that is not square; People has no handle; each slider shows the field the core writes; the brightness range keeps its soft ends and its ends never cross; a mask not in the picture says why. |
| S10-A80 | Masks, keys and ways out (Mac app): M opens and closes the tool, Esc cancels, Return is Done, Backspace deletes the selected mask and nothing in a text field. Cancel puts back the masks there were; Done, M and every other tool keep the changes. Only one tool is open at a time. A stroke not answered yet is saved before another photo or version opens; of two photos asked for meanwhile the last one opens. |
| S10-A81 | Masks, asking the core (Mac app): a drag on a slider or a handle is one `library_commit`, sent after the last `edit_local` answer; of the values that wait only the newest goes. Two quick strokes of a new brush make one mask. An answer for a photo that was left changes nothing, and its render does not hold up the next one's. The document sent says version 3 once it has masks, also after Delete all and Cancel. Turning a mask off or resetting it keeps the selection and the brush; duplicating it ends the brush. People without its download sends nothing and offers the download. |

## 6. Non-goals

Free docking; custom themes beyond the four; layouts that move mid-session; hiding controls automatically; colour
labels, albums, timelines and face search (blueprint tiers N and L); a free-text search of the grid.

## 7. Open questions

| # | Question | Owner | Proposed here |
|---|---|---|---|
| Q1 | Owner approval of each wireframe (owner task, before that view is built). | orchestrator | draw the briefs of §2.7 in Phase 3 |
| Q2 | A hand pin or unpin applies at once; only automatic and remote changes wait for the next start. Confirm. | orchestrator | as written in §2.4 |
| Q3 | Sizes in the wireframe briefs are proposals, not measured. | orchestrator | owner changes them at wireframe review |
| Q6 | `OPEN`: Auto on the active photo needs a one-photo command (S05 item 13); S09 has only `workflow_auto_batch`. | orchestrator | add `workflow_auto` to S09 §3.1 |
| Q4 | Decided (orchestrator, 2026-12-07): one order, `pinned`; promotion also appends to it (§2.4). | — | — |
| Q5 | Decided (orchestrator, 2026-12-07): the UI changes field values in the document JSON by S01 §3.2 path and sends `doc_json`; the core validates it on `library_commit` and `preview_render` (S01 `E_DOC_*`). No new command. | — | — |