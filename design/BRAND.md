# rawflow brand book (Mac app)

How the native app looks, moves and speaks. Colours are in `themes.json`, colour and accessibility rules in
[HANDOVER.md](HANDOVER.md). This file covers everything else, and the kit that carries it out. The owner judges the look.

A view takes its sizes, motion, buttons, loaders and states from the kit. If the kit lacks something two views need, add
it to the kit; do not type numbers in the view.

## Principles

1. **Motion has a job:** it shows where something came from, where it went, or that work is happening. Nothing is
   decorative and nothing loops except loaders. Motion starts from its origin: a popover grows from its button, a sheet
   from its edge. Ease-out to enter and leave, ease-in-out to move, springs only for things being dragged.
2. **One clock for loading.** Nothing shifts at any step.

   | Time | Shown |
   |---|---|
   | 0–200 ms | nothing |
   | 200 ms–3 s | a skeleton in the real layout, with a 1.5 s shimmer |
   | after 3 s | the shimmer stops; a small spinner and a label naming the step fade in over the dimmed skeleton |

   Once shown, a loader stays at least 500 ms. Anything countable (import, export, batch) has an "n of N" bar with Cancel
   from the start. Ratings, flags and ticks change at once and save in the background, with a retry notice on failure.
3. **Motion has tiers.** See the table below. First-load tiles follow each other by 40 ms, 300 ms at most in all.
4. **Everything clickable answers within 100 ms:** an 8 % hover fill, a 0.97 press scale with a dim, the hand cursor and a
   focus ring. It fires on release and cancels if the pointer leaves. The target is at least 24 pt each way. It shows a
   busy state while its request runs, and cannot fire twice.
5. **Never animate** anything frequent or started from the keyboard (views, next and previous photo, cull keys, opening
   an Edit tool by key, command menus), the photo canvas, slider tracking, before/after (a hard cut), the histogram, zoom or pan.
6. **Reduce Motion:** moves and scales stop; what enters or leaves fades in 150 ms. The shimmer becomes a still tint.
7. **One scale** for type, space and corners, below. SF Symbols only, never text glyphs such as ⚠ or ★. One tinted
   primary button per view. Quiet text uses the `muted` token.
8. **States are designed and words are plain.** See "States" and "Wording".

## Scale (`RawflowKit/Scale.swift`)

| Font | Size | Use |
|---|---|---|
| `.caption` | 11 | tags, section labels, the footer; nothing is smaller |
| `.label` | 12 | panel rows, chips, notices |
| `.body` | 13 | running text, buttons |
| `.heading` | 15 semibold | card titles |
| `.title` | 17 semibold | page and sheet titles |

| Space | pt | | Radius | pt | Use |
|---|---|---|---|---|---|
| `xs` | 4 | | `small` | 4 | chips, fields |
| `s` | 8 | | `medium` | 8 | cards, buttons, tiles |
| `m` | 12 | | `large` | 12 | sheets, bars |
| `l` | 16 | | | | |
| `xl` | 24 | | | | |

```swift
.font(.scale(.label)).padding(Scale.Space.m).clipShape(.rect(cornerRadius: Scale.Radius.medium))
```

## Film strip (decided 2026-12-27, built 2026-12-28 in `KitFilm.swift`)

Photos in a row look like a strip of negatives: this is the brand's mark inside the app. Spec: S15 §5.2a. Tried in
`wireframes/v2-first-trip.html`; the numbers below are the wireframe's.

- Frames touch; 4 pt of film between photos and each side, 10 pt above, 17 pt below. Rows of a grid stand 10 pt apart.
- Holes are about 5 × 4 pt, 11 pt apart, in the colour of what lies behind the strip. Fit a whole number to each frame.
- Film is neutral grey: `#1a1a1a` in light, `#333333` in dark, where black film would hide its own holes.
- The photo's number is `.caption` on the lower edge, in `#d0d0d0`; white and semibold on the chosen photo.
- Selection is a 3 pt `accent` outline on the photo, not on the film. The film itself never moves for decoration.
- Not on buttons, sliders, tabs or panels, and not around the large photo in Edit.

## Motion (`UIPolicy.swift`, `Rawflow/Motion.swift`)

