# rawflow — Spec (v1, blueprinted 2026-11-26)

> Working name (public name pending, see §5a #8). Status: spec only, nothing built.
> Hardened with `/blueprint`; to be built in a separate session (start with §8).

## 1. Problem

An amateur photographer shoots 200–300 RAW photos per outing (e.g. Sony A6100, `.ARW`).
Editing each by hand takes too long. Existing tools either cover the workflow but are
dense and slow to learn (darktable, RawTherapee/ART) or are paid/closed (Lightroom,
Imagen AI, Neurapix). Nothing open-source does "one click, but adapted per photo".

## 2. Goal (v1)

A simple, very intuitive desktop app that takes a shoot from SD card to finished
JPEGs and a free SD card:

**Import → Cull → Back up → Edit (one click, dynamic) → Export → Free SD card**

Target user: amateur photographers. The desktop app (P5) must install by double-click and never
need a terminal. The `rawflow` CLI ships first (P1–P4) for power users, scripts and agents.

## 2a. Positioning and moat (decided 2026-11-26)

**Not a gallery.** A gallery is where photos live and get browsed. rawflow is the step
before it: card in → empty card, verified backup, finished JPEGs → app gets out of the way.
Viewing and sharing belong to Google Photos/Drive; we export there.

- **Measured in minutes, not features.** The promise is the §3 success bar (≥80% of photos
  need no fix, ≤15 min hands-on per outing). The app shows it after each run
  ("300 photos, 11 min, card freed").
- **Review queue, not a grid.** rawflow proposes (keep/reject, look, reason); the user confirms.
- **Every call explained:** a reason per look, a sharpness/blink verdict per face.
- **Agent-driven:** CLI + JSON (§4a).
- **Never loses a photo:** §3c free-card rule.
- **Feature test:** a request goes in only if it shortens card → done. Never build albums,
  timelines, face search, sharing feeds or a browsing UI (see §4).

**Moat** (what stops a copy from winning). Code is not one: the CLI is built in days,
so anyone can clone the features. Treat features as the price of entry. What is hard to copy:

1. **The community preset library** (§3d). The only network effect: creators get credit
   and traffic, which brings more creators. Gets the most effort after the core works.
2. **The preset format as a standard.** Publish the preset JSON schema as its own
   documented, versioned spec (with `.cube` export) so other tools adopt it.
3. **Trust.** "Never lost a photo" is earned over months of real use; a clone starts at zero.
4. **Tuning from real shoots:** burst scoring, blink thresholds and golden tests improve
   with every outing; a copy gets the code, not the tuning.
5. **Incumbents' incentives:** Google wants you browsing in Photos, Adobe wants a
   subscription; an app that empties the card and leaves cuts against both.

## 3. Decided

| Area | Decision |
|---|---|
| Distribution | Public open-source code repo, **GPL-3.0** (owner decision 2026-11-26: improvements must stay open), community-ready (contrib guide, preset validation in CI). No hosted preset gallery website; community presets live in a Git repo (see §3d). |
| Licence consequences | Compatible: `rawler` (LGPL-2.1), LibRaw (LGPL/CDDL), MIT/Apache crates, rclone (MIT, separate binary). GPL-3.0 also allows reusing **darktable** code (GPL-3.0, e.g. sigmoid/AgX/colour maths) with notices kept. RapidRAW is AGPL-3.0: combining is legally possible but pulls in AGPL terms — still don't copy its code. GPL apps can't ship on the Mac App Store; distribute .dmg/Homebrew. Bundled presets keep their own licences (CC-BY/CC0/MIT; CC-BY-SA in `presets/cc-by-sa/`). |
| Videos on the card | **Photos only** for editing. On import the app reports "N videos found (X GB)" and offers to move them to the cloud remote or a local folder (copy → verify → may then be freed from the card like photos). Videos are never edited or shown in the grid. |
| RAW+JPEG pairs | ARW + camera JPG with the same basename = **one photo** (the ARW is edited). The camera JPG is backed up with it and freed with it; never shown separately. |
| Success bar | On the owner's reference 300-photo shoot: **≥80% of photos acceptable with no manual edit** and **≤15 min of hands-on time** from card insert to exported + backed up. Owner judges acceptability. |
| Platforms | macOS first; Linux + Windows later (stack chosen to allow it). |
| Strategy | **Option D** (2026-11-26): own GPL-3.0 app; reuse proven pieces (`rawler`, study RAWmakase/RapidRAW code) rather than fork RapidRAW (AGPL-3.0, complex pro editor). See §3b. |
| Architecture | **CLI first.** One Rust core library → `rawflow` CLI (headless, scriptable by agents, like Blender's background mode) → Tauri 2 desktop app (web UI) built on the same core later. The app never has logic the CLI lacks. See §4a. |
| RAW decode | Primary candidate **`rawler`** (pure Rust, from dnglab; LGPL-2.1 with some MIT/LGPL-2 files; used by RapidRAW so proven on real cameras; no C++ toolchain). Fallback: LibRaw via `rsraw` / `aftershootco/libraw-rs` (LGPL-2.1 / CDDL-1.0). Chosen by spike P0. |
| Processing | Own Rust pipeline (not darktable). Parallel via rayon. darktable-cli as optional HQ backend = later, not v1. |
| Editor scope | **A decent editor, not just a workflow.** v1 single-photo view exposes the full parametric set as sliders: exposure, WB temp/tint, contrast, highlights, shadows, whites, blacks, saturation, vibrance, HSL (8 hues), split tone, clarity, fade, grain, vignette, plus crop / rotate / straighten and preset + strength. Same fields as preset JSON v1. **Advanced mode** (masks/local adjustments, healing, curves editor) = future, but the edit model must not block it (edits stored as an ordered, versioned list). |
| Dynamic apply | Level 1: rules on EXIF (ISO, lens, focal length, camera, time). Level 2: CLIP scene detection (offline, ONNX Runtime, e.g. `open_clip_inference`) picks/adjusts preset per photo. UI shows "why this preset". Level 3 (learned image-adaptive 3D LUT, Zeng et al.) = out of v1. |
| Auto-normalize | Per-photo auto exposure + white balance before the look is applied. |
| Presets | Folder of files: JSON (parametric adjustments) + optional `.cube` 3D LUT. Grows by dropping files in. Carries attribution (author name, social links e.g. X/Instagram/website, licence SPDX id, source URL, derived-from). UI shows "by @handle" linking to creator. |
| Preset licensing | Only ship presets/LUTs whose licence verifiably permits redistribution; others = link-out only. |
| Trademark | No shipped preset named after a game/brand (e.g. "GTA 6"); descriptive names ("Neon Sunset"), description may reference the look. |
| Per-photo fixes | Quick fixes always one click away: rotate, straighten, crop, exposure nudge, skip/exclude. Full sliders behind "Edit" (see Editor scope). |
| Export | RAW → JPEG batch, defaults to "only what's left". |
| Culling | In v1. Keys P (keep) / X (reject) / arrows, on embedded JPEG preview (instant). Auto-suggest "likely blurry" (sharpness score) and subject checks (§3e); user confirms, never auto-delete. Tilt: manual straighten + "Auto level" button; automatic tilt suggestions after v1 (§5a #9). |
| Backup | Via bundled/installed `rclone` (MIT). Works with any existing rclone remote (incl. crypt remotes) + guided "Connect Google Drive". Layout: **one folder per shoot**, `<remote>/<YYYY-MM-DD shoot name>/<file>`, flat inside (owner 2026-11-26; avoids Sony counter-reset name clashes). Resumable. |
| Free SD card | Only step that deletes. Exact rule in §3c. One confirmation listing exactly what's removed. |
| Working copy | On import, RAWs are copied once from SD into a temp cache (e.g. `~/Library/Caches/rawflow/<shoot>/`); all culling/editing/export reads the cache, not the SD card (less wear, faster). Cache is disposable: macOS may purge it, so it can be re-filled from SD or the cloud remote. |
| Storage destination | Cloud backup is the default. A small secondary button offers "Keep a local copy instead" (user-chosen folder). Both may be enabled. |
| Rejects | When deleting rejects, ask once: "Back up rejected photos before deleting?" Yes → auto back up to a `rejects/` folder on the remote, verify, then delete. No → delete directly (after confirmation). |
| Export index | One SQLite DB per shoot, stored in app data (e.g. `~/Library/Application Support/rawflow/`), never in the cache (cache can be purged). Per photo: path, content hash, cull state, edit (preset + reason + tweaks), backup status + remote path + verified_at, last export time + output path. Also the edit store — RAWs never modified. |
| Status badges | Two slots per photo, icon + text: **cull** (Kept / Rejected / Suggested reject) and **pipeline** (Not backed up / Backing up / Backed up ✓ / Exported / Changed since export / Left). Header counts ("212/300 exported · 88 left · 4 changed") double as filters. |

## 3a. From research (see `research/`)

**Pipeline order** (`research/editing-presets.md` §1):
embedded JPEG (cull + CLIP) → decode to 16-bit/float linear camera RGB → demosaic (if the decoder
returns only the mosaic) → as-shot WB (+ optional grey-edge nudge) → camera→working colour matrix
→ percentile exposure gain (~0.18 mid-grey, clamp ±2 EV; any decoder auto-brightening OFF)
→ preset parametric adjustments (linear) → sigmoid tone curve → sRGB/Rec.709 encode
→ `.cube` LUT (tetrahedral), strength = `mix(in, LUT(in), s)` → grain/vignette/fixes → JPEG.
Snow/sunset/night failure modes corrected via CLIP tags.

**Presets:** ship ~14 generically named looks (e.g. "Neon Coast", "Warm Negative 400",
"Mono Hi-Con Street"); recipe numbers are starting points to tune, not sourced.
No game/film-stock trademarks in names.

**Redistributable sources (verified):** only t3mujinpack (MIT, João Almeida — contents of its
`haldcluts` dir still to audit) and Street Monochrome (CC-BY-4.0, Ivan Bogachev, IG @sfi0zy).
CC-BY-SA LUT packs (Pat David film sims via NatronGitHub/clut) = unconfirmed primary licence;
if used, keep in a separate `presets/cc-by-sa/` dir with its own licence (or optional download)
so the GPL-3.0 code licence and preset licences stay separate. Everything else = link-out only. No famous photographer found
with openly-licensed presets.

**Attribution schema:** authors[] {name, links (null if unverified)}, licence SPDX, source URL +
commit, retrieved date, derived_from chain, trademark note, `verified` flag enforced in CI.

**UI** (`research/ui-ux.md`): two badge slots per photo (cull state + pipeline state), icon+text
never colour-only, counts double as filters; neutral grey surround (#2b2b2b–#333); hover preset
preview on current photo; Strength slider that always works; "why" chip on auto-picked preset
(no precedent — novel); batch actions one-shot with count + undo, never sticky (Auto Sync
lesson); AI reject suggestions need reason + confirm; progress shows counts/failures/cancel;
always state where files are. Target ~26 clicks for a 300-photo shoot.

**Verification for Free SD:** prefer hash check (`rclone check`; Drive stores MD5) over size;
`cryptcheck` for crypt remotes.

## 3b. Prior art and why we still build (decided 2026-11-26)

- **RapidRAW** (CyberTimon, AGPL-3.0, Rust/React/Tauri, `rawler` decoder, active — changelog
  2026-11-22) already has: presets with hover preview + intensity, batch apply/export, `.cube`
  LUTs, culling view with pick/reject + blur/duplicate detection, auto-adjust, CLIP auto-tags,
  community presets panel, headless `rapidraw export` that skips unchanged photos.
  It lacks: SD → cloud backup → verify → free card lifecycle; per-photo automatic *preset
  choice* with a "why"; export-status badges/counts in the UI; ask-before-deleting rejects;
  creator attribution; a deliberately simple UI (it ships masks, liquify, heal, HDR, pano,
  focus stacking, tethering, AI generative).
- **RAWmakase** (pch, reportedly MIT — verify LICENSE file) — Rust cross-platform RAW developer.
- **Our differentiators:** simplicity for amateurs · dynamic one-click looks with reasons ·
  shoot lifecycle (card → cloud → free card) with status tracking · CLI-first/agent-automatable ·
  attribution-first presets · GPL-3.0 (stays open).
- Reading AGPL code for ideas is fine; **don't copy RapidRAW code** (would pull AGPL terms in).
  Copying from MIT/GPL-3.0 sources (RAWmakase if MIT, darktable) is fine with notices kept.

## 3c. Free-card rule (decided 2026-11-26)

A file on the card may be deleted only when **all** hold:
1. The index has its BLAKE3 hash from import, and the cache/remote copy maps to that photo.
2. **Remote verification by hash succeeded**: `rclone check` with a common hash (e.g. Drive MD5),
   or `rclone cryptcheck` for crypt remotes. **Size-only is never enough. If the remote can't
   provide a hash, free-card refuses** for that remote (the user can add a local copy instead,
   which is verified by re-hashing).
3. It is listed in a fresh plan from `free-card --plan`, and nothing changed since (else exit 4).
4. **A human confirms**: the CLI asks interactively; non-interactive runs (agents/scripts) refuse
   unless the user has explicitly turned on an opt-in setting themselves. The app shows one
   confirmation listing counts and sizes.
5. If the cloud would become the **only copy** (no local copy enabled), the app/CLI warns once
   per remote before the first free-card and suggests enabling "Keep a local copy".

Rejects follow the same rule when the user chose "back up before deleting"; if they chose not
to, rejects are deleted after the confirmation without a backup.

**Restore to card** (added 2026-11-27, from a real need: lending the camera means formatting the
card, then wanting it back as it was). Before a free-card, the backup also stores a layout
manifest (`size<TAB>original path`) and every file that isn't a photo or video
(XMP sidecars, `AVF_INFO/*`, `PRIVATE/M4ROOT/*.XML`, `PRIVATE/AVCHD/BDMV/*`). Without these the camera
cannot play clips. `rawflow card restore` puts every file back at its original path, checks sizes
against the manifest, then tells the user to run *Recover Image DB* on the camera. A flattened
photo backup alone cannot rebuild the card. Prototype: `scripts/restore-card.sh`.

**Restore to this computer** (owner, 2026-12-23): the app and the CLI list past backups, check them again and copy one
back to a folder, with its edits and exports (`docs/v2/specs/S13-trips.md` §3.10–3.11). It only reads the backup.

## 3d. Community preset library (growth engine)

Goal: a fast-growing library of community presets without every addition needing a code
release or a developer.

- **Separate repo** `<name>-presets` (data only). The app fetches its index (name, tags,
  thumbnail, hash, attribution) and downloads presets on demand into a "Community" tab.
  New presets reach users without an app release. Bundled starter set stays in the main repo.
- **Presets are data, never code**: JSON + optional `.cube`, size-capped, parsed strictly.
  This keeps community contributions safe to install.
- **Low-friction contributing**: in the app/CLI, "Share preset" (`rawflow presets pack`)
  writes a ready-to-submit folder with attribution prefilled (name, social links, licence).
  Submit by GitHub PR, or by a GitHub Issue form for non-developers that a bot turns into a PR.
- **Automatic review in CI**: schema validation (`rawflow presets validate`), licence must be
  CC0-1.0 / CC-BY-4.0 / CC-BY-SA-4.0 (author's own work), trademark word list (GTA, Vice City,
  film-stock and brand names) blocks names, size limits, and CI renders before/after
  thumbnails on a fixed sample set of openly licensed RAWs so reviewers judge visually.
  A maintainer approves the merge.
- **Credit drives contributions**: every preset card shows "by @handle" + links; contributor
  list in README.
- **Personal import (local only, not redistributed)**: import your own `.cube` LUTs and
  (later) Lightroom `.xmp` presets mapped onto the v1 parameter set. This grows each user's
  library immediately without licence risk; sharing them publicly still goes through the
  licence check.
- **Discovery**: tags (scene, mood, film-like, B&W), "trending" = download/star counts from
  the repo index (no accounts, no server in v1).

## 3e. Subject sharpness and blink detection (decided 2026-11-26)

Suggestions only; the user confirms, as with all culling (§3).

- **Detect subjects offline** with ONNX Runtime, which CLIP already uses:
  - **People:** a face detector plus eye landmarks. Candidates are OpenCV Zoo YuNet (MIT) and MediaPipe Face Landmarker (Apache-2.0).
  - **Animals:** a general object detector covering COCO animal classes. Candidates are YOLOX or RT-DETR (Apache-2.0).
  - **Not allowed:** InsightFace/SCRFD weights (non-commercial) and Ultralytics YOLO (AGPL). Every model needs a licence check against GPL-3.0 before bundling.
- **Measure sharpness where it matters:**
  - Score the eye regions on people, or the head region on animals. Animal *eye* detection comes after v1.
  - Use crops from a full or `half_size` decode, not the embedded preview, which is too small for eyes.
  - The metric is high-frequency energy normalised by local contrast.
- **Judge within the burst.** Group near-identical consecutive frames by capture time and visual similarity. Mark each burst's sharpest frame "best of burst". Mark the others "softer than best by X" instead of applying one fixed threshold.
- **Several people:**
  - Ignore faces smaller than a size threshold (start at about 1.5–2% of the frame; tune in P4).
  - The photo is "sharp" when its **main subjects** (largest and most central faces) are sharp.
  - List any counted face that is soft or has closed eyes, e.g. "1 of 5 faces soft".
  - The cull view shows a per-face badge on hover: ✓ sharp / ⚠ soft / eyes closed.
- **Blinks:** flag closed eyes from the same landmarks (eye aspect ratio) as a separate "eyes closed" suggestion.
- **No person or animal:** use the whole-image blur score. Also score the camera's focus-point area when the ARW records it; the A6100 records it as the Sony maker-note tag `FocusLocation` (verified, `docs/spikes.md` S7).
- **Known limits:** intentional shallow depth of field and motion blur will cause some false "soft" flags. Comparing within the burst and always confirming keep this harmless.

## 4. Out of scope (v1)

Hosted preset gallery/marketplace · learned adaptive LUTs · "learn my style" ·
darktable backend · advanced mode (local adjustments/masks/healing/curves — future) ·
mobile · GPU acceleration (CPU + rayon first) · scripting language inside the CLI
(agents drive it via commands + JSON; no embedded Python/Lua).
Never (any version): gallery features — albums, timelines, face search, sharing feeds,
browsing UI (§2a).

## 4a. Architecture and CLI (proposal for the build session)

```
crates/core      library: decode, pipeline, presets, rules/CLIP, index (SQLite), backup (rclone), plans
crates/cli       `rawflow` binary — thin wrapper over core, JSON output
app/             Tauri 2 app (later phase) — calls core directly, same operations as CLI
presets/         bundled starter presets (CC0/CC-BY/MIT data);  presets/cc-by-sa/ kept separate with own LICENSE
docs/            SPEC.md, spikes.md, cli.md, preset-schema.md
```

**CLI principles (Blender-headless style, agent-friendly):**
- Every app operation exists as a CLI command; the UI adds nothing the CLI can't do.
- `--json` on every command → stable, versioned JSON on stdout; human text otherwise. Logs on stderr.
- Documented exit codes (0 ok, 1 error, 2 bad usage, 3 partial failure, 4 refused-unsafe).
- Idempotent and resumable: re-running import/export/backup does only what's left.
- **Destructive commands are two-step**: `--plan` writes a plan (exact files, sizes, hashes) and
  prints a plan id; `--apply <plan-id>` executes only that plan and refuses (exit 4) if anything
  changed since. No `--force` that skips verification. `--apply` also needs human confirmation
  (§3c); agents can prepare plans but not delete unattended by default.

**Command sketch** (names are proposals):
| Command | Does |
|---|---|
| `rawflow import <card-or-folder> [--shoot name]` | copy to cache, hash (BLAKE3), create index |
| `rawflow status [shoot] [--json]` | counts + per-photo state |
| `rawflow cull suggest` / `cull set <ids> keep\|reject` | blur suggestions; set flags |
| `rawflow look auto` / `look set <ids> <preset> [--strength s]` | dynamic pick (rules + CLIP) with reasons / manual |
| `rawflow edit set <id> key=value…` / `edit reset <id>` | slider edits |
| `rawflow render <id> --out x.jpg [--size 1600]` | single preview, lets agents inspect results |
| `rawflow export [--only-left] --out <dir>` | batch JPEG |
| `rawflow backup --remote <rclone-remote:path> [--rejects]` | upload + verify |
| `rawflow free-card --plan` / `--apply <id>` | delete from card only what's verified |
| `rawflow presets list\|show\|validate <path>` | preset tooling (also used in CI) |

## 5. Roadmap

Each phase ends with a checkable exit criterion. Measured numbers must be recorded in
`docs/spikes.md` or the phase notes as measured, not trimmed to fit.

| Phase | Scope | Exit criterion |
|---|---|---|
| **P0 Spikes** | Decode 5 real A6100 ARWs with `rawler` and with one LibRaw crate: does it return demosaiced linear RGB or only the Bayer mosaic + metadata (if mosaic-only, P1 must include demosaic + colour matrix — record it); highlight handling; half-size path; embedded-JPEG extraction + resolution; full decode time; colour sanity. Run `rclone cryptcheck` against the owner's `hetzner-crypt:` (does the underlying remote provide a hash?). CLIP (ONNX) on 300 previews: latency, bundle/model size, model licence. `rclone cryptcheck` time on 300 files. | `docs/spikes.md` with numbers; decoder chosen; CLIP model + licence chosen. |
| **P1 Thin slice (CLI)** | `import` → cache + index; auto-normalize; one preset; `export --only-left`; `status`. | On a real 300-ARW shoot on the owner's Mac: all exported, time recorded; re-run exports 0; after `edit set` on one photo, status shows 1 "changed", re-export does 1. |
| **P2 Look engine + editor model** | Full parametric set, LUT + strength, ~14 presets, preset JSON schema + `presets validate`, attribution, golden-image tests. | Golden tests pass; CI rejects a preset with `verified:false` or missing licence. |
| **P3 Dynamic apply** | EXIF rules + CLIP tags, per-photo reason string, snow/sunset/night handling. | Reason emitted for every photo; owner reviews a reference shoot and records % accepted without manual fix (target to be set by owner). |
| **P4 Cull + backup + free card (CLI)** | blur suggestions, flags; subject sharpness + blink detection + burst grouping (§3e); rclone backup to any existing remote; video count + optional move of videos; RAW+JPG pairing; verify (hash or `cryptcheck`); `free-card --plan/--apply`; rejects backup prompt as a flag. | Tests against rclone `local` and a crypt remote: free-card never deletes an unverified file; plan refuses after a change; interrupted backup resumes. |
| **P5 Desktop app** | Tauri UI per `research/ui-ux.md` screens on top of core; guided "Connect Google Drive" (needs owner's Google OAuth client). | Owner runs full flow on a real shoot; click count recorded (target ≈ 30). |
| **P6 Community + packaging** | CONTRIBUTING, `<name>-presets` repo with Issue form + bot + CI (validate, licence, trademark list, render thumbnails), Community tab fetching the index, `presets pack`, `.cube` import, macOS .dmg, README, licence files incl. `presets/cc-by-sa/`. | Fresh Mac installs by double-click and completes P1 flow; a test preset submitted via the Issue form appears in the app's Community tab without an app release. |
| **P7 Trip snapshots (after v1)** | A trip = a named shoot (name, dates, place from GPS or typed) plus the §3c layout manifest. `trip list`, `trip restore <trip> <card>` (reuses `card restore`), and `trip recap <trip>` before a return visit: looks kept, camera settings that worked (ISO/shutter/lens from EXIF), top picks. Stored as files in the shoot folder on the remote; no albums or browsing (§2a). **GPS backfill:** `trip locate <trip> "<city>"` sets one place per trip (optionally one per day for multi-city trips). Source order: a photo in the trip that already has GPS (phone sync) → a typed city looked up in a bundled offline city list (no network). Written to XMP sidecars and exported JPEGs only, tagged approximate; **never edits the ARW**, so originals stay byte-identical and backup hashes stay valid. City-level coordinates only, and export can strip GPS. | A past trip restores to a formatted card and plays on the camera after Recover Image DB; after `trip locate`, exported JPEGs carry the city GPS and the ARWs' hashes are unchanged; `trip recap` on a shoot lists its kept looks, settings and top 10 picks. |

## 5a. Open questions

Defaults below are decided unless the owner overrides them; items marked **Owner** need the owner.

| # | Question | Resolution | Owner |
|---|---|---|---|
| 1 | Cache lifecycle | Default: keep a shoot's cache until it is exported **and** backup-verified, then auto-clear after 7 days or on `rawflow cache clear`; size cap 50 GB (configurable), evict completed shoots first. If purged mid-edit: refill from the card if inserted, else from the remote. Edits live in the index, so nothing is lost. | Builder |
| 2 | Recognising photos across card → cache → remote | BLAKE3 content hash recorded at import; quick filename+size check first, hash on mismatch. | Builder |
| 3 | Back up exported JPEGs? | Amended 2026-12-23: a part of the backup with its own destination, asked each time (`--exports`, S13 §3.9). Default export folder `~/Pictures/<name>/<shoot>/`, JPEG q90, sRGB, EXIF kept, GPS kept (toggle to strip). | Builder |
| 4 | Google Drive sign-in | Owner creates a Google Cloud project + OAuth "desktop" client with only the `drive.file` scope (non-sensitive, so no 100-user cap per Google's unverified-apps page; users see an "unverified app" screen until brand verification). Client ID ships in the app (desktop client IDs are public by design). Needed by P5 only; P4 uses existing rclone remotes. | **Owner** |
| 5 | rclone | CLI: use `rclone` on PATH, else the bundled copy. App: bundle rclone as a Tauri sidecar. | Builder |
| 6 | CLIP model download | Opt-in: first time "Auto look" needs scene detection, show the size and ask; without it, rules-only (level 1) still works. Pick a checkpoint whose model card licence is MIT (some LAION/DataComp ViT-B-32 cards are tagged MIT — verify the chosen one). | Builder (P0) |
| 7 | macOS signing/notarisation ($99/yr) | Decide before public launch (P6). Until then, README explains right-click → Open. | **Owner** |
| 8 | Public name | "RawFlow" is taken (Android RAW editor). Candidates with no product found in quick searches (2026-11-26) and free on crates.io: **RawPilot**, **Shootkeep**, **Rawdeck**, **Batchroom**. Full check (GitHub orgs, app stores, domains, trademark search) before P6. Get found via README/store keywords ("free Lightroom alternative", "batch RAW editor"), never by using another product's name in ours (trademark). | **Owner** |
| 9 | Tilt detection | No precedent found; v1 ships blur suggestions + manual straighten with an "Auto level" button. Automatic tilt *suggestions* = after v1. | Builder |

## 6. Feasibility risks / first spikes

| Risk | Mitigation | Phase |
|---|---|---|
| Decoder quality/speed on A6100 ARWs (`rawler` young-ish; LibRaw crates 0.1.x) | P0 spike compares both; fallback own thin LibRaw FFI | P0 |
| Embedded preview too small for 100% focus check | P0 measures; fallback `half_size` decode for zoom only | P0 |
| Own pipeline looks worse than expected | Success bar measured in P3 on owner's shoot; darktable maths can be ported (GPL-3.0) | P2–P3 |
| CLIP bundle size / latency | P0 measures; opt-in download; rules-only fallback | P0 |
| `cryptcheck` slow over 300 files | P0 measures; run in background, verify per file as uploads finish | P0/P4 |
| Data loss on free-card | Two-step plan/apply, verified-only, tests in P4 exit criterion | P4 |
| Community preset abuse (trademarks, stolen LUTs, huge files) | CI licence/trademark/size checks + maintainer approval | P6 |

## 7. Research inputs

- `research/ui-ux.md` — UI/UX study (done)
- `research/editing-presets.md` — pipeline, auto-normalize, LibRaw settings, LUT handling, preset JSON v1, initial presets, redistributable sources, attribution schema (done)

Unverified items carried from research: A6100 embedded-preview resolution (enough for 100%
focus check?); whether rsraw/libraw-rs expose `user_mul`, `gamm`, `highlight`, `half_size`;
Drive MD5 availability under `drive.file`; RawTherapee film-sim pack primary licence;
blur/tilt detector accuracy.

Key prior sources:
- darktable-cli manual — https://docs.darktable.org/usermanual/5.6/en/special-topics/program-invocation/darktable-cli/
- RawTherapee dynamic profiles — https://rawpedia.rawtherapee.com/Dynamic_processing_profiles
- Image-adaptive 3D LUT paper — https://www.arxiv.org/pdf/2009.14468
- rawpy (LibRaw licensing, wheels) — https://pypi.org/project/rawpy
- rsraw — https://docs.rs/crate/rsraw/latest
- open_clip_inference — https://docs.rs/crate/open_clip_inference/0.4.0

## 8. Handoff notes for the build session

Sections 1–7 are decided (defaults in §5a included unless marked Owner). This section holds what
the doc alone doesn't make obvious.

**Project rules.** The repo is new: no `CLAUDE.md`, no conventions yet. Proposals for the owner:
Rust workspace (`crates/core`, `crates/cli`, later `app/`), conventional commits, `cargo fmt` +
`clippy -D warnings` in CI, GPL-3.0 `LICENSE` at root, SPDX headers in source files.

**Verified vs assumed** (as of 2026-11-26)

| Item | Status | How verified / how to verify | Blocks |
|---|---|---|---|
| `rawler` is LGPL-2.1 (some files MIT/LGPL-2), used by RapidRAW | Verified | crates.io manifest, Debian copyright, RapidRAW README | — |
| `rawler` decodes A6100 ARW well and fast enough, and whether it outputs demosaiced RGB or mosaic only | Assumed / Unknown | P0 spike on 5 real files | P1 (mosaic-only adds demosaic work to P1) |
| LibRaw crates (`rsraw`, `libraw-rs`) expose needed params (`user_mul`, `half_size`, `highlight`, `no_auto_bright`) | Unknown | P0 spike / read crate source | P0 (fallback only) |
| A6100 embedded JPEG big enough for 100% focus check | Unknown | P0: read preview size from real ARWs | P4/P5 cull zoom |
| CLIP via ONNX Runtime in Rust (`open_clip_inference`) works offline; chosen checkpoint is MIT | Assumed | P0: run on 300 previews, read model card licence | P3 |
| `drive.file` is non-sensitive → no 100-user cap | Assumed (Google page says cap applies to sensitive/restricted scopes) | Check Google's scope list when creating the OAuth client | P5 |
| Drive stores MD5 so `rclone check` can hash-verify | Verified (rclone forum) | — | — |
| Crypt remotes can be hash-verified with `rclone cryptcheck` on the owner's `hetzner-crypt:` (needs a hash on the underlying remote) | Assumed | P0: run it on a few files | P4 |
| "Trending" from download/star counts without a server | Assumed | P6: check what the presets-repo index can expose (GitHub stars/download counts) | P6 (drop if not feasible) |
| GitHub Issue form can carry a `.cube` attachment for non-developer submissions | Unknown | P6: try it; fallback = link to a file host or PR only | P6 |
| Time budget (appetite) for v1 | **Missing** | Owner to state; v1 spans editor, CLIP, culling, backup, Drive OAuth and community repo | Planning |
| Face/eye/animal detector licences (YuNet MIT, MediaPipe Apache-2.0, YOLOX/RT-DETR Apache-2.0) | Assumed (from memory) | Read each model's LICENSE and weights card before bundling | P4 |
| A6100 ARW records the AF focus location in maker notes | Verified 2026-11-26 | Sony tag `FocusLocation` (0x2027) present in all 259 sample ARWs (exiftool; see `docs/spikes.md` S7) | — |
| RAWmakase is MIT | Assumed (third-party blog) | Read its LICENSE file before copying anything | only if reused |
| t3mujinpack MIT, Street Monochrome CC-BY-4.0 | Verified (research) | t3mujinpack `haldcluts/` contents still to audit | P2 bundling |
| Pat David / RawTherapee film-sim pack licence | Unknown | Primary source or authors; else link-out | P2 bundling |
| Offline city list for GPS backfill (e.g. GeoNames `cities15000`, believed CC-BY 4.0) | Assumed | Read the GeoNames licence page; credit it in the app's About screen | P7 |
| Public name candidates free | Partially (quick web search + crates.io 404) | Full check before P6 | P6 |

**Decisions log**

| Date | Decision | Why |
|---|---|---|
| 2026-11-26 | Rust core + Tauri 2, not Python | Amateurs need a double-click installer; Python bundling is heavy |
| 2026-11-26 | Option D: own app, reuse `rawler`, don't fork RapidRAW | Differentiators are simplicity + lifecycle + dynamic looks; RapidRAW is AGPL and a complex pro editor |
| 2026-11-26 | CLI first; app is a layer over the same core | Agents/scripts can automate it (Blender-headless model); thin slice ships early |
| 2026-11-26 | Decent editor in v1 (full basic sliders), advanced mode later | Owner wants an editor, not only a workflow; edit model must allow masks later |
| 2026-11-26 | Dynamic apply = EXIF rules + CLIP; learned LUTs later | Feasible offline now; learned approach needs data/licences |
| 2026-11-26 | Auto-normalize before the look | Same preset behaves consistently across 300 photos |
| 2026-11-26 | Culling in v1; AI only suggests, never deletes | Owner deletes bad shots; research shows AI false positives |
| 2026-11-26 | Face/eye and animal sharpness, blinks, judged within the burst; main subjects decide, any soft or closed-eye face is listed; no subject → global blur + focus point | Owner wants to know if a take is sharp; a single fixed threshold misfires |
| 2026-11-26 | Position as card → done pipeline, not a gallery; moat is community presets, open format, trust and tuning, not code | Features are cloned in days; only the community and trust compound (§2a) |
| 2026-11-26 | Temp cache copy on import; index in app data | Less SD wear; cache can be purged, index must survive |
| 2026-11-26 | Cloud backup default, local copy as secondary option | Owner preference |
| 2026-11-26 | Ask before deleting rejects; "yes" backs them up first | Owner preference; avoids regret |
| 2026-11-26 | Free-card only for verified files, two-step plan/apply | Deleting from the card is irreversible |
| 2026-11-26 | GPL-3.0 | Owner: improvements must stay open |
| 2026-11-26 | Photos only; report videos and offer to move them | Owner preference |
| 2026-11-26 | ARW+JPG = one photo | Avoid duplicates in the grid |
| 2026-11-26 | Community presets in a separate data repo with CI review | Fast growth without app releases; safe (data only) |
| 2026-11-26 | No brand/game names in preset names | Trademark |
| 2026-11-26 | Success bar: ≥80% no fix, ≤15 min hands-on per 300-photo shoot | Owner choice |
| 2026-11-26 | Free-card: hash-verified only, else refuse; human confirms; warn once if cloud is the only copy | Card deletion is irreversible |
| 2026-11-26 | Remote layout: one folder per shoot | Sony file counter resets cause name clashes in a flat folder |

**Human gates (irreversible / outward-facing)**
- `free-card --apply <plan>` and deleting rejects: a human confirms (interactive prompt or app dialog); non-interactive runs refuse unless the user set the opt-in themselves (§3c).
- Publishing the repo, the presets repo, releases, and the Google OAuth client: owner only.
- Merging community presets: maintainer approval after CI.

**Instruction to the builder.** Read this whole doc and both `research/` files. Before writing
code, write a concrete ordered build plan for P0 → P1 and get the owner's OK. Use real A6100 ARWs
from the owner for P0/P1 (ask for a folder of 5–300 files; never read from the SD card
destructively). Record measured numbers as measured. If anything decided here looks wrong, say so
instead of working around it. Don't copy RapidRAW code.

## 9. Changelog

- 2026-11-26 — v0 spec drafted from brainstorm; research studies added (`research/ui-ux.md`, `research/editing-presets.md`).
- 2026-11-26 — Cache working copy, cloud-default storage, ask-before-deleting rejects.
- 2026-11-26 — Blueprint pass: prior art (RapidRAW/RAWmakase) → option D; CLI-first architecture (§4a); decent editor scope; roadmap with exit criteria (§5); open questions resolved with defaults (§5a); risks table (§6); GPL-3.0; videos/pairs handling; success bar; community preset library (§3d); handoff notes (§8).
- 2026-11-26 — Readiness pass: fixed stale rows (tilt, badges, decoder-neutral pipeline, presets label, §2 CLI note); free-card rule (§3c); per-shoot remote layout; P0 now checks rawler output type and cryptcheck; added Assumed rows (trending, Issue-form attachments) and missing appetite.
- 2026-11-26 — Added §3e subject sharpness (faces/eyes, animals), blink detection, burst-relative scoring; P4 scope updated.
- 2026-11-26 — Added §2a positioning (not a gallery) and moat; no-gallery line in §4; decisions-log row.
- 2026-11-27 — §3c: restore-to-card (layout manifest + non-photo files backed up; `card restore`).
- 2026-11-27 — Roadmap: P7 trip snapshots (named shoot + layout manifest, restore to card, recap for a return visit).
- 2026-11-27 — P7: GPS backfill per trip (sidecar + export only, never the ARW); GeoNames licence added as Assumed.
