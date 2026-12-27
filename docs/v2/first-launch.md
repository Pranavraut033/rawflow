# First launch (blueprint)

> Status, 2026-12-27: **ready with named assumptions (§7.3) for Phases 0 and 1 only.** Phase 2 onward waits for the Phase 1
> results and the S15 spec sheet. Nothing here is built. Written for a build session that has not seen the conversation behind it. "Branch" means `feat/pro-tools`, merged into `main` since (`da7734f`).
> Screens and behaviour are now in the draft sheet [S15](specs/S15-first-trip.md), part 1.
> Concept and owner decisions: [directions.md](../directions.md). Rivals: [competitor-study.md](competitor-study.md).
> Items marked **Owner** are not decided. Numbers marked *(proposed)* are starting points, not findings.

## 1. Context and objective

**In one line (owner, 2026-12-27):** a beginner-friendly photo editor to get started, and powerful enough to stay.

Editing by hand comes first. Auto is one button, predictable and without an agent. Fewer features that always work beat more features.
"Finish the trip", the earlier promise, is **parked** (owner, 2026-12-27): [finish-the-trip.md](finish-the-trip.md).

**For:** hobby photographers with an Apple silicon Mac who shoot RAW and come home with a few hundred photos they never
finish. They keep their current editor and try rawflow on one trip. People who use AI agents come second.

**Goal of the launch:** a stranger downloads the app, gets a good result in the first session, and starts a second trip
without being asked. Someone who has a bad first try is unlikely to come back, so the launch waits for quality, not a date.

**The gap:** RapidRAW and RedLnx are strong at tools. In the screens looked at on 2026-12-27, neither says which photos are done and which still
need a look ([competitor-study.md](competitor-study.md) §1). More tools, or being native, will not set rawflow apart. Without "Finish the trip",
what is left to stand out with is being easier to start with and giving good results from Auto. Phases 1 and 5 test both.

**What one person does today:** in the owner's library, 413 of 861 photos were straightened by hand, and 414 of 606 photos that had an edit
pasted onto them were edited again. That is one person's trip, probably with some testing mixed in.

**Appetite:** not stated, **Owner**. Until it is, only Phases 0 and 1 are committed work.

## 2. Invariants and non-goals

**Fixed**

- Everything in BLUEPRINT.md §2 still holds: core owns all logic, originals are never changed, no account, no telemetry.
- Everything can be done by hand; no step needs automation or an agent (owner, 2026-12-27).
- The same edits on the same photos give the same result.
- rawflow proposes and the user decides. Auto writes ordinary edits that can be undone.
- Auto may replace a value set by hand, but its button warns first, by name (owner, 2026-12-27).
- A level angle is measured on each photo and never copied from another, not even a near-identical frame.
- Never promise "learns your style", a percentage of finished photos, or "faster / lighter than X".
- No RapidRAW or RedLnx code (both AGPL-3.0). Ideas are fine.

**Not in this launch**

- Automatic crop or perspective. Nothing is applied silently except level, light and look.
- A look carried from one trip to the next.
- Editing at the pointer (RedLnx's right-click wheel, RapidRAW's Speed Edit). Worth a look right after launch.
- MCP server and agent launch, a look gallery, a web page for shared looks.
- RapidRes 2x, AI denoise, visible cull improvements, shake reduction, negatives (**Owner** to confirm they wait).
- Video, tethering, Lightroom import, HEIC, Windows, Linux and Intel Mac apps.
- Reading Nikon High Efficiency files. The app explains the failure instead (§3.7).

## 3. Design

### 3.1 The flow

1. **Open** a folder or the sample trip. A photo is on screen after one choice.
2. **Edit by hand**, or press **Auto**: it corrects light, white balance and noise, measured on that photo. "Which do you prefer?" can give a starting point on the first photo.
3. **Several photos:** select them, then Auto, or copy and paste an edit. One undo for all.
4. **Export.** The number of photos left to edit is always visible.

Screens: [S15](specs/S15-first-trip.md). Sections 3.2, 3.3 and 3.5 moved to [finish-the-trip.md](finish-the-trip.md) (parked).

### 3.4 Levelling

