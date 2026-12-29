# rawflow v2: blueprint

> **For agents.** What rawflow v2 is, the rules that never bend, what is in scope, what is built, and which sheet to open.
> Each fact has one home. If a sheet covers it, this file only points there. Section numbers are fixed, because other files cite them.
> Read §0 and §2, then the one sheet you need. Dates and reasons: [blueprint-history.md](blueprint-history.md) (not needed for building).

## 0. Where to look

| You are about to change… | Read | State |
|---|---|---|
| An edit field, a migration, history | [S01](specs/S01-edit-model.md) | built |
| A pixel, a stage, the order of the pipeline | [S02](specs/S02-pipeline.md) | built |
| The live preview, GPU or CPU | [S03](specs/S03-preview.md) | built |
| Folders, scanning, ratings, filters, thumbnails | [S04](specs/S04-library.md) | built |
| Undo, copy and paste of edits, batches | [S05](specs/S05-workflow.md) | built |
| Presets, sharing, credit, the catalogue | [S06](specs/S06-presets.md) | built |
| Two-way sync | [S07](specs/S07-sync.md) | **not built** |
| Export | [S08](specs/S08-export.md) | built |
| Commands, jobs, errors, settings | [S09](specs/S09-app-shell.md) | built |
| What a view shows, the panel, keys | [S10](specs/S10-views.md) | built; the Mac app follows S14 where they differ |
| Where a test lives, speed gates | [S11](specs/S11-tests.md) | in use |
| Help texts, tips, upscale | [S12](specs/S12-guidance.md) | help built; upscale **not built** |
| Trips, card import, backup, restore | [S13](specs/S13-trips.md) | built |
| The Mac app, `rawflow serve`, frames | [S14](specs/S14-native-shell.md) | built |
| A calmer app: one Auto, one place for tools, new pages | [S15](specs/S15-first-trip.md) | built in the Mac app, except Auto straighten, Upright and the smart lasso; the look is not judged yet |

How the code works today, with its traps: `docs/agents/`, one file per area, listed in `CLAUDE.md`. The quality bar and the gates: `docs/ENGINEERING.md`.
Small open work: `docs/TODO.md`. Progress and owner tasks: [STATE.md](STATE.md).

## 1. What it is

A desktop photo editor for beginners to intermediates, on the Rust core and CLI of v1: filmstrip editing over a set of photos and full editing of one.
Shareable presets, backup and sync to the user's own storage, no account.

## 2. Rules that never bend, v1 rules replaced, non-goals

**Always:**
- **The core owns all logic**: core function, then CLI command, then one row in the command table of `crates/api` (S09 §3.1). No front end holds logic the core lacks.
- **Originals are never modified.** Deleting is plan → hash check → a person confirms → apply (`docs/SPEC.md` §3c).
- **Presets are data, never code.** Only presets, LUTs and models whose licence was read are bundled. No brand, game or film-stock names. No RapidRAW code.
- **AI only suggests**; the user confirms.
- **No rawflow account, ever.** Everything works offline; cloud is optional.
- GPL-3.0-or-later. macOS first, native SwiftUI. The Tauri app stays buildable and tested, and is not shipped.

**v1 rules that v2 replaces** (§ numbers are those of `docs/SPEC.md`):

| v1 rule | v2 |
|---|---|
| §2a "Not a gallery… never a browsing UI" | v2 has a Library view (folders, filmstrip, grid, ratings, filters). Still out: albums-as-social, sharing feeds, face search, timelines. |
| §2a feature test "only if it shortens card → done" | Replaced by: useful to a beginner-to-intermediate editor, and inside the tiers of §3.1. |
| §4 "advanced mode (curves…) out of scope" | Tone curve is must-have. Spot heal and red-eye are in v2 (owner, 2026-12-23), and so are masks and brush (owner, 2026-12-25). |
| §4 "GPU acceleration out" | **GPU preview** (`wgpu`; Metal on macOS). The CPU pipeline stays the reference for export, CLI, goldens and CI (§3.6). (Owner, 2026-12-07.) |
| §3 "one-way backup" | Two-way sync (§3.4). One-way backup stays as a mode. |
| §3 "Working copy" in a purgeable cache, one SQLite index per shoot | v2 edits photos **in place** in folders the user opens (referenced, never moved or copied by the editor) and keeps **one library database** in app data; v1 per-shoot indexes are migrated. Importing from a card copies to a folder the user chooses, not to a purgeable cache. (Owner, 2026-12-07.) |
| §3 "ARW only in practice" | Any RAW that `rawler` decodes, plus JPEG, PNG, TIFF. |
| §3 success bar (≥80 % no fix, ≤15 min) | Kept for the auto-look path only; not the measure of v2. |
| P5–P7 roadmap | Replaced by §5 here. Card restore stays CLI-only in v2. Trips (S13), and restoring a backup to this computer, are in the app (owner, 2026-12-12 and 2026-12-23). |
| §2 Architecture: Tauri 2 desktop app on the core (decisions log 2026-11-26 "Rust core + Tauri 2"), and this blueprint's Tauri-only app (2026-12-07) | On macOS the shipped app is native SwiftUI (`mac/`) over `rawflow serve`, which shares the Tauri command table through `crates/api` (S14). The Tauri app stays buildable and tested. (Owner, 2026-12-12.) |

