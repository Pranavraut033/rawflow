# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

rawflow is an open-source (GPL-3.0-or-later) RAW photo editor in Rust. v1 (phases P0–P4, done) is a
CLI that takes a shoot from SD card to finished JPEGs: import → cull → back up → edit → export →
free the card. **v2 (partly built) turns it into a desktop photo editor** on the same core, with
filmstrip editing, shareable presets and two-way sync: a native SwiftUI app on macOS over `rawflow serve`
(Phase N1, S14), and the Tauri 2 app kept buildable for Linux (Windows fails to compile `crates/api` today; see
`docs/agents/tauri-app.md`).

Authority order when documents disagree:
1. `docs/v2/BLUEPRINT.md` and the spec sheets in `docs/v2/specs/` (v2 supersedes v1 where listed in blueprint §2).
2. `docs/SPEC.md` (v1; its decisions log still holds for anything v2 does not override).
3. `design/HANDOVER.md` for UI tokens and accessibility rules; the Stitch mockups show layout only.

`docs/ENGINEERING.md` is the quality bar every change must meet. Read it before writing code.

## Commands

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings   # the no-CLIP build must stay clean
cargo test                                                        # needs rclone on PATH (tests/backup.rs)
cargo test -p rawflow-core --test golden                          # one test file
cargo test -p rawflow-core geometry_rotate_straighten_crop        # one test by name
RAWFLOW_BLESS=1 cargo test -p rawflow-core --test golden          # regenerate goldens after an intended look change
cargo run -q -p rawflow-cli -- presets validate presets           # CI gate for bundled presets
python3 design/check_contrast.py                                  # theme contrast gate
cd mac && swift build -c release && swift test                    # native macOS app (S14)
mac/tools/gen.sh && git diff --exit-code mac/                     # Swift types match the core schema
cargo test -p rawflow-cli --features schema                       # schema drift (S14-A11)
cargo test -p rawflow-api --features serve,failpoints -- --test-threads=1   # serve failpoint cases
```

CI (`.github/workflows/ci.yml`) runs fmt, both clippy builds, `cargo test` and `presets validate`
on macOS. The toolchain is pinned in `rust-toolchain.toml`.

Phase-exit gates (`tools/phase-gates.sh`) run with `RAWFLOW_NO_SKIP=1` (any skip panics) and `cargo test --no-fail-fast`; that needs
`RAWFLOW_SAMPLES`, `RAWFLOW_SAMPLES_MAKERS`, `RAWFLOW_DATA_DIR` pointing at a dir whose
`models/` holds the subject model (S02-A20), and `RAWFLOW_AB=1` (S11-A9, two release builds, ~5 min). A test half
that a feature compiles out (GPU without `gpu`, subject model without `clip`) is absent, never a skip.

Tests that need real photos are gated on `RAWFLOW_SAMPLES=<dir>`; owner photos, `out/` and `*.onnx`
models are never committed, except the two small face models in `crates/core/models/` that `faces.rs`
embeds (see their `NOTICE.md`). `RAWFLOW_DATA_DIR` and `RAWFLOW_CACHE_DIR` redirect the index and the
working copy, which tests use to stay out of the real app data.

## Architecture

- `crates/core` (`rawflow_core`) holds all logic. `crates/cli` is a thin wrapper that prints JSON.
  **The app and the CLI never contain logic the core lacks**; every operation is a core function
  first, then a CLI command, then a command in `crates/api`, which both the Tauri app and `rawflow serve` use.
- **Native macOS shell** (Phase N1, `docs/v2/specs/S14-native-shell.md`; native first, see `docs/TODO.md`): `crates/api`
  holds the one command table that the Tauri app and `rawflow serve` both use, plus the serve transport
  (`api::serve`: JSON lines, shared-memory frame ring; `crates/cli/src/serve.rs` is only the front door);
  `mac/` is the SwiftUI app over serve, with types generated from the core's JSON Schema. Tauri stays buildable for Windows/Linux. Swift holds layout, drawing and input only.
- **Edit model** (v2 `edit.rs`, v1 `look.rs`; see `docs/agents/core-edit-model.md`): a photo's edit is an `EditDoc`, a versioned, ordered list of `Op`s
  plus a strength. The preset reference (`id@version`) is a field of the v2 document (v1 stores it beside the document), and
  `resolve(preset, edit)` flattens the two into render `Params`. RAW files are never modified. Serde uses `deny_unknown_fields` throughout, so
  adding a field is a schema change (see `docs/preset-schema.md`).
- **Pipeline** (`render.rs`, order documented at the top of the file): decode with `rawler` →
  scene-linear adjustments → sigmoid tone curve → sRGB encode → LUT → grain/vignette → lens
  distortion → geometry → JPEG. `develop()` is the pure pixel function that golden tests exercise.
- **Index** (`index.rs`): one SQLite database per shoot in app data; it is the edit store and holds
  cull state, hashes (BLAKE3), backup and export status. The cache copy of the RAWs is disposable.
- **Auto look** (`auto.rs`, `scene.rs`, `subject.rs`): EXIF rules plus optional CLIP scene tags
  (`clip` cargo feature, ONNX Runtime) pick a preset per photo and record a reason string.
- **Destructive commands are two-step**: `free-card --plan` then `--apply <id>` (hash-verified only, with a
  human confirmation each front end asks for itself), and `trips merge` prints a plan before `--apply`.
  Backup only copies. Never add a `--force` that skips verification (`docs/SPEC.md` §3c).
- `presets/` is data only: JSON plus optional `.cube` LUTs, each with licence and attribution.
  `presets/trademark-words.txt` blocks brand names in preset names.
- `spikes/` is a separate throwaway crate, not a workspace member.

## Knowledge map

Detail lives in `docs/agents/`, one file per area. Read the one you need; don't load them all.

| File | Area | Read when… |
|---|---|---|
| [`docs/agents/core-pipeline.md`](docs/agents/core-pipeline.md) | Render pipeline, preview (CPU/GPU), geometry, LUTs, export, goldens | Changing pixels, a stage, preview or export; a golden fails |
| [`docs/agents/core-edit-model.md`](docs/agents/core-edit-model.md) | v1/v2 edit documents, presets, sharing, migration | Adding an edit field or op, touching presets or `presets/` |
| [`docs/agents/core-library.md`](docs/agents/core-library.md) | v1 per-shoot index, v2 library, trips, cull | Storage, hashing, import, trips, cull suggestions, photo notes, Details, adaptive panel |
| [`docs/agents/core-card-backup.md`](docs/agents/core-card-backup.md) | Backup, free card, card restore, failpoints | Anything that copies to or deletes from a card or remote |
| [`docs/agents/core-auto.md`](docs/agents/core-auto.md) | Auto look, CLIP scenes, subject, face models, `clip` feature | Auto look, ONNX models, the no-default-features build |
| [`docs/agents/cli.md`](docs/agents/cli.md) | `crates/cli` | Adding or changing a CLI command |
| [`docs/agents/tauri-app.md`](docs/agents/tauri-app.md) | `crates/api` command table, `app/src-tauri`, `app/src` | Adding a command (any front end), a Tauri view, bindings, UI tests |
| [`docs/agents/testing.md`](docs/agents/testing.md) | Skips, env gates, failpoints, CI, target dir | Running or writing tests, phase-exit runs, build location |
| [`docs/agents/native-mac.md`](docs/agents/native-mac.md) | SwiftUI app (`mac/`), `rawflow serve`, `spikes/` | Native Mac work, the serve protocol, spikes |
| [`docs/TODO.md`](docs/TODO.md) | Leftovers, known flaky tests, native-first direction | Starting a session; picking up small work |

## Project rules

- Codegraph (0.9.9) misses Rust calls written as `module::function(...)`, in callers and impact alike. Before changing or
  removing a Rust function, also run `git grep -n 'name('`. The index is local: run `codegraph init` in a fresh clone.
- Conventional commits. SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` in every source file.
- Do not copy code from RapidRAW (AGPL-3.0). darktable (GPL-3.0) and MIT sources are fine with notices kept.
- Bundle only presets, LUTs and models whose licence was read at the primary source.
- UI work: show a wireframe and get the owner's OK before building a view. Visual results are judged
  by the owner, never by an agent.
- Record measured numbers as measured (`docs/spikes.md`, phase exit checks); do not trim them to fit a target.
- Publishing the repo, releases, OAuth clients and pushing CI are owner-only.

## Learning mode
<!-- learn-mode -->
The owner is learning Rust, Tauri and RAW image processing while building this. Before
starting or pitching a phase or cluster, read `.claude/learning.md` and name the 1–3
concepts it uses. Claude writes all the code (no `TODO(owner)` pieces). Remind the
owner to run `/learn-log` at the end of a phase or session.

<!-- last-sync-docs: 1b38588b4a4efc234e5d18f97c11fc57f765dbbd -->