- Find the tilt from straight lines near level and near upright. Level only when enough of them agree.
- **Camera tilt reading: not in this launch.** rawflow cannot read it yet, and the owner's Sony files have none to test against.
- A photo already straightened by hand gets the warning badge (S15 §3.4). Leave the photo alone when the user cropped it, the evidence is weak or disagrees, the angle is under 0.3° or
  over 10° *(proposed)*, or the trim would cut a face.
- When it leaves a photo alone, it says so: "Straighten: not sure, left alone".
- Write our own detector from textbook methods. Do not use the LSD reference code; it is AGPL-3.0-or-later.

### 3.6 History

History shows old and new value, the time, and what an automatic step did: "Auto: light +0.4, noise 18". Masks and other tools say what changed too ("Sky mask: exposure 0 to −0.5").
Layout and behaviour are approved in competitor-study.md §3.

### 3.7 First run and first photo

- **Welcome:** two choices, *Open a folder* and *Try the sample trip*. A line below offers import from a card. Nothing comes before it: no
  setup steps, no required download, no restart, no questions. The first photo is one choice away.
  Later launches reopen the last set and say what is left ("12 photos left to edit").
- **Sample trip:** 12 to 15 real RAW photos with mixed light and a few crooked horizons. At about 24 MB each that is roughly 300 to 360 MB,
  so it is a **download with its size shown**, not part of the app. It opens as its own set, clearly marked, removable in one click, and never mixed
  with the user's photos.
- **Camera list:** three states, plus an optional note: *tested* (opened, and colour approved by the owner), *opens, not tested*, *not supported*. Shown on the website
  and when a photo from an untested camera is opened. The note can carry an exception ("Nikon Z 8: tested, except High Efficiency files")
  or say "opens, colours not right yet".
- **Lens correction:** Lensfun data fixes bent lines, dark corners and colour fringes for lenses that are not Sony. Sony keeps using the
  correction stored in the file; never apply both. Correct only when camera and lens match one entry for sure. Otherwise change nothing, say
  "no profile for this lens", and let the user pick one. It runs before levelling, because bent lines give a wrong angle.
- **Unsupported files** say why. For Nikon High Efficiency: "This photo uses Nikon High Efficiency compression, which rawflow can't
  read yet. Set the camera to Lossless compressed for new photos."
- **Next photo ready:** keep the last photo and load the next one along the filmstrip, inside the existing memory budget.
- **Hidden for launch:** backup and clearing the card (one setting), cloud accounts, suggested rejects, and the Sync and Upscale menu items.
- **Preset sharing:** fix it (send exactly what I see, keep warmth) or hide Share and Import together. **Owner.**
- **Feedback:** "Report a problem" shows the text first, with no photos or paths, and the user sends it.
- **New version notice:** asks GitHub for the version number only, says so, and can be turned off. It must also see 0.x releases,
  which our workflow marks as pre-releases.

### 3.8 Rejected alternatives

| Alternative | Why not |
|---|---|
| One edit pasted on everything | Works today and is RapidRAW's recipe. It is the baseline to beat, and the fallback |
| Train a personal model | Needs far more photos than one trip, and cannot explain itself |
| Auto look only | It uses our taste, not the user's |
| Bundle the sample trip | Makes the download about 300 MB larger for everyone |
| A setup wizard | RedLnx has six steps and suggests a 6.93 GB download before the first photo. RapidRAW starts with one button |

### 3.9 Screen rules, from looking at both rivals

- **The layout stays put.** Opening a photo changes the middle only; panels do not jump.
- **Essentials first.** Use the existing adaptive panel rules (S10 §2.4); the Mac app does not have them all yet (S14). Never lead with an engine word such as "tone mapper".
- **Every icon has a visible name**, at least for the main tools.
- **Looks are previewed on the user's own photos,** two different ones side by side, because a look can suit one and spoil the other.
- **Settings:** few short pages. Each setting has one plain line saying when to change it. Engine choices get a good default instead of a
  setting. Anything that deletes stands apart from the rest.
- **Background work says what it is doing and why.**
- **"Which do you prefer?"** (owner, 2026-12-27: in the first version): two versions of the user's own photo, one click picks. At most 5 pairs, always skippable. The answers
  become an ordinary edit on that photo, ready to change or undo; they are not a profile and are not kept for other trips. Idea from RedLnx's setup,
  which asks on the maker's photos and ends on a chart.