| Tier | Time | Curve | Use |
|---|---|---|---|
| `.fast` | 150 ms | ease-out | hover, press |
| `.standard` | 220 ms | ease-out | something enters: menu, toast, row, section |
| `.exit` | 150 ms | ease-out | something leaves; image cross-fade |
| `.move` | 220 ms | ease-in-out | something glides: tab indicator, resized grid |
| `.large` | 350 ms | ease-out | sheets and panels opened by the pointer, the finished tick |

Every animation goes through the policy, never through a bare `withAnimation` or `.animation`.

```swift
@Environment(\.uiPolicy) private var policy
policy.withMotion(.standard) { open = true }         // animates all that depends on `open`
.motion(open ? .standard : .exit, value: open)       // animates only this view
.transition(policy.fade)                             // also policy.grow(from: .top), policy.slide(from: .bottom)
policy.easeIfClicked(.standard) { open.toggle() }    // a click eases it, a key makes it at once
.transition(policy.fadeIn)                           // fades in; what leaves goes at once
```

A transition needs an animated change: use it with one of the first two. Where a key can start the same change, choose by
`startedByPointer`, and use `.transition(.identity)` for the key: under Reduce Motion a policy transition carries its own fade.

## Kit

### Buttons and rows (`KitButtons.swift`)

| Piece | When | Example |
|---|---|---|
| `.primary` | the view's one main action | `Button("Export", action: go).kitButton(.primary, tokens, busy: running)` |
| `.secondary` | every other action, Reject too | `Button("Choose…", action: pick).kitButton(.secondary, tokens)` |
| `.destructive` | only what destroys files | `Button("Delete", action: free).kitButton(.destructive, tokens)` |
| `.chip(on:)` | a small on/off choice | `Button("Picks") { … }.kitButton(.chip(on: picks), tokens)` |
| `.link` | an action within text | `Button("Show details") { … }.kitButton(.link, tokens)` |
| `.icon(on:)` | a symbol alone; add a `.help` | `Button("Close", systemImage: "xmark", action: close).kitButton(.icon(), tokens)` |
| `.row(on:)` | a clickable list row | `Button { … } label: { … }.kitButton(.row(on: chosen), tokens)` |
| `.tile` | a photo or card; outlined on hover, so the photo is never tinted | `Button { … } label: { … }.kitButton(.tile, tokens)` |
| `.frame` | a `FilmFrame` that is a button: square, and still while pressed, so the strip does not tear | `Button { … } label: { FilmFrame(…) { … } }.kitButton(.frame, tokens)` |
| `hoverRow` | a row that is not itself a button | `HStack { … }.hoverRow(tokens)` |
| `.picked` | a card's outline, accent with a tick once picked | `card.picked(on, tokens)` |
| `.tileRing` | the focus ring of a `.tile` that takes the focus itself | `Button { … }.kitButton(.tile, tokens).tileRing(tokens)` |
| `ringButton` | compact controls in the Edit view | `Button { … } label: { … }.ringButton(tokens)` |
| `.pressStop` | a button in a tool's panel that the arrows reach; Space and Return press it | `Button("Done", action: go).kitButton(.primary, tokens).pressStop($focus, equals: .done, tokens: tokens, press: go)` |
| `SlidingTabs` | tabs (`.underline`) or a segmented control (`.pill`) | `SlidingTabs(items: tabs, selection: $tab, tokens: tokens) { $0.title }` |

### Panel and slider (`KitSlider.swift`, `KitPanel.swift`)

| Piece | When | Example |
|---|---|---|
| `KitSlider` | every slider | `KitSlider(value: v, range: -100...100, label: "Exposure", origin: 0, tick: preset, tokens: tokens, set: write, onEditingChanged: gesture)` |
| `PanelGrid` | the columns of a panel row | `.frame(width: PanelGrid.label, alignment: .leading)` |
| `PanelTitle` | the name of what is open at the right of the photo, 44 pt high | `PanelTitle(title: EditTool.masks.title, tokens: tokens) { Button("Delete all") { … } }` |
| `PanelSectionHeader` | a section that opens and closes, with an icon in Fine-tune; small buttons at its right | `PanelSectionHeader(title: "Light", open: $open, tokens: tokens) { Button("Reset") { … } }` |
| `PanelSubheader` | a heading inside a section | `PanelSubheader(title: "Tone curve", tokens: tokens) { Button("Reset") { … } }` |
| `KeyCap` | a key or combination | `KeyCap(KeyMenuItem.symbols("Shift+Cmd+Z"), tokens)` |

