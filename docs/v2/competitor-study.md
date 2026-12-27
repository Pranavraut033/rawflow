# Competitor study: what to copy, and how to do it better (2026-12-26)

> Status: draft for the owner. Nothing here is built. §3 (History) is approved by the owner; the rest is undecided.
> Complements `feature-gaps.md`, which compares editing tools; this file is about how rivals make the work easier.

**How this was checked.** Features were read from each project's source, README, release notes or text files on
2026-12-26. No rival app was run, so speed, looks and reliability are not judged. "rawflow today" was checked in this
repository. Anything else is marked *not checked*.

**The test for copying.** Rivals can copy us as easily as we copy them, so matching a feature is never the goal. An item is
here only if it helps the direction: *hand over a shoot, get it back in your look, check only the doubtful photos.*

**Licences.** Ideas may be copied; code follows the project rules. RapidRAW is AGPL-3.0: never copy its code. PixelLoupe (MIT)
and LightCraft (MIT or Apache-2.0) code may be used with notices kept. Chiaro is GPL-3.0 like us; before using any of its code,
check whether it is "only" or "or later". Albedo is AGPL-3.0: never copy its
code. dancancer's RawLab is GPL-3.0-only, which does not fit our "or later": ideas only.

## 1. The rivals

| App | What it is | Best at | Less suited to our user |
|---|---|---|---|
| **RapidRAW** (AGPL, Rust + Tauri) | 11,712 stars; Windows, macOS, Linux, Android | Depth: masks, AI denoise, history labels, culling | Someone who does not want to edit much; its README is for photographers "who love to edit" |
| **LightCraft** (MIT/Apache, Rust) | 17,324 stars on 2026-12-27; the same plus a web build | Agent control: every action is a command, with an MCP server | It rates itself alpha, and "nearer 61%" ready as a day-to-day tool. What its users say: end of this section |
| **PixelLoupe** (MIT, native Mac) | 122 stars; needs macOS 27 | Lightroom Classic habits, import, adjustable culling | Anyone on macOS 15 or 26, which rawflow supports |
| **RedLnx** (AGPL, Rust + Tauri), added 2026-12-27 | 94 stars, public since 2026-12-06; Windows, macOS (signed), Linux | **Closest to our idea.** Alter-Ego learns from past edits, then edits a whole shoot; photos edited by hand in that shoot steer the rest | Someone with no past edits: the learning needs at least 24. Batch does not level photos |
| **RAWmakase** (MIT, Rust), added 2026-12-27 | 1,870 stars, since 2026-09-26 | Lightroom catalogue import, CLI, bundled MCP server, extensions | *Not checked* beyond its README |
| **Chiaro** (GPL-3.0, native Mac), added 2026-12-27 | 1 star, 12 downloads of its one release (v1.0.0, 2026-08-27); no push since 2026-08-28 | **Closest in form:** free, native, private, and "the RAW editor your agent can drive". Its MCP server runs whenever the app does | Anyone on macOS 15 (it needs 26), or who wants a whole shoot finished without an agent: culling and matching a look across photos are left to the agent |
| **Darkroom** (Bergen Co., closed source, native iPhone, iPad, Mac, Vision Pro), added 2026-12-27 | Since 2015; claims 20M+ downloads; Apple Design Award 2020; 29,426 US ratings, 4.8. Free to try; exporting an edit made with a paid tool costs $39.99 a year or $99.99 once | **Already is "beginner-friendly and powerful enough to stay".** No setup, no import: it opens the Apple Photos library | Someone with a memory card and folders: details below |
| **VSCO Studio Pro Desktop** (closed source, native Mac), added 2026-12-27 | Released 2026-11-17; free download, full use needs VSCO Pro. Read in a [9to5Mac article](https://9to5mac.com/2026/11/17/vsco-launches-its-first-native-mac-photo-editor-with-raw-support-batch-editing-more/), not tried | Folders, SD cards and drives; same edit on 2 to 500 photos live; 200+ presets previewed by moving the pointer over them | At its release: no masks, curves, remove tool or culling, all announced as coming |
| **RawLab** ([dancancer](https://github.com/dancancer/RawLab), GPL-3.0-only, C++), added 2026-12-27 | 196 stars since 2026-09-27, new versions almost daily; v0.18.5 had 541 downloads in two days. Native apps for macOS, Windows, iPhone, iPad and Android | Breadth: film simulation, masks, healing, AI denoise, Sony Wi-Fi tethering, a built-in AI assistant, MCP | Someone who does not want to edit much: its README is about engines, scopes and film stocks, not about finishing a trip |
| **Albedo** ([ZahakJ](https://github.com/ZahakJ/albedo), AGPL-3.0-only, JavaScript), added 2026-12-27 | 0 stars, since 2026-10-15; runs in the browser | Nothing to install; Photoshop-style layers; reads and writes Lightroom XMP | Same: a deep editor. Its README lists no card, backup or agent feature |
| **RawLab** ([kamemamo](https://github.com/kamemamo/rawlab), MIT, native Mac), added 2026-12-27 | 0 stars, since 2026-11-26; notarised; the Mac app needs macOS 27. Small iPhone app for DNG | Compares RAW decoders side by side; matches colours to a sample photo; CLI; several versions per photo | Its README calls it a personal app |
| **RawLab** ([AyedaOk](https://github.com/AyedaOk/rawlab), GPL-3.0-or-later, C++), added 2026-12-27 | 7 stars, since 2026-07-15; Linux, Windows, macOS | AI denoise and DNG export before another editor; works with darktable | A preprocessor, not a full editor |

RedLnx was read in source at 0.43.0, not run. AGPL: never copy its code. Its code comments say that shifting its own prediction by how far the
user's edits differ from it beat copying the nearest edit. That is their measurement, not ours, and worth testing (finish-the-trip.md, test 1a; parked).

**RedLnx's screens, looked at 2026-12-27** (one JPG open, nothing edited; Smart's Color tab, Smart Cull and Batch Edit not seen)

Screenshots, local only and never committed (they show the owner's photos): `out/ui-study-2026-12-27/`.

| Seen | Lesson for rawflow |
|---|---|
| Classic: Lightroom-style, 13 closed sections of equal weight | Show the few things people use first |
| Smart: the same edit through 5 dials (Recovery, Brightness, Contrast, Color, Presence) and a pad from Moody to Airy, Dreamy to Crispy | Best idea in the app. Mood words are easier than sliders; an idea to try, not to clone |
| Right-click on the photo opens a wheel of 10 basic controls at the pointer; pick one and move the mouse to change it | Eyes stay on the photo. Strongest for **Please check**: open it with only the controls that photo needs (an idea for after launch, first-launch.md §2). Never the only way in, since nothing on screen hints at it |
| Smart still has 6 tabs, scopes, a curve and mode switches | A simple mode must really be simple |
| Train, Styles, Your Alterego, Your Smart Alterego, Essentials | One name for one thing |
| Alter-Ego without training: an empty page asking for photos already edited | Our opening: be useful on the first trip |
| History shows old and new values, but also "Look pack", "Record", "All settings" | Same layout, with plain words |
| Film looks preview the open photo; Essentials show stock photos | Always preview on the user's own photo |
| No screen says what is done, what is left or what to check | This is where Ready / Please check belongs |

**Darkroom, read 2026-12-27** (its site, help pages, request board and App Store entry; the app is covered below, from the owner's screenshots and recording)

- **Its limit is ours to use.** Its [help](https://darkroom.co/help/manage/icloud-library) says it does not support folder-based libraries: photos from a camera must first go into Apple Photos.
- **Its users vote in public** on [what is missing](https://darkroom.co/suggest). Votes are from its users, mostly phone users by its own pitch, so they show what is wanted, not what our users want.

| Most wanted there | Votes | rawflow today (code, 2026-12-27) |
|---|---|---|
| Retouch, remove spots | 1,384 | Yes: heal and clone |
| Brush for masks | 836 | Yes |
| Sync edits between devices | 638 | No phone app |
| **Photos in a folder or on an external drive** | 593 | Yes, this is how it works |
| Noise reduction | 452 | Yes, not AI |
| Import and export LUTs | 328 | Only inside presets |
| Blur inside a mask | 282 | No |
| Dehaze | 276 | Yes |
| Lens distortion | 254 | Sony only; Lensfun is planned |
| One-tap auto enhance | 202 | Partly: light and noise; one button for all is in S15 |
| Compare two photos side by side while culling | 189 | No |

- **Having these is not the same as having them good.** Nobody has compared quality.
- **Ideas to take** *(proposed)*: a public board where people vote on what comes next; previews by moving the pointer over a look; the honest page that says when another editor fits better.
- **What it means for our line.** "Beginner-friendly, powerful enough to stay" does not set us apart from Darkroom. Being free, reading folders and cards, and locking nothing at export are real
  differences, but they do not go into the main line (owner, 2026-12-27).
- **Name:** our default colour theme is called "Darkroom". Rename it before launch *(proposed)*.

**Darkroom's screens** (owner's screenshots, 2026-12-27; rawflow checked in the code; nobody compared how the results look)

| Darkroom | rawflow today | Gap |
|---|---|---|
| Colour grading: a wheel each for Global, Highlights, Midtones and at least one more, with an arc slider on each side | Shadows, Midtones, Highlights as Hue and Strength sliders, plus Balance (`Composites.swift` `SplitToneRow`) | No wheels, no Global, no brightness per range (one of the arcs looks like brightness) |
| RGB, Red, Green, Blue curves: five named points (Blacks to Whites) on upright lines, histogram behind | Luma, R, G, B curves with up to 16 free points, histogram behind | We allow more, but the parts have no names. **The owner wants these named dividers** (2026-12-27): S15 §3.9 |
| Colour of the lines in the Red, Green and Blue curves shows where a drag leads: green up, magenta down | No such hint | Small, and it teaches |
| Hue vs. Hue, Hue vs. Saturation, Hue vs. Luminance: 8 colours on one graph | The colour mixer: the same three jobs, 8 colours, as sliders | A different control, not a missing job |
| Saturation vs. Saturation, Luminance vs. Saturation | None | Missing. For people who already know grading |
| Eye next to a panel's name (looks like: hide this panel's changes) | Reset only | Missing: see one panel's effect without losing it |
| Red tool icons mark the **paid** tools (Curves, Color, Color Grading; Masks, Bloom and Halation are red too). They stay red after "Reset Edits" | Nothing is paid | |
| Before/after: side by side, or one photo cut across the middle | Hold for before, or a divider that moves left and right | No side by side |
| Watermark: text or picture, 9 places, colour, size, offset, opacity | None; listed for later in S12 item 15 | Missing |
| Paid tools can be tried, with a "Try Free" bar over the photo; Watermark shows "Unlock" | Nothing is locked | |
| **Photos in iCloud can be edited right there** (owner) | Works on folders and cards; no Apple Photos support | Missing, and large: someone whose photos live in Apple Photos must export them first |

- **Presentation is what Darkroom won its award for and what people like it for** (owner, 2026-12-27). So "we have that as sliders" is not
  an answer: how a tool looks and feels counts as much as having it.
- **Ideas to take** *(proposed, none decided)*: the eye on each panel; colour hints and names on the curve; wheels for grading, with the sliders kept for exact values and the keyboard.
- **Leave** *(proposed)*: the two extra saturation curves and more places to do what the mixer does. Eight curves in one list is a lot for a beginner.
- **Apple Photos** *(open)*: would be a second source next to folders, through Apple's PhotoKit. rawflow also refuses HEIC today
  (`crates/core/tests/decode.rs`), the format iPhones normally save, so reading HEIC comes first. How RAW originals, downloads and saving back would work is *not checked*.

**Darkroom and LightCraft in use** (owner's two screen recordings, 2026-12-27, read as still frames: one every 3 s, closer at five moments.
How smooth the movement feels cannot be judged this way)

| Darkroom does | Why it works | rawflow today |
|---|---|---|
| One slim column of tools; closing the panel lets the photo grow into the space | The photo is the biggest thing on the screen | S15 draws tools on the right edge |
| Crop shapes say what they are for: "4:5 Instagram", "9:16 Story", "5:7 Print" | Nobody has to know what 4:5 is | Numbers only (`edit.rs`) |
| Frames: a coloured border; the first colours look picked from the photo itself | Ready to post, and it always matches | None |
| Before/after keeps the crop and frame on both sides | Only the colours differ, so the edit is easy to see | *Not checked* |
| "Reset Edits" in one click, then Undo brings everything back | Safe to try | Undo exists; reset of all *not checked* |

Its weak spots: the tool icons have no names; from the first paid tool on, a "Try Free" bar lies over the bottom of the photo; the price sheet
covered the screen (₹519 a month, or ₹1,399 for the first year, then ₹1,999); the library is all of Apple Photos, so screenshots, QR codes
and videos sit between the photos.

| LightCraft 0.24.0 does | Lesson for us |
|---|---|
| A tour of several pages, then a question about downloading lens data, before the first edit | First run: straight to a photo |
| 24 sample pictures are there at once | Good: something to try without own photos. Ours should be real photos; these are drawn |
| "Auto" and "Auto Fix" next to each other; on the first picture the main light sliders ended the same (Exposure −0.78, Contrast 68, Highlights −66, Shadows 52) and a pink sunset came out darker and grey-green | One Auto button. Test it on sunsets: it must not take the mood away |
| The progress box lies over the photo, and over the map's own controls | Progress never covers the photo |
| "Preparing photos" went from 1 to 10 of 24 in about 33 s, stopped, and began again at 0 | Keep what is done; never start again from zero |
| One photo (LC01354) is dark and grey in the grid, the strip and Compare, and bright when opened alone | The same photo must look the same everywhere |
| Clicking "Edit" said "Edit On" while the panel stayed folded | A click must show its result, not only say it |
| About ten small icons without names below the photo and a dozen to its right; presets are a list of names | Fewer, named; show a look as a picture |

**Side by side:** LightCraft shows more tools, Darkroom shows more photo. For a beginner's editor Darkroom is the one to learn from *(Claude's reading)*.

**RedLnx's setup and Settings** (all 6 setup steps and 13 Settings pages seen; nothing saved or switched)

| Seen | Lesson for rawflow |
|---|---|
| Setup has 6 steps. Step 2 suggests a 6.93 GB download; the owner's 3.43 GB took about 2½ minutes on a fast line. Three minutes in, no photo had been shown | A photo first. Nothing to download before the first result |
| Step 3 restarts the app to create the catalog. The owner's recording is black from that second on; the app's log shows the setup was still finished, so probably only the recording lost the window | Never restart during setup |
| Step 4: "Import my photos" (also Lightroom catalogs and presets) or "I'm new". "I'm new" goes on without asking for a photo | Everyone starts with their own photos, or the sample trip |
| Step 5 "Your look": two versions of one photo side by side, one click picks and moves on. 5, 10 or 15 pairs, on the maker's stock photos: open or deep, cool or warm, quiet or vivid, soft or crisp, natural or pushed | Best idea in the setup: no sliders, no jargon, seconds long. Proposed: the same on the user's own photo, on the first pick (first-launch.md §3.9), 5 at most, always skippable |
| Step 6 "You're ready": the picks become a radar chart (CONT, HIGH, SHAD, CLAR…), not a photo | End on the user's photo with their look on it |
| Welcome is a personal letter from the maker | One honest, human line helps; a full page before the app does not |
| Settings: 13 pages with a search field; several hold one to five rows | Few pages in the normal Mac Settings window |
| Privacy: one page, plain sentences saying what each online feature sends | Copy the plainness |
| Catalog: free space on the disk, and a warning that the backup is on the same disk as the catalog | Warn the same way in backup |
| Shortcuts: a drawn keyboard, click a key to see or change its action | Nice, but later |
| Smart features: each model with its size, licence, check and delete buttons | Show size and delete for our one optional model |
| On a Mac it shows Ctrl and Meta keys, "from this PC", provider "Vulkan", and jobs named "Semantic V1" and "Embedding Immich App/ViT L 16…" | Where native wins: Mac keys, Mac words, no engine names |

**RapidRAW's start screen and Settings, looked at 2026-12-27** (1.7.4; nothing switched. First-launch wording read in its source, since the app was already in use)

| Seen | Lesson for rawflow |
|---|---|
| No setup at all: a photo, one line of text and one button, "Open Folder". Later it says "Welcome back!" with "Continue Session" first | The bar to beat. Our first screen should be this short |
| After the folder opens, nothing says what to do next | Our opening: lead from the first photo to a finished trip |
| The next launch opened on "Recently edited" | Reopen where the user left off |
| Settings live beside the start-screen photo: 3 tabs (General, Processing, Controls), but General and Processing are long scrolls. No search field seen | Few pages, each short |
| Almost every setting has one plain line saying when to change it ("Turn it off if adjusting feels laggy") | Copy this habit. Best settings text of the two rivals |
| Many choices are about the engine: render scale, processing backend, thumbnail sizes, tonemapper | Pick a good default and don't ask |
| "Speed Edit": a row of keys steps through the chosen sliders, drag on the photo to change, Shift for fine | With RedLnx's wheel, the second sign that editing without looking at a panel matters |
| Import ratings, labels, keywords and albums from Lightroom Classic, Capture One, darktable or digiKam | People switching need this; ratings first |
| A default look per camera; automatic lens correction is off by default | Per-camera defaults fit "personal look" |
| Storage list: what each cache uses, its limit, a Clear button | Copy, much shorter |
| "Delete All Edits" sits in the same list as harmless items like "Reset Workspace Layout" | Keep destructive actions apart, and undoable |
| "Special Thanks" names every project and model it uses | Do the same; our licences ask for it anyway |
| It writes its edit file (`.rrdata`) next to the photo, here on the camera card | rawflow keeps edits off the card; worth saying plainly |
| On launch it queued a background AI job for an edited photo by itself | Say when background work starts, and why |
| Shows Mac key symbols (⌘) | Native keys alone won't set us apart from RapidRAW |

**RapidRAW's library and editor, looked at 2026-12-27** (two edited JPGs, no slider moved; culling, merge, video and the right-click menu not opened)

| Seen | Lesson for rawflow |
|---|---|
| Library and editor share one frame: left panel, photo area, right panel. Opening a photo changes only the middle | Copy the calm: panels must not jump when a photo opens |
| The same sliders work in the library, on the selected photo, without opening it | Good for **Please check**: fix a photo in place and move on |
| A split view: big photo beside the grid | Best view for checking a trip; try it for Please check |
| Right side is six icons without labels (adjust, crop, masks, inpainting, presets, history); one panel at a time | One panel at a time is good; show the names |
| Adjustments is one long scroll: Basic, Curves, Color, Details, Effects, all sections open, ending in glow, halation and light flares | First 6–7 controls, the rest on request |
| "Tone Mapper: Basic / AgX" is the first control in Basic | Never put an engine word first |
| Community presets are previewed on the user's own photos, two of them side by side in each tile, with the author's name | Copy: judge a look on two different photos of the trip, not one |
| The presets panel is empty until you fetch some | Ours already ships with looks; show them on the user's photo at once |
| History groups quick changes and names the controls, but nine steps in a row just say "Masks", with no values | §3: say what changed, "Sky: exposure 0 to -0.5" |
| Export is a side panel with about 6 sections and file-name codes | One Export button with the last settings; the rest behind "Options" |

**Chiaro, read 2026-12-27** (site, README, roadmap and three design notes at `45eaaa8`; app not run, code not read)

| Found | Lesson for rawflow |
|---|---|
| MCP server built into the app, no API keys and no chat box: the user brings their own agent | Same split for item 5 in §2. "Agents can edit" is not unique to us |
| Every agent change must carry a sentence saying why, shown in the window; the user's own input is locked meanwhile | Copy the reason, and keep it in History (§3). We'd rather propose edits the user accepts than lock them out |
| `get_stats` gives the agent measured brightness, clipping and a histogram, beside a preview image | Give agents numbers as well as a picture |
| The server hands out its own editing guide, so there is no skill to install | Copy when we build item 5 |
| Its first web-origin check could be fooled, so a web page could have driven the app; fixed 2026-08-25 | If we ever open a local port, compare the origin exactly |
| Its roadmap plans a CLI for whole shoots, because MCP costs one model turn per call | We already have the CLI. Say so |
| Click a value, then drag on the photo to change it | Third rival that edits on the photo, after RedLnx's wheel and RapidRAW's Speed Edit |
| A camera card shows up on the start screen, ready to edit with no import. Edits for card photos are kept on the Mac | Seeing photos before copying fits "a photo first" |
| Not notarised: macOS blocks the first launch of every version | Sign and notarise ours |
| Its roadmap says a 5,000-photo folder holds several GB of thumbnails in memory, and lists VoiceOver labels as still to do | Large trips and accessibility are places to be better |
| The site says it in one line, then one short block per feature with a picture | Same shape works for our page, with the trip as the story |

**The RawLabs and Albedo, READMEs read 2026-12-27** (no app run, no code read; found while checking names)

| Found | Lesson for rawflow |
|---|---|
| dancancer's RawLab asks before an agent takes over, previews without writing, and has Stop and Undo | Same idea as item 5 in §2: the agent proposes, the user decides |
| Its AI assistant uses a model on the computer by default; a cloud model is opt-in | The right default if we ever add one |
| Export removes GPS and serial number unless the user keeps them | Copy: a safe default, one line to explain |
| kamemamo's RawLab matches colours to a sample photo | A quick way into "your look" from one favourite photo |
| It marks a photo "export again" when it was edited after export | Fits Ready / Please check |
| Albedo publishes its speed figures with the machine they were measured on | Do the same if we ever talk about speed |

**LightCraft's issues and pull requests, read 2026-12-27** (2,826 issues, 4,324 PRs, open and closed)

About 1,295 issues look like they come from real users; the rest are bots, agents and code reviews. Counts are sorted by title words, so
they are **rough sizes**. "Closed" is GitHub's word; nothing was tried in the app.

| What users say is wrong | Issues | Lesson for rawflow |
|---|---|---|
| Colours wrong, flat or dull when a RAW opens ([#515](https://github.com/storytold/lightcraft/issues/515)) | 121 | The first view decides trust. Ours must look close to the camera's own picture, and say when it is only the camera's preview |
| A file does not open, or only its preview shows ([#2791](https://github.com/storytold/lightcraft/issues/2791)) | 90 | Publish an honest list of cameras we tested |
| Import and library faults ([#1401](https://github.com/storytold/lightcraft/issues/1401): photos wrongly called duplicates) | 80 | Finish these before adding tools |
| Crop, straighten and lens faults; straighten turned the frame, not the photo ([#2319](https://github.com/storytold/lightcraft/issues/2319)) | 53 | S15 §3.5: turn the photo under a still frame |
| Crashes, freezes, slowness | 49 | Reliability before features |
| Auto gave two very different photos the same settings ([#1167](https://github.com/storytold/lightcraft/issues/1167)); darkened photos ([#3930](https://github.com/storytold/lightcraft/issues/3930)) | part of 39 | S15 §3.4: measure each photo, show each result, test on very different photos |
| Masks and brush misbehave | 27 | Fewer mask tools that work |

| What users ask for | Issues | Lesson for rawflow |
|---|---|---|
| More cameras, RAW+JPEG pairs ([#233](https://github.com/storytold/lightcraft/issues/233), 24 votes, the most of any issue); Fuji profiles have 15 ([#380](https://github.com/storytold/lightcraft/issues/380)) | 59 | The top request. We cannot chase every camera: say what works |
| A layout like Lightroom Classic ([#1217](https://github.com/storytold/lightcraft/issues/1217)) | 43 | Do not chase. Our person has not learned Lightroom |
| Lightroom catalogue import ([#197](https://github.com/storytold/lightcraft/issues/197), 17 votes, closed) | 10 | Same: these are people leaving Adobe, a different person from ours |
| Filters, sorting, folders | 42 | Item 7 in §2 |
| Presets and film looks | 26 | We ship 72 looks; show them on the user's own photo |
| Better masks | 20 | S15 §3.6 |
| "Remove from the library, or delete from disk?" ([#1706](https://github.com/storytold/lightcraft/issues/1706), 18 votes) | 5 | Second most votes. Ask, and say what stays on the disk |

**Where rawflow stands on these** (our code, 2026-12-27; nothing was run on real photos for this table)

| LightCraft users say | rawflow today | Still to do |
|---|---|---|
| Colours look wrong at first | Shows the camera's own JPEG first, then our render | *Not measured:* how close the two are. Compare them on real photos before release |
| My camera does not open | Checked with Sony files and one each from Canon, Nikon, Olympus, Panasonic and Pentax (STATE.md, entry 43) | Publish that list, and say when a camera is not on it |
| Auto treats every photo the same | Exposure and noise are measured for each photo | One button that shows each result (S15 §3.4) |
| Masks need files found by hand | One button downloads the people model, with size and licence shown | Nothing |
| Clipping colours look like a fault | Two switches with names, under the histogram | Nothing |
| Delete leaves the file on the disk | No way to delete a photo in the app was found; only a folder can be removed from the library | Decide: offer "Move to Trash", or say plainly that rawflow never deletes your files |
| Lightroom catalogue | Not read | Leave it |

**Where beginners got stuck:** clipping warnings that look like damage ([#3894](https://github.com/storytold/lightcraft/issues/3894)); three model files to find
and copy by hand before a mask works ([#2321](https://github.com/storytold/lightcraft/issues/2321)); a delete that leaves the file ([#4894](https://github.com/storytold/lightcraft/issues/4894)).

**Its merge bot.** A trusted person comments "merge"; the bot runs an AI review, repairs what it finds and merges PRs in batches. GitHub asks for no
approval and no passing check. In the last 30 days an ordinary PR took a median of 32.6 hours to merge and a bot batch 0.9. Most of the speed
comes from 532 PR authors, many with agents: October had 1,262 merges, before the bot's first one on 5 December. The price: 440 open PRs at one point
([#2580](https://github.com/storytold/lightcraft/issues/2580)), and 193 follow-up issues the bot opened for leftovers.
**For us:** do not compete on speed. Keep the checks required, and copy its public list of known faults ([#4848](https://github.com/storytold/lightcraft/issues/4848)).

## 2. What to copy, in order

Effort is as in `feature-gaps.md`: S = one session, M = a few sessions.

| # | Feature | Who does it better | rawflow today | How we make it better | Effort |
|---|---|---|---|---|---|
| 1 | **History that says what changed** | RapidRAW: control, value and time per step | A slider change is listed as "Edit", with no control, value or time | §3 | S–M |
| 2 | **Second copy during import** | PixelLoupe: "Make a Second Copy" | Backup is a separate, later step; the owner's Salzburg trip has none recorded | Hash-check the copy and count it as the backup that free-card needs. Safety then costs one tick, and nobody has to know the problem first | M |
| 3 | **Adjustable culling** | PixelLoupe: sliders re-filter at once, without measuring again. RapidRAW: picked photos and those with 2+ stars are never suggested | Fixed thresholds, measured at 26% precision and 59% recall (`p4-exit-check.md` §6) | One "stricter / looser" slider over stored scores, showing live how many photos it would reject | M |
| 4 | **Compare similar shots** | RapidRAW: up to 12 burst frames, drop the weakest one by one. LightCraft: Compare with synced zoom | The core groups similar frames, but the Cull screen is a flat list of suggested rejects | Open on the group with our suggested best and its reason, all zoomed to the eyes or the focus point | M |
| 5 | **MCP server** | LightCraft: headless or attached to the running app. Chiaro: always on inside the app | A CLI with JSON output and `rawflow serve`; no MCP server and no agent skill | An agent *proposes* edits for a whole shoot; the user accepts or rejects them; one undo removes the batch | M |
| 6 | **Contact sheet** | LightCraft (PDF); darktable-mcp gives agents one | `review` writes a web page, but it does not show edits made since with `edit` or `look` | One labelled image of many photos, current edits included. Lets a person or an agent judge a shoot without opening 300 photos | S |
| 7 | **Search by camera, lens, ISO and date** | LightCraft: `iso:>800 camera:x2`. PixelLoupe: filter columns | Stored in the library but missing from `Filter` | The same words in the app, the CLI and agent requests | S |
| 8 | **A better starting point** | RapidRAW: a default preset per camera, or a start matched to the camera's own JPEG | Auto look, from EXIF rules and scene | Start from the user's taste profile, and from the camera JPEG until there is one | M, after the taste profile |

**Leave out:** video, slideshows, maps, printing, publishing services, panoramas and face recognition. Rivals have some or all of these.
They serve people who live in the editor, and each would cost us the focus that sets rawflow apart.

**Already ours, keep it visible:** Auto gives a reason for each look, and free-card deletes only after a hash check and a
person's yes. A keyword search of RapidRAW's source found no card or backup check. LightCraft's source was *not checked*.

## 3. Worked example: History

### 3.1 What RapidRAW does

From the owner's screenshot and its source:

| Good, copy it | Weak, improve it |
|---|---|
| Names the control and its new value: "Blacks +25" | Shows only the new value, not what it was |
| Time on every step | "Tone Mapper" three times and "Auto Adjust" twice, with nothing to tell them apart |
| Current step stands out; later steps are dimmed, not lost | Each nudge of one slider is its own row ("Blacks +3…", then "Blacks +25") |
| Right-click makes a snapshot from any step | "Show Clipping On" is listed, though it does not change the photo |
| History survives a restart | The tooltip repeats the row's text and covers the row below |

### 3.2 What rawflow does today

- Every step stores the **whole edit document** and its time (`HistoryEntry`), so better labels also work for old steps.
- `edit::origin_label` turns origin `edit` into the word "Edit". The owner's library has 2,294 such steps.
- The Mac app always sends `presetName: nil`, so a preset step reads "Preset", without its name.
- S05 item 15 asks for the time on each row. The Mac list leaves it out.
- The Mac app asks for each label in its own request: up to 200 or more requests per photo.
- Clicking a step adds a new "Restored" step, so looking around makes the list longer.

### 3.3 Proposal

```
HISTORY
 Today
 ●  Blacks            +35 → +25     2:34 PM
 ○  Exposure           0 → −0.03    2:29 PM
 ○  Pasted from DSC01408            2:29 PM
      Exposure, Contrast, 2 more
 ○  Auto: Muted Slide 70%           2:28 PM
      Crowd, people in shadow lifted
 Yesterday
 ○  Vignette, 4 steps  0 → −20      6:10 PM   ›
 ○  Original
```

1. **Say what changed, from what to what.** The core compares a step with the one before it. One control: name, old value,
   new value. Several: the first two names, then "N more". Values are the numbers the slider shows.
2. **One row per intention.** Steps in a row on the same control within 60 seconds fold into one, and can be opened.
   Only the display folds; every step stays stored, and undo is unchanged.
3. **Hover to preview.** Pointing at a step shows it on the photo and writes nothing, as the Look panel does for presets.
   A tooltip appears only when the text is cut off.
4. **Click to go there.** The marker moves and later steps stay listed, dimmed and marked "later", until the next edit
   replaces them. That is how undo works already. Pinned and synced steps still come back as a copy.
5. **Say why.** An Auto step shows its reason. A paste names the photo it came from.
6. **Use a step.** Right-click: "Name this step", "Copy this edit", "Apply to selected photos". The last one is not in
   RapidRAW's or PixelLoupe's history menu (LightCraft's was *not checked*), and it leads into finishing a shoot.
7. **One request.** The history reply carries the finished labels.

The taste profile can later read the same comparison: "after Auto, this person usually lowers the blacks" is a
History label counted over many photos.

### 3.4 Where it would change

| Place | Change |
|---|---|
| `crates/core/src/edit.rs` | A function that describes the difference between two documents. Reuse the control names from `panel()`, as `clipboard_label` does |
| `crates/core/src/library.rs` | `HistoryEntry` gains the text; a paste stores its source in the existing `label` column, so no migration |
| `crates/api`, CLI | `library_history` and `edit history` return the text; regenerate the Swift and TypeScript types. `preview_hover` takes a preset id only, so it must also accept a history step |
| `mac/` `HistoryList` | Layout, folding, hover, menu |
| S01 item 10, S05 item 15, S10 | Spec text, changed together with the code |

Limits: pastes made before this change cannot name their source. The Auto reason is stored for the current look only, so
older Auto steps may have none.

### 3.5 Acceptance cases (proposed)

| Case | Expected |
|---|---|
| H-1 | Blacks from +35 to +25 reads "Blacks +35 → +25", and both numbers match the slider's, with and without a preset |
| H-2 | A step that changes four controls names two and says "2 more" |
| H-3 | A preset step shows the preset's name |
| H-4 | Five nudges of one slider within 60 s show as one row; opening it shows five; undo still goes back one nudge |
| H-5 | Hovering any step, then leaving, writes nothing: same history, same revision |
| H-6 | Clicking an older step adds no row; later steps stay until the next edit |
| H-7 | An unreadable step is listed, cannot be clicked and says why |
| H-8 | A photo with 200 steps needs one history request |
| H-9 | VoiceOver reads the change, the time, and "current" or "later"; nothing is shown by dimming alone |

### 3.6 Decided (owner, 2026-12-26)

- The layout in §3.3 is approved.
- A click moves to the step, like undo, instead of adding "Restored". S01 item 10 and S05 item 15 change when this is built.

## 4. Next

The owner picks a direction first: [directions](../directions.md).

## Sources

- RapidRAW: <https://github.com/CyberTimon/RapidRAW> at `a80cf5c`
- LightCraft: <https://github.com/storytold/lightcraft>, README read 2026-12-26, issues and PRs 2026-12-27
- PixelLoupe: <https://github.com/twlatl/PixelLoupe> at `440ab42`
- Chiaro: <https://chiaro.arjunphull.dev/>, <https://github.com/arjunphull123/chiaro> at `45eaaa8`
- RawLab: <https://github.com/dancancer/RawLab> at `b443dcb`, <https://github.com/kamemamo/rawlab> at `36d9390`,
  <https://github.com/AyedaOk/rawlab> at `697e369`, READMEs
- Albedo: <https://github.com/ZahakJ/albedo> at `d21b461`, README
- darktable-mcp: <https://github.com/w1ne/darktable-mcp>, README