## 4. Architecture and file mapping

| Part | Exists (branch) | New |
|---|---|---|
| Auto | `auto.rs` `light`, `noise`; `normalize.auto_wb`; `workflow.rs` `auto_batch`, `paste_batch` | One Auto over all parts, for one photo or many; which values were set by hand |
| Levelling | Manual `geometry.straighten`; crop frame in `geometry.rs` | `level.rs` |
| Undo for many photos | `Library::commit_batch`, `Library::undo_batch`; the app keeps only the last report in memory | *Not checked:* whether that is enough |
| Lens correction | `lens.rs`: Sony distortion, manual amount; `optics.profile` reserved in S12 | Lensfun database plus the `lensfun` Rust crate, or our own reader |
| Clear file errors | `raw_err` in `render.rs` turns every decoder failure into "damaged" | Detect Nikon High Efficiency and give it its own error code |
| Commands | One table in `crates/api/src/registry.rs` | Auto in three sizes, for one photo or many |
| CLI | `look auto`, `edit paste` | The same Auto |
| Mac app | Library, Edit, `runBatch` | S15's screens, welcome |

Module and command names are proposals. The spec sheet settles them.

## 5. Roadmap

Each phase starts with the one before it closed. The owner may stop after any phase.

### Phase 0: Settle the ground (owner)

- Judge the before/after sheets for the new look, add 10 to 15 hard photos (snow, sunset, backlit people, rooflines).
- ~~`feat/pro-tools` finished and merged into `main`.~~ Merged (`da7734f`). S15 lists which tools show at first.
- **Rival check, first of all:** the owner finishes one real trip in RedLnx and notes what was good, slow or wrong. If it already does the job
  well for someone without past edits, stop and rethink the promise before any code.
- **Done when:** the look is approved in writing, the branch is merged, and the default look is frozen.

### Phase 1: Proof of Auto

**Needs the owner's go-ahead before any code.** Throwaway code in `spikes/`, on a **copy** of the owner's library. Results go into `docs/spikes.md` as measured.

- **Auto:** on about 30 mixed photos (dark, bright, warm light, snow, backlit), the owner marks each result "keep" or "I would change this". The owner sets the limit before the run.
- **Test 1c, levelling:** compare with the 413 angles set by hand, plus about 50 unstraightened photos the owner marks level, crooked or can't tell *(proposed)*. Report wrong levelling as
  a count. Pass *(proposed)*: clearly better than always answering the same angle; of the photos it levels, 95 % within 1° of the hand angle and at most 1 % more than 2° off; it levels at
  least 40 % of the crooked ones. If it fails, Auto leaves straightening alone and Draw a line does the work.
- **Done when:** both results are written down and the owner has seen them.

### Phase 2: The calmer app

S15 §6, steps 1 to 3: Edit in one place, History and Details, Auto with its warning, then Library. Each view from its approved wireframe.

- **Done when:** the owner edits and exports one real trip in the app without going back to another editor, and writes down what was in the way.

### Phase 3: The rest of S15

The four pages, "Which do you prefer?", and next photo ready. Draw a line, Guided, Upright and the smart lasso only if each passes its own test.

- **Done when:** S15's cases pass, and the wait for the next photo is measured before and after.

### Phase 4: First run

Welcome, sample trip, camera list, Lensfun lens correction, clear errors, hidden parts, sharing fixed or hidden, feedback, version notice, icon, real About text.

- **Done when:** nothing visible is unfinished or does nothing, checked screen by screen in a running app by the owner, §3.9 included; and a new
  user account reaches its first own photo with one choice and no download.

### Phase 5: Release candidate

- Signed and notarised build, opened on a Mac that never built rawflow.
- Before any build leaves the owner's Mac, the app contains rawflow's licence and the notices of every bundled library, model and preset, opened
  from About, with a link to that version's source.
- 1,000 photos on the smallest supported Mac: browsing stays usable while Auto runs on all of them. Numbers recorded.
- **Done when:** three strangers, watched and not helped, each finish and export a trip. Record the time to the first photo and to the export, and
  every place they stop to ask what to do.

### Phase 6: Open the door (owner only)

The order below is a recommendation. **Owner.**