**The slider:** a 4 pt track, the accent from the control's `origin` (its default: the centre on a ± slider, the low end
on others), the preset's `tick` inside the track, a 14 pt knob with a halo on hover and press. A drag is never animated;
with Option held it moves a tenth as far. With `colours` (from `PanelControl.track`, made by `Tokens.track`) the track shows
what the slider does; the fill is then only a notch at the origin, in `surface`. The slider takes the focus when pressed, draws its own ring (no `Ringed`) and
handles no keys: the row does.

**The row grid**, the same in every row, so the sliders line up. Most sliders take two lines, the name and value over a
slider as wide as the panel; a long list of alike ones (the mixer's eight colours) takes one line each, as here:

| Label | Reset | Slider | Value | Row height |
|---|---|---|---|---|
| 84 pt, one line, the full name in the tooltip | 20 pt | fills | 48 pt, right-aligned, fixed-width digits, ends at the panel's edge | 26 pt |

Reset sits beside the name, also on two lines, and shows only once the value is changed. Keep its place while it is empty
with `Color.clear`: an empty `Group` takes no space, whatever its frame. There are no step arrows. In learning mode "?" is
beside the name, or in the heading for the mixer and colour grading; a row with neither keeps a last column of 20 pt. A
changed value is in `text`, an unchanged one in `muted`.

A closed section with changes of the photo's own says "Edited" at the right of its header, in `muted`; a Reset with nothing
to reset is off.

**Hierarchy:** section header 13 pt semibold in `text`, 12 pt above and 6 pt below, a hairline between sections;
sub-header 12 pt semibold in `text`; control label 12 pt in `muted`.

### Loading (`KitLoading.swift`)

| Piece | When | Example |
|---|---|---|
| `.loading` | a region's first load; a reload keeps the old content | `list.loading(rows == nil, label: "Reading the card…") { SkeletonRow(tokens: tokens) }` |
| `Skeleton`, `SkeletonText`, `SkeletonRow`, `SkeletonTile`, `SkeletonCard` | the shapes inside it; copy the real layout | `SkeletonText(tokens: tokens, lines: 3)` |
| `FadeImage` | every thumbnail, never the canvas | `FadeImage(image: thumb, failed: failed, tokens: tokens)` |
| `.staggerIn` | tiles of a first load | `tile.staggerIn(index, active: firstLoad)` |

### Text, states and messages (`Kit.swift`, `Motion.swift`)

| Piece | When | Example |
|---|---|---|
| `PageTitle` | a page's or sheet's title | `PageTitle("Settings", tokens)` |
| `SectionLabel` | over a group of controls | `SectionLabel("Format", tokens)` |
| `HintChip` | a hint or tag on the photo's surround | `HintChip("Click a grey area", symbol: "eyedropper", tokens)` |
| `NoticeLine` | one line of status inside a view | `NoticeLine(.warning, text, tokens)` |
| `StateCard` | an empty or error state | see "States" |
| `ErrorSlot` | a sheet's error; it keeps its height while empty | `ErrorSlot(text: error, tokens: tokens)` |
| `DoneLabel` | "Saved" or "Copied" beside its control | `if copied { DoneLabel("Copied", tokens) }` |
| `KitField` | a text field; with a `symbol`, a search or filter field | `KitField(placeholder: "Find a preset", text: $query, symbol: "magnifyingglass", tokens: tokens)` |
| `.sheetPage` | the padding, width and colours of a sheet | `VStack { … }.sheetPage(tokens)` |
| `ToastStack` | messages in a pile at the window's top left; laid over the whole window once, by the shell | `ToastStack(items: toasts, tokens: tokens, open: $open, close: drop, clear: dropAll)` |
| `SuccessMark` | an import, backup or export finished | `SuccessMark(tokens: tokens)` |
| `.numberRoll` | counts; not slider values | `Text(verbatim: "\(n) selected").numberRoll(n)` |
| `.shake` | an invalid field, with the reason as text | `field.shake(trigger: failedTries)` |

### A trip's flow (`KitFlow.swift`)

| Piece | When | Example |
|---|---|---|
| `TripBar` | a trip's steps, the next one's button and one link, in a line 40 pt high | `TripBar(app: app, trip: ref, tokens: tokens)`; `buttons: false` where the view below has the main button |
| `StepBar` | the steps alone | `StepBar(marks: status.marks, tokens: tokens) { open($0) }` |
| `FlowButtons` | the way on after a job | `FlowButtons(app: app, status: fresh, tokens: tokens)` |
| `TripChips` | where a trip stands, under its name in Library's folder list | `TripChips(chips: status.chips(), on: picked, tokens: tokens)` |
| `PlanBox`, `PlanLine` | a read-only plan before a job | `PlanBox(plan: p, checking: c, label: "…", empty: "…", lines: 4, tokens: tokens, retry: again) { … }` |
| `RunningLine` | a job's label, "n of N", bar and Cancel; `file: true` names the file at work | `RunningLine(app: app, tokens: tokens, label: "Copying…", job: job) { cancel() }` |
| `SuccessLine`, `AlertLine`, `FileList` | what came of it | `AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { … })` |

**Step bar:** done is a ring with a drawn tick (`.tick`, 320 ms), the current step a filled dot, a later one hollow; the line
to the next step fills (`.segment`, 450 ms) and counts roll. Another trip's bar is there at once, not drawn. In a narrow
column it drops the trip's name, then the other steps' words, the link and their icons. The core says which step is
next; the bar only shows it. After a job use `flow.fresh`, never the last known status, or the button offers the step just done.

**Status chips:** a symbol and words in an 11 pt outlined chip, at most two a trip: the core's next step first ("To cull", "To edit",
"91 to export", "To back up", "Card can be freed", "Done"), then one fact it does not say already ("Backed up", or what is left to
export). Without room for both, the second is its symbol, with the words in the tooltip. They do not move. An added folder has none.

