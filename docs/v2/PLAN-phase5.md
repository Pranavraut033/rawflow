# rawflow v2 — Phase 5 plan (Presets and sharing; Opus planner, lean run, 2026-12-09)

Scope: BLUEPRINT §5 row 5 and S11 §3.3 Phase 5 rows. `cases_dry_run_phase5` listed **84 unhomed** at start (S06 78,
S03-A25, A44, S09-A28, A37, S10-A13, A14). Exit criteria: `presets validate` passes; 58 presets each owner-approved
(owner task, Part C); a preset shared by code imports identically elsewhere (in-process test, entry 118; two-Mac check is
an owner task). `/Volumes/ExtSSD` was not mounted at the start of the run: builds share the repo's own `target/`
(internal disk, ~12 GB free) and `TMPDIR` is the session scratchpad; sample-gated tests skip until the disk is back, and
the exit gate (`tools/phase-gates.sh 5`, `RAWFLOW_NO_SKIP=1`) cannot run without it.

## What already exists

`presets.rs` (v1 loader, `list`, `find`, `fingerprints` = BLAKE3 of file bytes, `check_lut`), `look.rs` v1 `Preset`,
`render::Look { preset: v1::Preset, lut }`, `edit::look_for` (built-ins cached in a `OnceLock`, exact version match),
`edit::resolve`/`resolve_ops`, `validate_preset_ops`/`_normalize`, `preview::Engine::hover`/`hover_doc` (Phase 1 subset),
settings `favourite_presets`, `hidden_presets`, `author_name`, `Library::device_id`, the Edit presets panel (list, search,
strength; Save / Share / Import buttons inert). Not built: schema 2, user presets, install/update/delete, share, QR,
credit, the Presets view, the CLI's `list/export/import`.

## Hard calls (logged in STATE "Decided by default" 107 on)

- **107 Presets view waits for the owner's OK** on `design/wireframes/v2-presets.html` (view + Save / Share / Import
  dialogs). Core, CLI and commands are built regardless; only U1 waits.
- **108 A photo's preset is found by id alone** (S06-A9): `look_for` drops the version match, and the built-in cache goes
  and comes back as a process cache that `presets::invalidate()` clears, called by install/update/delete, so they show at once (re-reading every file per render cost ~380 ms).