Small rounds by camera brand, invited personally → public release, with the one waitlist mail that day → agents later. Before the public
release, `docs/LAUNCH.md` and the website (all languages) are rewritten to this promise. The owner asks testers whether they started a second
trip, because the app does not report it. Move on when most testers start a second trip without being asked and no
report of lost work, wrong colour or a failed first launch is open.

**If time runs short, cut in this order:** smart lasso, Guided and Upright, card line on the welcome screen, sharing (hide it), Lensfun
(the manual slider stays). Never cut: undo, the warning before Auto replaces a hand-set value, signing.

## 6. Risks and open questions

| Risk | What we do | Owner of it |
|---|---|---|
| RedLnx (public since 2026-12-06) already edits a shoot from past edits plus a few edits in that shoot | Rival check in Phase 0. It needs 24 past edits to start, and takes time to learn; we aim to be easier | Owner |
| Without "Finish the trip" nothing in the feature list is unique; RapidRAW has a one-click Auto too | Be clearly easier to start with, and check it with strangers. Say so plainly in the launch text | Owner |
| Darkroom already is the easy native editor, with 11 years and an Apple award behind it | No answer yet. "Free, straight from your memory card" is not part of the main line (owner, 2026-12-27) | Owner |
| Auto gives a poor result and people stop trusting it | Phase 1 before any screen; one undo | Build session, then owner |
| All evidence is one person, one camera, one trip | Borrowed photos; brands chosen for testers | Owner finds people |
| Colour is wrong on other cameras | Owner judges the 46 test files that open by eye before a camera is called tested | Owner |
| Nikon High Efficiency is common on new bodies | Clear message now; watch dnglab pull requests 835 and 1023, both open | Build session |
| Levelling "fixes" a tilt that was meant | Leave weak cases alone, visible in history, one undo, a switch | Test 1c |
| Memory on a full trip | Use the existing decode limits; measure in Phases 2 and 5 | Build session |
| Another session is changing the same files | Start only after the merge in Phase 0 | Owner |

**Open, for the owner** (ask one at a time)

1. Preset sharing: fix or hide? Suggested: hide, fix right after launch. (before Phase 4)
2. Can agents, RapidRes, AI denoise, cull improvements, shake reduction and negatives wait? Suggested: yes. (before Phase 2)
3. Which 12 to 15 photos can be the sample trip? No recognisable people, GPS removed. (before Phase 4)
4. Who lends photos from Canon, Nikon and Fujifilm cameras, to judge the colour? (before Phase 4)
5. The public name. Femtograph was the latest idea; no trademark search was done. (before Phase 5)

## 7. Handoff notes for the build session

Only §7.4 lists owner decisions. The rest of sections 1 to 5 is the recommended plan. Only what the owner typed counts as decided.

### 7.1 Project rules

| Rule | From |
|---|---|
| No behaviour without an accepted spec sheet. S15 part 1 is a draft; part 2 (levelling) is written after Phase 1. Both must be accepted before Phase 2 | `docs/ENGINEERING.md` §2 |
| Every `Snn-An` case in a sheet needs a test and a row in S11 §3.3, so add cases with their phase | `docs/v2/specs/S11-tests.md`, `crates/core/tests/cases.rs` |
| Core function, then CLI, then `crates/api`, then the app. No logic in Swift | `CLAUDE.md` |
| A new command also needs the registry fixture, bindings and `mac/tools/gen.sh` | `docs/agents/tauri-app.md` |
| Stored formats: additive or versioned, with a migration and an old-file test | `docs/ENGINEERING.md` §2 |
| Wireframe and the owner's OK before each view. The owner judges how things look | `CLAUDE.md` |
| Never commit photos or `*.onnx`. Test data stays under `/Volumes/ExtSSD/rawflow/` | `CLAUDE.md` |
| Publishing, releases, posting and pushing CI are owner-only | `CLAUDE.md` |
| Read `~/Documents/Workspace/GDPR.md` before writing any privacy text (version notice, feedback) | Owner's global rules |

### 7.2 Camera test, 2026-12-26

51 CC0 files from raw.pixls.us in `/Volumes/ExtSSD/rawflow/samples-cameras/` (1.7 GB; sources and checksums in `SOURCES.txt`).
Each was exported at 1600 px with a release build older than the branch. **46 opened, 5 did not. Nobody has looked at the colour yet.**

