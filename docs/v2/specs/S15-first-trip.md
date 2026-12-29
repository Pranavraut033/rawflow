# S15 — First trip: a calmer app that is easy to start with

> Status: **cleared for building, part 1 of 2** (owner, 2026-12-28): "start building it and don't take sketch as final ui", with minor polish here and there for a good UI/UX.
> So the sketch shows the idea, not the final look. What is marked [P] is still a proposal: build it so it is easy to change, and never cite it as the owner's choice. Part 1 is what a person sees and does. Part 2, how
> levelling decides, waits for its test in [first-launch.md](../first-launch.md) §5 Phase 1.
> Where this sheet and S10 or S14 disagree on layout, this one wins.
> Built, Mac app, 2026-12-28: steps 1 to 4 of §6, and Draw a line and Guided from step 5. The owner has not judged the look yet.
> Left out, because each failed its own test (`docs/spikes.md`): Auto straighten, Upright and the smart lasso. The plain lasso is in the core and the CLI; the Mac app only lists such a mask.
> Marks: **[O]** asked for or decided by the owner on 2026-12-27 · **[P]** proposal, needs the owner's OK · **[X]** exists today, checked in the code.
> Wireframes: [v2-first-trip.html](../../../design/wireframes/v2-first-trip.html). The owner judges the look in the running app.

## 1. What it is for

**A beginner-friendly photo editor to get started, and powerful enough to stay.** [O]

1. **Your hands first.** Everything can be done by hand. Automation is offered, never needed. [O]
2. **Automatic means predictable.** The same photo and the same button give the same result, with no agent involved. It writes ordinary
   edits: every value can be seen, changed and undone. [O]
3. **Fewer things that always work** beat more features. [O] A tool that is not reliable stays out of the release.
4. **One place to change the photo.** Tools and controls are not spread around the window. [O]
5. **Nothing to learn first.** Plain words, a visible name on every main tool, one clear next step. [P]

Agents keep the CLI. They are not shown in the main flow.

## 2. Library

| # | Behaviour | Today |
|---|---|---|
| L1 | Pinch makes the thumbnails larger or smaller, around the photo under the fingers. [O] | Size slider only (96 to 320 pt) |
| L2 | Double-click, E or Enter opens the photo in Edit. [O] | [X] |
| L3 | **Quick edit:** with one or more photos selected, the side panel shows Auto, Look, Exposure, Warmth, Contrast and Straighten. A change shows on the thumbnail. With several selected, it applies to all, says how many, and is one undo. [O] | Preset, Paste and Auto look only |
| L4 | **Library and Edit look like tabs, not buttons:** plain words with a line under the open one, in the same place in both views. [O] | A segmented control |
| L5 | The step bar and the trips' chips stay as they are. [O] | [X] |

With several photos selected, Exposure and Warmth **add** to what each photo has. Straighten is off, because an angle belongs to one photo. [P]

## 3. Edit page

### 3.1 One place [O]

Today a photo is changed from the tool rail on the left, the panel on the right and the floating bar at the bottom, with a version strip and
a trip bar above.

| Part | Goes to |
|---|---|
| Tool rail (left) | A column of tools **with names** on the right edge; its panel opens beside it [P] |
| Floating bar over the photo | Undo and redo: top bar. Zoom: top bar, beside Before. Copy and paste: top of the panel, menu and keys. Flag: under the photo's name and in the filmstrip [P] |
| Version strip with a bare "+" | One menu in the top bar, "Version: Original". Its last row reads **"Try another version. Keeps this edit and starts a copy."** [O: needs a hint] [P: menu] |
| Trip bar (Edit, Export, Back up) | Removed from Edit only; Library, Card and Back up keep it. [O] Export is a button in Edit's top bar |
| Filmstrip | Stays. With several photos selected, one line above it says "12 selected" with Apply edits and Auto [P] |

The rule: **the right side changes the photo, the top bar changes the view, and nothing lies on the photo** except the handles of the open tool.

Tools, top to bottom [P]: **Fine-tune, Look, Crop, Masks, Retouch, History, Details.** The names of today stay. The white balance picker moves into its section. Close-ups
and Before/after are view controls in the top bar.