**The steps' names** are Import, Cull, Edit, Export, Back up, Free card, the same words everywhere: bar, buttons, progress.
"Backup" and "Backups" are only the noun.

**A long job** ends where its progress was: `RunningLine`, then `SuccessLine`, whose tick draws itself. If the person is elsewhere by
then, the tray had the progress; a restore also says it in a toast. Not a progress button here: these jobs run long and need a Cancel.

**Toasts:** a pile as in iOS notifications (`ToastPile`), at the top left under where a trip's step bar stands, in the same
place in every view. They are the only glass the app draws itself; the toolbar's glass is the system's. All cards are 380 pt wide, five at most, on `.regularMaterial` under a 60 % wash of `surface` with a
`line` hairline; solid under Reduce Transparency. Folded, the newest is in front, two older ones show 10 pt each below it,
5 % smaller and dimmer without text, and a chip says "2 more". The pointer, the keyboard or a click spreads the pile into a
list 8 pt apart, stops the countdown, dims the window below the toolbar and shows "Clear all" above the cards, which stay
where they are. Leaving, Esc or a click beside it folds it. It restacks with `.large`. While it is open Tab steps into it;
neither a new toast nor a click on one takes the focus.

**Tone curve:** the channels are the curve's own full-width pill, a coloured dot and one letter each (L R G B), full names
in the tooltips. `SlidingTabs` can neither fill a width nor hold a dot. Reset sits in the sub-header.

**Crop panel:** it takes the panel's place while cropping. A title, then Aspect, Rotate, Transform and the "What do
these do?" fold scroll; the footer stays in place with Reset all at the left, Cancel and Done (the one primary) at the right.
The photo keeps the frame, the grid and the straighten dial.
Draw a line and Guided are two chips under Rotate; the four lines of text kept below them hold a hint, and in its place why a
line changed nothing. Lines on the photo are `text` on a wider line of `bg`, so they read on any photo; Guided adds round
ends and the picker's magnifier at 3×.

**Retouch panel:** it takes the panel's place, as Crop's does. Reset all sits in the title line; Cancel and Done stay in
the footer. Heal rings are `accent`, red-eye rings `info`, the selected spot's are thicker; each ring lies on a wider line of
`bg`, so it shows on any photo. Backspace removes the selected spot there, also on a slider, and Return on a slider is Done.

**Version menu:** one menu in the toolbar, "Version: Original". It lists the versions, then what can be done with the open
one, and last "Try another version" with "Keeps this edit and starts a copy.", off at five. Rename asks for the name in a
dialog; a refused name is a toast and the old one stays. Off under Retouch, Masks, the picker or a batch, never hidden.

**History:** each row has its section's icon, what changed ("Blacks", "+35 → +25") and the time below. The current step has a
filled square behind its icon, semibold text and "Now"; undone ones are `muted` and say "Later". The pointer resting on a row
for 150 ms shows the step on the photo, a click goes there. Steps of one control share a row; "4 steps" opens them in place. The bookmark at a row's end
names the step at once and opens the name for typing; Return saves, Esc keeps the first name. Named steps also stand under
"Named" at the top, where a new one goes when its field closes, so nothing moves under the pointer.