| Maker | Opened | Not opened |
|---|---|---|
| Canon | 12 of 12: 80D, 250D, M50, R, RP, R6, R6 II, R6 III, R7, R10, R50, R5 II | |
| Nikon | 10 of 14: D7500, D850, Z 30, Z 50, Z 50 II, Z 5 II, Z 6 II, Z 6 III, Z 8, Z f | Z 5 II, Z 6 III and Z 8 (two files) in High Efficiency modes: `E_DECODE_CORRUPT` |
| Fujifilm | 9 of 9 files, 8 bodies: X-T3, X-T4, X-T5, X100V, X100VI, X-M5, X-T200, GFX50S II | |
| Sony | 5 of 5: a6400, a6700, a7 III, a7 IV, a7 V | |
| Others | OM-1, E-M10 IV, S5, S5 II, G9 II, K-1 II, GR III, iPhone 12 Pro, Pixel 8 Pro, a DJI drone | Leica D-Lux 7: `.RWL` is not a supported type |

### 7.3 Verified and assumed

| Item | Status | How, or how to check | Blocks |
|---|---|---|---|
| No automatic levelling exists | Verified | Searched `crates/` and `mac/Sources` | |
| Batch undo skips photos changed since; the app forgets it on quit | Verified | `library.rs` `undo_batch`; `AppModel+Library.swift` | |
| Batch Auto replaces looks the user chose | Verified | `workflow.rs` `auto_batch` has no such check, `auto::apply` does | |
| The Mac app closes a photo before opening the next | Verified | `EditModel.swift` on the branch | |
| `temp`, `tint` and `wb_pick` are all gains on the photo's own balance | Verified | `render.rs` multiplies them together | |
| Neither rival shows what is done and what is left | Seen on screen, not complete | RedLnx's Smart Cull and Batch Edit and RapidRAW's culling were not opened. The rival check in Phase 0 covers RedLnx | |
| Rivals' photo quality and speed | **Unknown** | Only their screens were studied. Compare on one trip during the rival check | |
| Lensfun may be used in rawflow | Verified | Library LGPL-3.0, database CC BY-SA 3.0 (Lensfun README). Ship the database as separate files with credit; changes to it keep that licence | |
| Lensfun covers common lenses | Verified by name only | 30 of the 43 lens names in the camera test match an entry, 6 more do under another name. No match for phones or the drone | |
| The `lensfun` crate is good enough | **Unknown** | 0.7.0, beta, one author, since April 2026, LGPL-3.0-or-later. Compare its result with the camera's own JPEG on the test files | Lens part of Phase 4 |
| Owner's usage numbers (413 of 861, 414 of 606) | Verified once | Read from a copy of the library | |
| Levelling can be reliable | **Unknown** | Test 1c | Phase 2 |
| The branch look gets approved and merged | Assumed | The owner's verdict on the before/after sheets | Phase 1 |
| Someone lends trips from other brands | Assumed | Ask (§6, question 4) | Phase 4 |
| Colour is good on cameras other than Sony | **Unknown** | Owner looks at the 46 files that open beside each camera's own JPEG | Phase 4 |
| The branch opens the same 46 files | Assumed | Repeat the export after the merge | Phase 0 |
| GitHub Releases can host the sample trip | Size verified: under 2 GiB per file | Terms not checked | Phase 4 |
| Signing works in the release workflow | Assumed | Never run; needs the owner's secrets | Phase 5 |

### 7.4 Decisions log