**Not in v2:** mobile; shipping Windows or Linux builds; a hosted gallery (placeholder only); AI denoise; HEIC; colour management beyond sRGB;
plugins or scripting; tethering, HDR, panorama, stacking; video.

## 3. Design

### 3.1 Scope

**M = must ship. N = if there is time, in this order. L = later; the design must not block it.** This is scope, not status: for N items see S12 §2.4,
for gaps [feature-gaps.md](feature-gaps.md). Comparison with other apps: `research/v2-features.md`.

| Area | M | N | L |
|---|---|---|---|
| Geometry | crop + aspect presets, rotate 90, **flip H/V**, straighten | auto-level, perspective | — |
| Light | exposure, contrast, highlights, shadows, whites, blacks (have), **tone curve** (luma + RGB) | — | levels |
| Colour | WB temp/tint (have), **WB presets, grey-point picker**, saturation, vibrance, HSL (have) | 3-way colour grading, B&W mix | — |
| Detail | **sharpening, noise reduction** (luma, colour), clarity (have) | texture, dehaze | AI denoise |
| Effects | vignette, grain, fade, LUT (have) | glow | borders |
| Optics | Sony distortion, manual distortion (have) | Lensfun profiles | defringe |
| Retouch / local | **spot heal, red-eye** (owner, 2026-12-23), clone spots | gradients, brush, subject and sky masks (owner, 2026-12-25; the edit format holds them, S01 §3.2.1) | — |
| Viewing | zoom/pan/1:1, before/after (hold + split), **histogram, clipping warnings**, EXIF panel | — | soft proof |
| Editing workflow | **undo/redo + history**, reset per slider/all, **copy/paste edits with a picker**, apply to selected | named snapshots, match exposure/WB to a reference, match look | — |
| Library | open folder, filmstrip, grid, ratings 0–5, pick/reject, sort, filter, **JPEG/PNG/TIFF input** | colour labels | HEIC |
| Presets | 50+ built in, hover preview, strength, favourites, search, save own, **share by file / code / QR**, remix lineage and credit, "Community — coming soon" | recipe-card image | community gallery |
| Sync | two-way sync of edits, ratings, presets and originals; Google Drive, OneDrive Personal; any existing rclone remote | — | OneDrive Business (sync) |
| Upscale | enlarge with Standard or a downloaded local model, with model cards (§3.6b) | — | AI denoise, face restoration |
| Export | JPEG, quality, resize, naming, metadata/GPS strip, only-what-changed, **16-bit TIFF and 16-bit PNG** (§3.6a) | 8-bit TIFF/PNG/WebP, watermark, a choice of output sharpening (a mild fixed one is built), before/after image | — |
| Guidance | explained auto (have), essentials-first panel with "More", adaptive panel with reset, learning mode (§3.2a), shortcut map | histogram coaching, colour-blind aids | — |
| v1 workflow | import from card, cull suggestions, backup (RAWs, edits, exports), free-card stay available as app screens over the existing core; trips with one next step, past backups and restore to this computer (S13 §3.8–3.11; owner, 2026-12-23) | — | restore to a card in the app |

### 3.2 Layout

Fixed workspaces, no free docking: S10 §2.1, and S14 §2.13 for the Mac app. Tokens and accessibility: `design/HANDOVER.md`. **Each view needs a
wireframe and the owner's OK before it is built.**

### 3.2a Ease of use

The bar: as easy to start as Apple Photos, without hiding what an intermediate needs. A new user gets a good result in the first minute.