### 3.2 Control rows [O]

| # | Change |
|---|---|
| R1 | An icon before each section title in Fine-tune |
| R2 | The reset arrow sits next to the control's name, shown only when the value was changed. Its place is always kept, so nothing shifts |
| R3 | **No empty space to the right of the number:** it ends at the panel's edge. Today the arrows and an always-kept reset column stand there. Reset moves beside the name (R2); the arrows go, because the number can be typed, dragged and stepped with the arrow keys [P: arrows go] |
| R4 | Double-click on the name or the slider also resets. [X] on the slider |

### 3.3 Before [O]

- **Press and hold the photo** to see it before your edits; let go to come back. "Before" shows in the corner meanwhile.
- It starts after 180 ms *(proposed)*, so a double-click still zooms. A drag of more than 4 pt is a pan, never Before.
- Zoomed in, or with a tool open, holding on the photo keeps its present meaning. The **Before** button and `\` work everywhere.
- It is a hard cut, as in BRAND.md principle 5.

### 3.4 Auto: one for everything, one for each section [O]

Three sizes of the same button. Each measures **this photo**. None of them picks a look [P] (§8).

| Button | Where | What it runs |
|---|---|---|
| **Auto** (master) | Top of the right side, above every tool [P]; key A [P] | Everything below, straighten included |
| **Auto for Fine-tune** | Heading of Fine-tune | Every section of Fine-tune: light, white balance, detail. Not straighten |
| **Auto for one section** | In that section's heading | That section only |

| Section | Auto | Today |
|---|---|---|
| Light | Yes | [X] `edit_auto_light` |
| Detail (noise) | Yes | [X] `edit_auto_noise` |
| Detail (sharpening) | [open] whether the strength can be measured | Not built. Auto for Detail sets noise only |
| White balance | Yes | Built. It writes ordinary warmth and tint values. How strongly it corrects is for the owner to judge |
| Straighten (in Crop) | Yes | Left out: test 1c failed (it acted on 37 % of 376 turned photos; the bar was 40 %). There is no button and the master leaves it out |
| Lens | Yes, when the lens is known | *Not checked* what runs on its own already |
| Vertical and horizontal (in Crop) | Its own button only, "Upright" (§3.5). Never in the master, because it reshapes the photo [P] | Left out, with Upright |
| Curve, colour mixer, colour grading, effects | No: these are taste, and there is nothing to measure [P] | |

- After any of them, a short list shows each part and its result: "Light +0.4", "White balance cooler", "Noise 18", "Straighten 1.2°". A click on one takes only that part back.
- A part with nothing to do, or not sure, says so ("Straighten: not sure, left alone") and changes nothing.
- **Auto replaces values set by hand, and warns first.** [O] A small badge sits on every Auto button that would replace one, and its tooltip says which: "You set Exposure by hand.
  Auto will replace it. Undo brings it back." With several photos selected it says how many of them. No dialog. No badge when nothing would change, or when the value was reset. [P: these details]
- The badge has its own shape, not only a colour, and VoiceOver reads the same sentence. Taking one part back also brings back the hand-set value.
- One history step, one undo. Pressing twice gives the same result as once.
- "Auto" on key A picks a **look** today. It is renamed "Suggest a look" and moves to Look. [P]
- LightCraft's Auto gave two very different photos the same settings ([study](../competitor-study.md)). Case E13 guards against it.

### 3.5 Straighten and Transform [O]

| Tool | What it does | Today |
|---|---|---|
| **Auto** (straighten) | Turns the photo so near-level and near-upright lines are straight | Left out: test 1c failed |
| **Draw a line** | Drag along anything that should be level or upright; the photo turns to it | Built |
| **Guided** | Draw two to four lines along edges that should be straight, such as walls. The photo corrects when the second is drawn. A magnifier helps to place the ends | Built |
| **Upright** | Straightens leaning buildings in one click; says so when it finds no clear lines | Left out: it needs the same line finder |
| Vertical, Horizontal | Sliders, with a grid while they move | Built |
| Fill the frame | Crops the empty corners; on by default | *Not checked* for Vertical and Horizontal |

Guided and Upright write `vertical`, `horizontal` and `straighten`, so no new stored field is needed if those three can express the result. Checked: two to four guides are met with those three sliders, and a set that cannot be met is refused in words.

### 3.6 Masks: smart lasso [O]

**Left out of the first version:** in its spike 8 of 14 fresh, clear objects were usable, and the bar was 8 of 10 (`docs/spikes.md`).

- Draw loosely around something. On letting go, the line pulls in to its edge. Add and Subtract take another loop. A plain lasso (Option held) keeps the line as drawn.
- The drawn loop is always kept, so the mask can be made again.
- **It needs a new mask shape**, which is a stored-format change: S01, `edit/local.rs`, migration and an old-file test.
- **How the edge is found [open]:** our own colour-and-edge method (no download, weaker on busy backgrounds), or a small model as an optional download. MobileSAM is listed as Apache-2.0 with about 43 MB of ONNX files.
  Its licence must be read at the primary source, and lasso input tested in a spike, before either is chosen.
- **Tested 2026-12-28 (`docs/spikes.md`, "Smart lasso"):** our own colour-and-edge method was usable or better on 8 of 14 clear objects, under the 8 of 10 asked for. So the smart part
  waits, and only the plain lasso is built in the core: `add_loop` of `edit_local`, `rawflow edit local <photo> lasso`. The small model is not tested yet.
- **Sky** is offered today as a gradient limited by brightness; no sky model exists. It keeps a name that does not promise more.

### 3.7 History [O]

Built as approved in [competitor-study.md](../competitor-study.md) §3: what changed from what to what, one row per intention, the time, the reason, hover to preview,
click to go there. Added here:

- The icon of the changed section leads each row, so the list can be scanned. [P]
- A step is named and pinned with one click on its bookmark; named steps stay at the top. [P]
- Steps fold while each is at most 60 s after the one before it, not 60 s in all; a named step and the current one start a row of their own. [P]
- Taking the name off a step never deletes it. [P]

### 3.8 Details, redesigned with icons [O]

- Icons instead of a list of labels: camera, lens, aperture, shutter, ISO, focal length, date, place, file.
- The four exposure numbers are one line at the top, large, as on a camera's display.
- Each icon has its name as text or tooltip, and for VoiceOver. A click copies the value.
- The full list, with its search, is under "All details". Nothing is lost.

### 3.9 Graphs with named parts [O]

The owner pointed at Darkroom's curve, where upright lines divide the graph into named parts: "we need stuff like this to make it beginner friendly" (2026-12-27).
Decided: our graphs get such dividers with names, and the app gets more help of this kind. All details below are [P].

- **Curve:** lines at Blacks, Shadows, Midtones, Highlights and Whites, each with its name. Today there is a plain grid with no words. [X]
- **One point waits on each line,** so there is something to drag from the start. Today a new curve has only its two end points, and people must know to click to add more. [X]
  Adding own points still works, up to 16. A waiting point that was not moved changes nothing and is not saved.
- **Colour curves show where a drag leads:** in Red, Green and Blue the line's upper half has that colour and its lower half the opposite one (red and cyan, green and magenta, blue and yellow).
  The words are there too, so colour is never the only sign.
- **Better than Darkroom:** pointing at a part of the graph lights up the places in the photo that belong to it, so "Shadows" is something you see, not a word to learn.
- **Histogram:** the same five names, shown when the pointer is on it, so the small graph stays calm.
- The names fit the panel at its narrowest and never lie over a point or the line. In Darkroom the curve runs through "Highlights".

## 4. Several photos at once [O]

Two plain tools, and nothing that decides by itself:

- **Auto** on the selected photos.
- **Copy and paste edits**, which exist today: the same values on every photo. Crop and straighten stay with their own photo.

Each is one undo for the whole selection. "Apply to the rest" with its two piles is **dropped for now** [O]: nothing shows that it would work. It is kept in
[finish-the-trip.md](../finish-the-trip.md).

Auto brings every photo to the same **brightness** [O]: each is measured on its own, so a dark photo gets more exposure than a bright one. Copy and paste is the way to give all
photos the same slider values.

**"Which do you prefer?"** is in the first version [O]: on the first photo only, two versions of the person's own photo, one click, at most 5 pairs, always skippable. It writes an
ordinary edit.

## 5. Import, Export, Backup, Settings [O: more character, less basic]

One idea runs through Import, Export and Backup (Settings is an ordinary settings window, §5.2b), taken from how a small photo lab worked, not from other apps. It must **say something true** each time, or it goes.
The words, numbers and buttons are ordinary text and work without it. Edit stays plain: nothing there competes with the photo.

### 5.1 The developing tray: on the Export page [O]

Replaces the envelope, which the owner turned down (2026-12-27). It pairs with Import: film goes in, prints come out.

- Each photo lies in a tray under a red light as a **negative of the original**, the photo before any edit. [O]
- Once its file is saved, the negative **fades into the edited photo**, which is then put aside: hung on a line to dry. [O] [P: the line as the place]
- **One fixed beat.** The tray keeps the same time however fast the export is; all photos finished in that time are shown together. [O]
- **It sleeps in a long export:** after a while the tray goes to sleep with a "still working" picture. [O]
- **The pointer wakes it,** and it goes back to sleep, after a shorter time each time. [O]
- The page is done when the last photo hangs on the line. A photo that fails never turns into its edit, and plain words say why. [O]

Details [P], drawn in the sketch:

- **Two clocks.** Saving is never slowed down for the picture. The words and the count follow the files; the beat is 1.5 s (negative 0.6 s, fade 0.7 s, rest 0.2 s).
  Up to six photos lie in the tray; with more, it says "and 24 more". If nothing finished in a beat, the negatives simply wait.
- **Sleep:** after 9 s, and only with more than 12 photos. The light dims, the tray rocks slowly over one negative, and the words say "Still working: 210 of 750 saved, about 30 seconds left".
  The line still changes, quietly and less often. An export needs the computer's power more than the picture does.
- **Waking:** the pointer wakes it at once, for 6 s, then 4.5 s, then 3 s each time. A failed photo wakes it for two beats. The end wakes it for good, so the last print and the light going off are always seen.
- The fade starts only after the file is written. After Stop, a photo not saved yet stays a negative in the tray, and no half-written file is left.
- The red light stays on until every photo is saved and hung, also after Stop or a failure. Then it goes off and the room is light. The words beside it say how it stands.
- A failed photo hangs in its own place, still a negative and marked "Not saved"; the button becomes "Try photo 8 again".
- The red light fades from the tray while the edit appears and never falls on the line or the large sample photo, because edited colours must be true.
- With Reduce Motion the edit replaces the negative at once, without the fade, and the sleeping tray does not rock. VoiceOver hears the start, a failure, a stop and the end, not every photo.
- **Many photos:** the line shows the latest 12, in order from left to right. A failed photo keeps its peg (up to four of them); the words name every one.

### 5.2 The pages [P]

| Page | Memory | What it tells |
|---|---|---|
| **Import, the default:** the drying cupboard [O] | Film hung in strips. The milky look cleared from the top, and the foot dried last | A frame is dark until copied, milky once copied, clear once its copy is **checked**. The strips stir while work goes on |
| **Import, the other style:** the light table [O] | A glass you slid over the strips, on a table with one pinker tube | The same three states, and you can already choose photos while the rest arrive |
| **Backup** | Two matching stickers, one on the film and one on the envelope. A curled corner was the frightening thing | Every photo has a twin, shown as two frames of film. A pair that matches lies flat; a missing or changed copy curls up and is named |
| **Export** [O: the tray] | A picture coming up in the tray under the red light | One real photo at the chosen size and quality, with the total weight. Prints hang on the line only once their file is saved (§5.1) |
| **Settings** | None: an ordinary settings window [O] | §5.2b. No engine words |

**Import has two styles** [O]: everyone starts with the drying cupboard, and Settings, "Import page", offers the light table. Both draw the same import, so
changing the style half way keeps what was copied and checked. The plain list with the bead is dropped.
**Large cards** [O]: the page scrolls sideways and the photos keep a recognisable size, however many there are. A bigger card makes the rail longer, never the photos smaller.
Details [P], drawn with 752 photos: the view slides along with the copying; scrolling by hand stops that, and "Back to the copying" returns; a row of days above jumps to a day and shows
its count; the light table lays film out in sheets of six strips of six. Smallest photo on the page: about 60 pt wide.
**A light behind the film** [O: the idea]: clicking a strip in the drying cupboard puts a light behind it and shows its photos large, the way a negative is looked at. Details [P]: the room
goes dark, the light crosses the strip in about one second, and each dark negative turns into its photo as the light passes. A frame that is not checked yet stays dark or milky. The rail waits
while a strip is lit; a second click puts it back. With Reduce Motion the photos are there at once.

### 5.2a The film strip is the brand's look [O]

Wherever photos stand in a row, the row looks like a strip of negatives: Edit's small photos, Library, a strip held up in Import, and Back up. Export shows paper prints instead (§5.1).

- **What it is:** a dark edge above and below, small holes that show what lies behind, and the photo's number on the lower edge.
- **How far:** quietly, in the whole app. Buttons, sliders, tabs, panels and text stay plain, and nothing is drawn around the large photo in Edit.
- **Colours do not change:** Darkroom's grey and safelight red stay. The film is neutral grey, so it never tints a photo. Pictures are shown as positives, except before the light reaches a strip in Import (§5.2) and in the tray in Export (§5.1).
- A chosen photo has the red outline, and its number turns white and bold. Rules for drawing it: [BRAND.md](../../../design/BRAND.md), "Film strip".

**Export presets** [O: export has presets]. Details [P], drawn in the sketch:

- A preset is a name for one set of export choices: format, quality, size, location and folder. Which photos are exported is not part of it.
- They stand as buttons above the export line. Three come with the app: **Full size**, **Messages** (2048 px) and **Print** (best quality). These cannot be removed.
- Changing anything turns the name into "Messages, changed" and offers "Save as a preset". Nothing is overwritten without being asked for.
- Own presets can be removed. Two presets cannot share a name. Presets are locked while files are being saved.
- In the app they are called "Export presets", because "preset" alone means a look (S06).
- In the core this is a name beside the existing `ExportSettings` (without its scope and speed), so the CLI can use a preset by name too.
- The three built-in ones leave location and folder as the person set them, so "Messages" never puts a location back that was taken out. [P]
- Presets are kept on this computer only, because a folder is one of its own. [P]

**The export choices** [O: this box needed a redesign]. Shown the new design in the sketch, the owner said "Looks right" (2026-12-28), so it is [O]:

- **Size** is three pictures drawn at relative size: Small (2048 px, for messages), Medium (4096 px, for screens), Full (for prints).
- **Quality** has named parts under the slider, like the graphs in §3.9: Smallest file, Good, High, Best. The sample photo and the file size beside it follow the slider. It shows for JPEG only. The sketch starts at 50; the core allows 1 to 100.
- **File type** is JPEG, TIFF or PNG, with one line on what the chosen one is for.
- **Location** is a switch that says what it does: "Left out: nobody can see where you were".
- **Folder** is chosen, never typed: recent folders and "Choose…" (the sketch has a fixed list).
- The line after an export names the folder those files went to, even when the choices change afterwards.

**Export remembers.** The first screen is one line, "JPEG, full size, to Pictures", one button and "Change". GPS location is taken out unless the person keeps it. [O, 2026-12-28] Export choices saved in a library before that stay as they are.

**Seeing a photo on the Backup page** [O]: resting the pointer on a pair for half a second, or clicking it, shows the photo large. It is only the image, floating by the pair, and it
moves to the next photo pointed at. Once open it stays until the pointer leaves the section (owner, 2026-12-28; a fixed panel at the side was drawn first and replaced). Details [P], drawn in the sketch:

- It opens above the pair, or below when there is no room above, and always whole inside the window. The pointer reaches the photos under it.
- It opens at the photo and glides (220 ms) only from one photo to the next. With the keyboard or Reduce Motion it jumps.
- Holding a curled pair still copies it again and does not count as a click. By keyboard: arrows move, Enter opens and closes, Escape closes, holding Enter copies.

**Backup and clearing the card do not lead** (owner, 2026-12-26). They stay hidden behind one setting at launch, as first-launch.md §3.7 says, but are designed now so nothing unfinished shows.

### 5.2b Settings: an ordinary window with tabs [O]

The owner turned down the lens rings (2026-12-28): "just a standard setting page just a normal tabs layout just need organizing and improve presentation with micro interaction and icons".
Shown the redrawn page in the sketch, the owner said "Looks right" (2026-12-28), so its look and the sorting below are [O]; the parts marked "not drawn" are still [P].
It holds what the app has today [X], plus the import page.

| Tab | Holds |
|---|---|
| **General** | Theme (same as Mac, light, dark); Import page, as two pictures; your name on shared presets |
| **Editing** | Explain each control; Edit panel: show everything, or reset, both with Undo |
| **Library** | Show camera JPEGs; copies of the library with Restore, which asks first; where the files are |
| **Accounts** | iCloud Drive, Google Photos; the other five under "More places"; own Google client (not drawn) |
| **Extras** | The optional downloads, each with what it does, its size and its licence (licence not drawn). Removing one asks first (not drawn) |
| **About** | Version and licences |

- Each row has an icon, a name, one plain line, and its control on the right. The window keeps its size when the tab changes.
- There is no Save button: a change applies at once and "Saved" shows beside the name for a moment.
- A link from another page opens the right tab and lights the row it means.

### 5.3 How controls respond

**Small interactions on every page** [O: "basically everywhere"]. Which ones is [P]. They come from the owner's ui-interactions collection, one version of each for the whole app; the numbers are starting values, to be judged by feel.

| Interaction | Where | In SwiftUI |
|---|---|---|
| The selection slides to the new choice, 220 ms | Settings tabs, Edit tools, theme, file type | `matchedGeometryEffect` or the kit's `SlidingTabs` [X] |
| The icon bounces once, 360 ms | Settings tabs, Edit tools, the flag | `.symbolEffect(.bounce)` |
| A tick draws itself, 320 ms, with words | Saved, import checked, copies match, export finished, download ready | `DoneLabel` [X], drawn on |
| The thumb widens while pressed | Every switch | The system switch as it is |
| A menu or question grows from 92 to 96 %, 180 to 200 ms | Version menu, Restore | The system's own |
| A section opens in place, 240 ms | Export "Change", More places | `DisclosureGroup` |
| Auto's results arrive one after another, 40 ms apart | Edit | Staggered transition |
| The button fills as the work goes on | Extras downloads | Custom button style |
| The field shakes, with the reason in words | A preset name that is taken | `.shake` [X] |
| A tooltip waits 500 ms; the next one is instant | Icon buttons, the Auto badge | `.help` for plain ones |
| A row lights up and fades, 1.7 s | The row a link leads to | Background animation |

- **Motion answers the pointer, not the keyboard.** Sliding, bouncing and Auto's stagger are skipped for keys, because those are pressed all day.
- **Nothing here moves over the photo being judged.** The only movement there is what the person does.
- The content of a tab changes at once; only the marker slides.


The rules, for every page here, from the fix-the-feel list and BRAND.md:

- Every control shows a press. A button keeps its size while it works and cannot fire twice.
- Nothing jumps: a message has its line reserved, and a removed row fades before the others close up.
- Anything that can be undone is done at once, with Undo. Only what deletes files asks first.
- A wait names what it is doing and ends in done, failed or stopped. Stop really stops, and says what was kept.
- Reduce Motion shows the same states without movement. Colour is never the only sign.

## 6. Order of building [P]

Each step is useful alone, and can ship without the next.

1. **Tidy Edit:** one place, tabs, control rows, version menu, trip bar gone, press for Before. *No core change expected.*
2. **History and Details.** History needs its labels from the core.
3. **Auto**, all three sizes, with light, white balance and noise, then **Library** pinch and quick edit.
4. **The four pages.**
5. **Draw a line, Guided, Upright, Auto straighten** as each passes its test.
6. **Smart lasso**, after its spike.

Outcome on 2026-12-28: 1 to 4 built; from 5, Draw a line and Guided; 6 left out.

Steps 5 and 6 are the only new tools. If one is not reliable, it waits; the release does not.

## 7. Acceptance cases (draft; numbered as S15 cases, with rows in S11, on acceptance)

| Case | Expected |
|---|---|
| E1 | In Edit, every control that changes the photo is in the right side or a menu; nothing but tool handles is drawn over the photo |
| E2 | Hold on the photo at Fit shows Before after 180 ms and returns on release; a double-click still zooms; no history step is written |
| E3 | Changing and resetting a value moves nothing else in its row |
| E4 | At each of the three sizes, Auto twice equals Auto once, byte for byte in the stored edit; taking back one part leaves the others |
| E5 | An Auto button that would replace a hand-set value shows the badge, and its tooltip names the value; after Auto the badge is gone; one undo brings back the value and the badge |
| E6 | Pinch in Library keeps the photo under the fingers in place, and stops at the slider's limits |
| E7 | Quick edit on 12 photos is one undo, and photos not selected are unchanged |
| E8 | Paste on 12 photos gives all the same values, leaves crop and straighten alone, and is one undo |
| E9 | A frame on the import page is never shown clear before its copy passed the hash check |
| E10 | A print hangs on the line only when its file was written; with 200 files saved in 10 seconds the count follows the files and the tray keeps its beat; the red light goes off only when every file was written; after Stop or a failure it stays on and the text says how many are missing and why |
| E11 | Every page can be used with the keyboard alone and with Reduce Motion on |
| E12 | A person new to the app opens a folder, improves one photo by hand and exports it without help. The owner watches three people |
| E13 | A dark, a bright and a warm-lit photo get different values from Auto, and one already good stays nearly as it was |
| E14 | Straightening turns the photo under a still frame, never the frame |
| E15 | Import opens in the drying cupboard until Settings says otherwise; changing the style during an import neither restarts nor skips a photo |
| E16 | With 750 photos on the card, no photo on the import page is drawn narrower than 60 pt, and every one can be reached by sideways scrolling |
| E17 | The curve shows all five names at the panel's narrowest width, none covered by a point or the line; opening the curve and touching nothing leaves the photo and its history unchanged |
| E18 | An export preset sets format, quality, size, location and folder at once; a changed one is never overwritten on its own; the app and the CLI give the same files for the same preset |
| E19 | With 750 photos the tray sleeps after 9 s and saving goes on; pointing at it, a failure and the end wake it; the 750 files take no longer than with the page closed (within 5%) |
| E20 | A lasso covers what its loops go round, in order, also cut out of another shape and on an inverted mask; a document from before it keeps its bytes |

**How they stand on 2026-12-28.** "Engine" means a small automatic test on the engine passes; it says nothing about how the page looks or feels.

| Cases | State |
|---|---|
| E4, E5, E7, E8, E13, E18 | Engine tested. The buttons and pages on top were built, not tested by a person |
| E9, E10 | The engine reports each file only after its check or write, and the app shows only what it reports: both tested. The tray's beat on a real 200-photo export is not |
| E14 | The engine test covers the angle. The still frame was not checked by eye |
| E2 | Press and hold was seen working in the test copy |
| E17 | The five names were seen at the panel's width; dragging a waiting point was not |
| E1, E3, E15, E16 | Built, no test of their own |
| E6, E11, E12, E19 | Not tested: they need a trackpad, a keyboard-only pass, three people, and 750 photos |

## 8. Open, for the owner

Only what the owner typed is decided. For the first three the owner wrote "rest your pick" (2026-12-27): these are Claude's picks, used until the owner says otherwise.

1. The master Auto corrects the photo and never chooses a look.
2. Edit tools stand on the right edge, with names.
3. The smart lasso uses our own method. A download of about 43 MB is only an optional extra, if ours is not good enough.
4. The remaining [P] items.

**Not drawn yet:** import errors, portrait photos. **Not tried:** Safari, a real trackpad pinch, a new user. The sketch does not meet E6 when the
number of columns changes.