| Date | Decision | Why |
|---|---|---|
| 2026-12-26 | rawflow is for other people and must be distinct from RapidRAW (owner) | Copied features can be copied back |
| 2026-12-26 | The app picks distinct photos, the user edits them, the app does the rest, geometry included (owner) | A look alone cannot straighten |
| 2026-12-26 | No "80 % need no edit" promise (owner) | Unrealistic; people want their own look |
| 2026-12-26 | Backup does not lead (owner) | Most people do not have this setup |
| 2026-12-26 | The first launch must be polished (owner) | People who uninstall do not come back |
| 2026-12-26 | Keep the downloaded camera files; spec only, no building (owner) | |
| 2026-12-26 | Lensfun for lens correction (owner). In Phase 4 is a proposal | Covers other makers' lenses, which strangers will bring |
| 2026-12-27 | Lessons from RedLnx's and RapidRAW's screens go into this plan (owner). The pointer controls stay a proposal | §3.9, competitor-study.md §1 |
| 2026-12-26 | History layout, and a click moves to that step (owner) | See competitor-study.md §3 |
| 2026-12-27 | "Beginner-friendly to get started, powerful enough to stay" (owner) | RedLnx takes time to learn |
| 2026-12-27 | Hand editing first; automatic edits are optional, predictable and need no agent (owner) | People want control over their photos |
| 2026-12-27 | Good and reliable beats more features (owner) | |
| 2026-12-27 | "Which do you prefer?" is in the first version (owner) | |
| 2026-12-27 | "Finish the trip" is dropped for now; Auto and copy and paste cover many photos (owner). Replaces the 2026-12-26 row "The app picks distinct photos" | No evidence that it works |
| 2026-12-27 | Auto replaces values set by hand; a small badge and a tooltip warn first (owner) | People should know what they lose |
| 2026-12-27 | "Free, straight from your memory card" does not go into the main line; the line stays as it is (owner) | |
| 2026-12-27 | Auto on many photos aims for the same brightness, each photo measured on its own (owner) | S15 §4 |
| 2026-12-27 | Import scrolls sideways and photos keep a recognisable size (owner) | |
| 2026-12-27 | Graphs get dividers with names, as in Darkroom's curve, and the app gets more help of this kind (owner) | Easy for beginners; S15 §3.9 |
| 2026-12-27 | The Export page shows photos developing in a tray, not an envelope (owner) | S15 §5.1 |
| 2026-12-27 | The tray keeps one fixed beat and shows all photos finished in it together; in a long export it sleeps, and the pointer wakes it for a shorter time each time (owner) | S15 §5.1 |
| 2026-12-27 | Export gets presets (owner) | S15 §5.2 |
| 2026-12-28 | Settings is an ordinary window with tabs and icons, not lens rings (owner) | S15 §5.2b |
| 2026-12-28 | Small interactions from the ui-interactions collection on every page (owner) | S15 §5.3 |
| 2026-12-27 | Edit gets one place for its controls, without the trip bar; Import, Export, Backup and Settings get more character (owner) | S15 |

### 7.5 Instruction to the builder

Start with Phase 0's checks, then ask the owner before starting Phase 1. Write an ordered plan before any code. If something here looks wrong, say so instead of working around it.
Record measured numbers as measured.

## 8. Changelog

- 2026-12-26: first draft, from directions.md, the competitor study, the code on both branches and the camera test.
- 2026-12-26: hole hunt by four reviewers and a verifier; 18 findings folded in. Two had blocked the plan: a run could overwrite hand edits
  when an Auto step came last, and test 1a judged against pastes and Auto results. The hand-fix timing test moved to Phase 2, so levelling is
  now test 1c. One suggestion changed: `by_hand` in `runs.rs` stays as it is, and finish runs get their own check.
- 2026-12-26: Lensfun added for lens correction, with its licences read and its coverage checked by name.
- 2026-12-27: RedLnx added as the closest rival, with a rival check in Phase 0 and a second matching method in test 1a.
- 2026-12-27: lessons from the screens of RedLnx and RapidRAW: the gap (§1), check round in place (§3.1), nothing before the first photo (§3.7),
  history that names mask changes (§3.6), screen rules (§3.9), stricter exits for Phases 4 and 5, one new risk and question 9. No phase was added.
- 2026-12-27: owner's new one-line promise, hand editing first, "Which do you prefer?" in; branch noted as merged; screens moved to S15 part 1.
- 2026-12-27: "Which do you prefer?" has one name here and in S15, and question 10 records where the two disagree.
- 2026-12-27: "Finish the trip" parked by the owner and moved to finish-the-trip.md; Phases 1 to 3 now prove and build Auto and S15's calmer app.
  Auto replaces hand-set values with a warning. Older changelog lines describe the plan before this.
- 2026-12-27: Darkroom and VSCO Studio Pro added as rivals; one new risk.