1. **Essentials first**; the rest is one click away behind "More", never removed. S10 §2.2.
2. **Adaptive panel**: a control the user keeps reaching for moves forward, only at start, never during a session. S10 §2.4.
3. **Learning mode**: explains, never blocks. S12 §2.1.
4. **Keep the standard names** (Exposure, not "Brightness"), with the plain explanation beside them.
5. **One obvious next step** on every screen, everything undoable, nothing to set up before the first edit.

### 3.3 Edit model (S01)

1. One versioned document per photo, keyed by the BLAKE3 of the original, never by path.
2. Ops are typed and independent. The core fixes their order, not the list; only `retouch` spots apply in list order.
3. A document carries the version it needs. Older ones are migrated, with a fixture test per version; a newer one is read-only, never cut short. Same for presets and codes.
4. A preset is a partial document plus credit. It never holds geometry, optics or `subject_lift`; it may hold its exposure target.
5. History entries are never changed. A new edit after undo drops the redo entries, and the oldest fall off at the limit.
6. Every field has a range, a default and a neutral value; neutral changes no pixel.
7. A photo's state is preset reference, strength, document, rating and flag.
8. The library maps content to known paths, so a moved file keeps its edits. A missing file is "offline", never "deleted".

### 3.4 Two-way sync (S07)

rawflow owns the merge rules; rclone only lists, copies and checks. No `bisync`. **Absence is never a delete**: only a tombstone deletes, and the other
device must confirm it. Order comes from counters, not clocks. The user picks Off, Backup only (one way) or Sync.
Which providers can take backups: `docs/agents/core-card-backup.md`.

### 3.5 Preset sharing (S06)

A file, a text code or a QR code. A code is data and is decoded strictly. The community tab says "coming soon"; the plan for it is `docs/SPEC.md` §3d.

### 3.6 Preview (S03) and pipeline (S02)

The GPU draws the preview; **the CPU pipeline is the reference** for export, CLI, goldens and CI. GPU output is never exported. S02 defines each op once,
as maths, and both must agree within its tolerance (S02 §3.11). Without a usable GPU the preview falls back to the CPU.

### 3.6a Bit depth

Float through every CPU stage, quantised once at the encoder: S02 §3.9. 16-bit TIFF and PNG: S08. Later: 10-bit formats, Display P3 and HDR, which need colour management.

### 3.6b Upscale

S12 §2.3. An export step that writes a new file. Models are downloaded only on request, each with a card; a way without a download always exists.

### 3.6c Speed

**Rule 0: measure first.** No optimisation lands without a before and after number in `docs/spikes.md`.

| Tier | Definition | Default |
|---|---|---|
| Exact | same output bytes, proved at 1 thread and at the default count | on |
| Invisible | at most 1 level in 255 per channel, on goldens and both sample sets, and a large measured gain | on; goldens re-blessed once |
| Visible but small | anything more | behind a "Faster processing" setting, off. Nothing needs it yet |

The numbered items (1–12), their targets and when they are checked: S11 §3.5. Kept: 5, 9, 10. Dropped after measuring: 7, 11. Not built: 8. Item 6 missed its target
([STATE.md](STATE.md), 2026-12-08). A preview may be coarser while a slider moves; at rest it must match the export.

**Already refused, do not propose again without a new measurement:** `synchronous=NORMAL` (a lost "exported" mark), mozjpeg (much slower), 4:2:0 by default,
tiles on the CPU (the GPU path makes them unnecessary), one lookup table for the whole chain in export (steps that read neighbouring pixels cannot be baked).

### 3.7 Alternatives rejected

| Rejected | Why |
|---|---|
| `rclone bisync` for sync | deletion resurrection, conflict copies, no per-field merge |
| Fork RapidRAW | AGPL; decided in v1 |
| Free dockable panels (Illustrator style) | owner meant Lightroom; fixed workspaces are simpler |
| Server-backed share codes | needs hosting and accounts; breaks "no account" |
| Build the UI before the spec sheets | owner: Phase 0 is spec sheets; core must not be reworked |

## 4. Where the code is

`CLAUDE.md`, "Architecture", and the file map in each `docs/agents/` note. New wireframes go in `design/wireframes/`, sheets in `docs/v2/specs/`.

## 5. Roadmap

| Phase | Scope | State on 2026-12-27 |
|---|---|---|
| 0–5 | Sheets, thin slice, core, editor, library and workflow, presets | Exited (`exited_phase: 5` in STATE.md) |
| N1 | Native Mac app over `rawflow serve` | Built, and level with the Tauri app since the tag `native-parity`. Not closed: [N1-skipped.md](N1-skipped.md) lists what is left |
| 6 Sync | Two-way sync with Drive and OneDrive Personal, modes, conflicts, trash | **Not built** |
| 7 Extras and packaging | Upscale (§3.6b), N items if there is time, a signed and notarised `.dmg` | In part: CI builds a `.dmg`; upscale is not built |