**Details:** a click or Return on a description row turns it into a field in place. Return or leaving the field saves, Esc
cancels; "Saved" shows at the label, a refusal under the row, and the next edit starts with the refused text. A click or
Return on a fact copies it, and "Copied" stands in for the value a moment. What the file lacks is listed as "not recorded"
in `muted`. ↑ and ↓ go through the rows, ← and → change the stars and the flag, Backspace clears them.

## Header and shortcut sheet

- **Toolbar buttons are native:** no `kitButton` in a `.toolbar`. A kit style there takes clicks only on its own 24 pt, not
  on the whole round button, and upsets the pill's spacing.
- **Left, in every view:** Back, then Library and Edit as tabs (words with a line under the open one).
- **In Edit:** the flag and the photo's name, the version menu, Undo and Redo, Before, side by side, the zoom menu,
  Export (the one tinted button), then More with Card, Backups, Presets and Settings.
- **Elsewhere:** Card, Export, Backups, Presets, Settings, in the order of the flow. The open view's symbol is filled, in
  the accent, with the selected trait; Backups' also while a trip is being backed up.
- **Back** goes to the view before, as in a browser: Card, Export, Back is Card again. Esc does the same, except in Library
  and Edit, where it belongs to the selection, the crop and the panel.
- **The shortcut sheet** opens with `?`, from the Help menu and from the keyboard button at the right of the footer. It has
  a search field and lists the keys by view, the open view's first, as key caps. Its rows come from `app/src/keys.json`; the
  right panel's keys are the `panel` list there.

## Keyboard

One model for every slider, crop included. The row or the panel handles these keys, not `KitSlider`.

| Key | Does |
|---|---|
| ↑ / ↓ | focus the previous / next control in the panel (crosses sections, opens a closed one) |
| ← / → | one step |
| ⇧ ← / → | ten steps |
| ⌘ ← / → | a tenth of a step (the value shows the extra decimal) |
| Return | type a value (decimals with `,` or `.`); Esc leaves the field |
| Backspace or 0 | reset the control; in History, take the step's name away |
| N | in History, name or rename the step |
| Tab / ⇧Tab | next / previous region (photo, panel, tools, filmstrip) |
| Esc | from the panel back to the photo |
| ⌥↑ / ⌥↓ | previous / next section header; ← → on a header closes / opens it |
| 1–7 (panel or tools focused) | open a tool: Fine-tune, Look, Crop, Masks, Retouch, History, Details |

- **In the tool column** ↑ / ↓ only move and Return opens.
- **Headers in Edit** open and close with Return, not Space: Space is the hand tool there.
- **The crop panel is the exception:** with the focus in it, Return and Space press the focused button, and Return on a
  slider types a value. Return anywhere else confirms the crop; Esc cancels it.
- **With Full Keyboard Access on,** Tab walks the controls inside Fine-tune; without it, Tab goes to the next region.

## Interactions

**Chosen:** press scale · sliding-pill segmented control · animated tab underline (pointer only) · progress button ·
skeleton shimmer · blur-up image (thumbnail to full frame, grid and filmstrip only) · narrated steps · optimistic update
with retry · item insert and remove · layout animation when the thumbnail size changes · checkmark draw when an import,
backup or export finishes · number roll with fixed-width digits · shake on an invalid field · stacked toasts · delayed
tooltips (the system's `.help`).

**Rejected, as wrong for a photo editor:** confetti, tilt, magnetic and spotlight hovers, jelly toggles, parallax, screen
shake.

## States

An empty or error state is a card with an icon, a title, one sentence and one action.

```swift
StateCard(
    tokens: tokens, icon: "folder", title: "No photos here", message: "This folder has no RAW files.",
    action: KitAction("Add folder…") { addFolder() })
```

An error passes `iconToken: .danger` and offers "Try again" when that can help. Never fail in silence.

## Wording

- Say what happened and what to do next, in one short sentence: "The card could not be read. Put it in again."
- No error codes, CLI commands, phase numbers or plans for later versions.
- Buttons start with a verb and name the thing: "Export 12 photos". End with "…" when more input follows.
- Loading labels name the step: "Reading 24 photos…", not "Working…".
- Sentence case. British spelling.
- A switch's label does not change with its state.