- **109 Content fingerprint** (S06 §2.6) replaces the file-bytes hash. Photos exported before Phase 5 show "changed" once
  (the rewrite of the 19 files would change the old hash anyway). A test writes a library with the current API and an old-style edit hash and checks it still opens and reads (the on-disk schema is unchanged apart from entry 110's additive tables).
- **110 `preset_revs` and `tombstones` (S07 §3.4) are added as `CREATE TABLE IF NOT EXISTS`**; `schema_version` stays 1
  (additive; an older build ignores them). Added by the orchestrator before P2.
- **111 `install`, `update`, `delete`, `list`, `finish_deletes` take `&Library`** (they write `preset_revs`/`tombstones`;
  the user folder is S06's `<data_dir>/presets`, `shoot::data_dir()`). S06 §3.5 names are kept; the extra first argument is the only change.
- **112 `render::Look` carries the schema-2 `preset::Preset`**; the v1 `look::Preset` stays only as the migration input
  and for the v1 byte-hash tests. `edit::resolve` reads `look.ops` through `resolve_ops`.
- **113 Goldens of the 39 new presets are blessed from the recipes as written**; the owner's contact-sheet approval is a
  Part C task, and a recipe the owner changes is re-blessed then. The 19 existing goldens are never re-blessed (S06-A5).
- **114 Catalogue (S06 Q20)**: the proposal's 58 names and counts are taken as written.
- **115 No zip crate**: `share.rs` holds a small strict reader/writer (stored + deflate via `miniz_oxide`), since the
  rules (header vs directory, zip64 refusal, inflate caps) need byte-level control anyway.
- **116 Fresh-id hex from std `RandomState`** (no `rand` dependency).
- **117 S06 Q1 is measured** in a test (`from_edit` at strength 1, no photo ops, vs the original render on the chart);
  the number is recorded as measured.
- **118 Phase exit "imports identically on another machine"**: a test renders the chart with a preset, `to_code` →
  `from_code` → `install` into a second data dir → renders → equal BLAKE3. The real two-Mac run is an owner task.
- **119 Finishing an interrupted delete** (S06 §2.8) runs in `Library::open` via `preset::finish_deletes`.
- **120 New modules**: `preset.rs` (S06 §3.5 `preset::*`) and `share.rs` (`share::*`); `presets.rs` stays as the
  built-in folder layer (dir, files, trademark list, `validate` for the CLI) and parses through `preset::parse`.
- **121 New dependencies** (orchestrator adds them before P3, licences read at the repository, STATE lists them):
  `qrcode` (no default features), `rqrr`, `miniz_oxide`, `base64`, `crc32fast` (last three already in the lock file),
  `tauri-plugin-opener` (app crate). The opener is called from Rust (`open_external`); the capability lists only
  `opener:allow-open-url` scoped to `http://*` and `https://*`.

## Clusters

| Id | Tier | Owns (only these) | Cases | Depends |
|---|---|---|---|---|
| P1 schema 2 | sonnet + reviewer | `crates/core/src/{preset,presets,render,edit,look,preview,auto,library,index,lib}.rs` (preset-type changes only outside `preset.rs`), `presets/*.json` (the 19, rewrite), `crates/core/tests/presets.rs` (new), existing tests that break on the type change, `crates/cli/src/main.rs` (compile fixes only) | S06-A1–A7, A9, A52, A54, A66, A69, A76; golden A5 | — |
| P2 user presets | sonnet + reviewer | `crates/core/src/{preset,presets,library,preview,failpoint}.rs`, `tests/presets.rs`, `tests/fp_presets.rs` (new), `tests/preview.rs` | S06-A8, A10–A23, A51, A53, A55–A60, A78–A81 (core), A14/A58 kill; S03-A25, A44; Q1 measured | P1, O tables |
| P3 share | sonnet + reviewer | `crates/core/src/share.rs` (new), `lib.rs` (mod line), `crates/core/tests/share.rs` (new) | S06-A27–A45 (core halves), A61–A63, A67–A68, A70–A75, A77; S09-A37 core halves; exit test (entry 118) | P2, O deps |
| R1 recipes | opus | `presets/*.json` (39 new only) | S06-A47/A48 data | P1 |
| G1 goldens | haiku | `crates/core/tests/golden.rs`, `crates/core/tests/golden/presets/**` | S06-A47, A48 tests | R1, P3 |
| C1 CLI | sonnet | `crates/cli/**` | S06-A49, A50, A64, A65, A80 (CLI) | P3 |
| A1 commands | sonnet + reviewer | `app/src-tauri/**`, `app/src/bindings/**`, `app/src/ipc/**` | S09-A28, A37; S09 §3.1 S06 rows | P3 |
| U1 Presets UI | sonnet | `app/src/views/Presets*.tsx`, `app/src/views/presets/**`, `app/src/views/edit/PresetsPanel.tsx` (+ Save/Share/Import dialogs), `app/src/App.tsx` (route), `app/src/text/**` | S10-A13, A14; S06-A24, A26, A44, A46; UI clauses of A22, A41, A43 | A1, owner OK |
| O orchestrator | — | `Cargo.toml`s, lock, tables (110), wireframe, `cases.rs` rename, STATE, checklist, sheets | — | — |

One Rust worker per crate at a time: P1 → P2 → P3 → G1 in core; C1 and A1 beside G1; R1 beside P2/P3 (data only, checked
by `presets validate`); U1 last. Builds share `target/`; `df` is checked before each cluster.

## Checks

Rust clusters: `cargo fmt --all --check`; clippy default, `--no-default-features`, `-p rawflow-core --all-targets
--features failpoints,ts` (`-D warnings`); `cargo clippy -p rawflow-core -- -D clippy::unwrap_used -D clippy::expect_used
-D clippy::indexing_slicing` (v2 modules carry the `deny` attribute); the cluster's tests; `presets validate presets`.
App clusters: `cd app && npm run typecheck && npm run lint && npm test` (A1 also `bindings:check` and `rawflow-app` tests).

## Exit

`cases_dry_run_phase5` = 0 unhomed; `exited_phase: 5`; `tools/phase-gates.sh 5` with `RAWFLOW_NO_SKIP=1` (needs
`/Volumes/ExtSSD`); then SAFE POINT (a)–(g).