**Phase 6 is done when** the merge property tests and the kill and resume tests pass; two real machines edit the same photo offline and both edits survive; and no
test deletes anything without confirmation.

**Phase 7 is done when** a Mac that never ran rawflow opens the downloaded `.dmg` with no "unidentified developer" warning (`spctl --assess` and `stapler validate`
pass), installs it and completes the thin slice (§7). Every binary inside is signed, with the hardened runtime. The owner signs off.

Built outside the phases: trips, cloud accounts, masks, retouch, dehaze (S01, S02, S13).

## 6. How work is done

### 6.1 Roles

| Role | Does |
|---|---|
| Planning session (Opus) | Plans, writes briefs with machine checks, makes every design decision, reads verdicts |
| Worker (`delegate:worker`) | Builds one cluster in place. Haiku for a fixed pattern, Sonnet for judgment, Opus for UI and prose. Decides no type, rule or name: a gap is marked `OPEN` |
| `rawflow-reviewer` | Reads clusters that touch the core, files on disk, migrations, export, sync or anything that deletes. Skips mechanical ones whose checks pass |
| Owner | Approves wireframes, renders, presets and sheets, and every step that others can see |

### 6.1a Rules that were paid for

- **Look at it.** Views that passed every test were rejected on sight. A UI cluster is done when the release app was built and the owner has pictures of each changed view.
- **A runnable app first**, long gates in the background after it. One gate ran for ten hours while there was nothing to look at.
- **Workers and the reviewer never judge how something looks.** Only the owner does.
- One fix-up round for a worker, then the planner does it.
- Read only the sheets in play, by section.
- The Mac app uses SF Symbols, and glass only on the frame of the window, never on or around the photo (S14 §2.13).
- The Phase 6 sync work gets its review on Opus.
- **Closing a phase:** fold settled wording into the sheets, add defaults you chose and new owner tasks to [REVIEW-CHECKLIST.md](REVIEW-CHECKLIST.md) (Parts A and C),
  raise `exited_phase` in STATE.md, commit, do not push.

### 6.2 Writing a sheet

Purpose · Behaviour · Data and API contract · Failure modes (what the user sees, what is left) · Acceptance cases with ids (`S03-A7`) · Non-goals · Open questions.
About 250 lines. Draft → `rawflow-reviewer` → one fix-up → the owner accepts it. Its cases then get rows in S11 §3.3.

### 6.3 Building a cluster

A cluster is work that shares files or one pattern. At most 2–3 workers at once, on separate files; one owner for `Cargo.toml`, `Cargo.lock`, `package.json` and the
database schema. A brief lends `docs/ENGINEERING.md` and its one sheet, names exact paths, lists the gates as checks and protects the tests they rely on. Workers commit nothing.

## 7. Open, and owner only

**The sign-off rule of 2026-12-07 ("do not stop to ask") has lapsed.** Ask the owner.

**Only the owner:** signing and notarising, publishing, pushing CI, OAuth clients, the public name, the OK for each wireframe, preset batch and contact sheet, and any
delete, on the device that loses the file.

**Still unproved:**

| Claim | How to check | Needed for |
|---|---|---|
| `rclone check` verifies OneDrive by QuickXorHash | spike K4; fallback `check --download` | Phase 6 |
| The Google scope `drive.file` avoids the 100-user cap and the unverified screen | spike K5, with an account from outside | Phase 6 |
| A Microsoft app works for personal accounts without publisher verification | spike K5 | Phase 6 |
| Native preview: p95 ≤ 50 ms from slider to picture | measure on an idle Mac through the real app; K7 best was 60.9 ms on a loaded one | N1 exit |
| Shared-memory frames cost less than the pipe | same run | N1 exit |
| Apple notarises `Rawflow.app` with the `rawflow` binary inside | a test submission | Phase 7 |
| Lensfun's data licence fits | read it at the source | only if built |

**Open questions:** how much time v2 may take (decides the N items); the public name; whether originals sync by default (S07 proposes opt-in per folder).

**Thin slice**, the smallest proof that everything still works: open a folder → filmstrip → choose a photo → drag Exposure → export a JPEG.

## 8. Changing this file

Rules, scope and status only. A detail goes in its sheet, a lesson in `docs/agents/`, a dated decision in the [history](blueprint-history.md). Never renumber a section.
