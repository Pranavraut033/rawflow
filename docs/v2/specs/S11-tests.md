# S11 — Test strategy

> Status: accepted (2026-12-07) after review and one fix-up round; §7 items 1–7 decided by the orchestrator. Maps `docs/ENGINEERING.md` §4 and the cases of S01–S09 to suites, fixtures and gates; S10, S12 and S14 rows are added in §3.3 (S14 with Phase N1, 2026-12-13).

## 1. Purpose

Say where every acceptance case lives (an automated test or a manual row), and define the shared mechanisms the other sheets use: failpoints, the byte-equal A/B harness, the "invisible" check, per-stage timers, skip notices and the benchmark gates of blueprint §3.6c. Counts today (grep of each sheet): S01 38, S02 55, S03 47, S04 70, S05 59, S06 81, S07 29, S08 54, S09 45, S10 56, S11 18, S12 40, S14 40.

## 2. Behaviour

1. **Every case has a home, and the `cases` check enforces it.** `cargo test -p rawflow-core --test cases` (file `crates/core/tests/cases.rs`) collects case ids from `docs/v2/specs/S*.md` (the prefix `S99` is reserved for the check's own temp-sheet fixtures and is ignored in the real sheets) (lines matching `^| Sxx-An `, comma lists and bold `**Sxx-An:**` too) and the phase of each id from the Phase column of §3.3 (the source of truth). `docs/v2/STATE.md` holds a line `exited_phase: N` (the planning session sets it; 5 now). An id counts as built when a Rust function under `crates/**` has a name starting `sNN_aN_`, or carries the id in a chain of the same sheet after that start (`s08_a47_a48_a49_…` homes A47, A48 and A49; Phase 2; the chain must follow the start with no word between: `s09_a1_library_commit_and_a5_…` homes A1 only) (the check reads source text, so feature-gated tests count; `s03_a2_` never matches A20) or an app test title in `app/**/*.test.ts(x)` starts with `SNN-AN`. A manual row in §5a also counts. An `#[ignore]` test does not count. The check fails for every id whose phase ≤ `exited_phase` that is neither built nor manual, for an id cited in a sheet that has no row, and for an id missing from §3.3. **Native app (Phase N1, S14 §2.16 item 4):** a Swift Testing function in `mac/Tests/**/*.swift` named `s14_aN_…`, with an `@Test` attribute line that has no `.disabled`, also counts as built. Reading those files is the first code task of Phase N1 (S14-A40), before any S14 test. The check reads the Phase column and `exited_phase` as decimals (S14 §7 Q7, decided 2026-12-13): Phase N1, which runs between 5 and 6 (blueprint §5), is written `5.5`, so S14's rows below carry `5.5` and STATE records `exited_phase: 5.5` once N1 exits.
2. **Failpoints.** Core module `failpoint` behind cargo feature `failpoints` (off in release; no new dependency); the CLI and the app crate forward the feature. `failpoint!("name")` is a no-op without the feature and adds no code. Tests set actions in process with `failpoint::set(name, Action)`: `Error` (the call returns its sheet's I/O error), `Panic`, `Call(Box<dyn Fn()>)` (S08-A45 commits an edit mid-way; the closure is `Send + Sync`), `Count(Arc<AtomicU64>)` (adds 1 per hit; S08-A4 counts renders in flight). The registry is per process. **Isolation:** every test that sets a failpoint lives in a file named `crates/core/tests/fp_*.rs` (the app crate: `app/src-tauri/tests/fp_*.rs`; `crates/api`: `crates/api/tests/fp_*.rs`, S14), so no other test binary can see an action. CI runs those files with `--features failpoints -- --test-threads=1`. Inside one `fp_` file the tests also hold `failpoint::Guard` (a process-wide mutex) for their whole run; the guard clears every action on drop, also when the test panics.
3. **Kill tests** use the helper `kill_rerun(test_name, point)`. Parent: makes a temp dir, spawns `std::env::current_exe()` with `--exact <test_name> --test-threads=1` and env `RAWFLOW_KILL_CHILD=<tmpdir>` plus `RAWFLOW_FAILPOINTS=<point>=abort`, expects an abnormal exit, re-opens the temp dir and asserts. Child: when `RAWFLOW_KILL_CHILD` is set, the test runs only its action part inside that dir; no setup, no assert. `std::process::abort()` is the kill. Where the CLI binary built with the feature reaches the point, a CLI kill test may be used instead. `name=abort@N` aborts on the Nth hit and **holds the registry lock from the Nth hit through the abort**; every hit of that point takes the lock first, so no other thread passes the point after the Nth hit (S08-A23 at `jobs` 2 leaves exactly 3 targets). Only `abort` is read from the environment.
4. **Byte-equal A/B harness** (the "exact" tier, S02): `tools/ab-compare.sh <old-ref> <new-ref> <photo-dir>` builds both refs in git worktrees under `CARGO_TARGET_DIR`, copies the photos to a temp dir per ref, gives each ref its own `RAWFLOW_DATA_DIR` and `RAWFLOW_CACHE_DIR`, and exports each ref under four settings: `RAYON_NUM_THREADS=1` or unset, crossed with `--jobs 1` or the default. It compares BLAKE3 of every output, old against new at each setting, and within the new ref 1 thread against the default. Any byte difference fails and names the file.
5. **Lookup-table sweep and invisible check** (S02 §2 speed rules). *Sweep:* every f32 bit pattern in each table's input range is checked against the `render::exact_math` path, with separate ranges for encode and sigmoid; the bound is ≤ 1/4096 after encoding. *Invisible check:* the 1/255 bound (max absolute difference per channel) is for images only. `invisible_check` compares the same build with `render::exact_math` on and off, on `develop` frames (`Frame32`, in memory) of the goldens and both sample sets, so no old renders are needed. Both are helpers in `crates/core/tests/common/mod.rs`.
6. **GPU parity** uses S02's tolerance (max 2/255, mean 0.25/255). Each GPU case is two test functions, a CPU half and a GPU half; with no adapter only the GPU half calls `skip` (§4) and returns.
7. **Timers and benchmarks.** `RAWFLOW_TIMINGS=1` makes `render()` and export print one JSON line per stage (§3.1). Phase 2 task one: timers plus an `export --jobs 1..N` sweep on `/Volumes/ExtSSD/rawflow/samples-sep`, recorded in `docs/spikes.md` (§3.5). Blueprint §3.6c targets are benchmark gates checked on the owner's Mac at phase exit, not CI gates.
8. **Sample sets.** `RAWFLOW_SAMPLES=/Volumes/ExtSSD/rawflow/samples` (formats, pairing) and `RAWFLOW_SAMPLES_SEP=/Volumes/ExtSSD/rawflow/samples-sep` (cull and auto-look regression against the owner's review files). Tests that write copy to a temp dir first. Never `/Volumes/Sony A6100`. No photo is committed.
9. **v1 reference.** `v1-hashes.json` is recorded from the unmodified v1 build in the first task of Phase 1, before any change under `crates/core` (S02 §3.12).
10. **App tests.** Component tests with Vitest + Testing Library against a mocked IPC layer built from the generated types (S09 §3.9); a title starts with the id (`S03-A15 …`). End to end per S09 Q12: a real-window driver if one exists for Tauri 2 on macOS, else Playwright against the UI with the mocked IPC plus one manual checklist run (§5a).
11. **CI** keeps the jobs of `.github/workflows/ci.yml` and adds: `cargo test -p rawflow-core --features failpoints`, the same for `-p rawflow-cli` and the app crate (each with `-p`; the `fp_*` files with `-- --test-threads=1`), `cargo clippy --all-targets --features failpoints -- -D warnings`, `cases`, and, once `app/` exists, `npm run typecheck && npm run lint && npm test` in `app/` plus the bindings step of S09-A2. CI runs on `macos-14` only. Pushing CI changes is the owner's (CLAUDE.md). Phase N1 (S14 §2.16 item 3) adds `cargo test -p rawflow-cli --features schema` and `cargo test -p rawflow-api --features serve,failpoints -- --test-threads=1` to the Rust job, and a Swift job: `cd mac && swift build -c release && swift test`, then `mac/tools/gen.sh` followed by `git diff --exit-code mac/`, on a macOS 26 runner for Liquid Glass (the one exception to `macos-14` only; S14 §7 Q2). The change is written on the branch and pushed by the owner only.
12. **Two places run the suites.** CI runs everything that needs no photos, model or cloud. The owner's Mac runs the same commands at each phase exit with `RAWFLOW_SAMPLES`, `RAWFLOW_SAMPLES_SEP`, a GPU, rclone and the model present, and with `RAWFLOW_NO_SKIP=1` (§4).

## 3. Data and API contract

### 3.1 Names

Feature `failpoints`; module `rawflow_core::failpoint` with `set`, `Action`, `Guard`; macro `failpoint!`; env vars `RAWFLOW_FAILPOINTS`, `RAWFLOW_TIMINGS`, `RAWFLOW_SAMPLES`, `RAWFLOW_SAMPLES_SEP`, `RAWFLOW_KILL_CHILD`, `RAWFLOW_NO_SKIP`; script `tools/ab-compare.sh`; test `cases`. Helpers in `crates/core/tests/common/mod.rs`: `skip(kind, reason)`, `kill_rerun(test_name, point)`, `samples_dir()`, `invisible_check`, `sweep`. Timer stages, in this order, one line each: `decode`, `scene_linear`, `tone`, `display`, `geometry`, `resize`, `quantize`, `encode`; line shape `{"stage": "...", "ms": f64, "photo": "<name>"}`.

### 3.2 ENGINEERING §4 rows to suites

| Kind | Suite file (new unless marked existing) | Phase |
|---|---|---|
| Golden image | `crates/core/tests/golden.rs` (existing) and `golden/*.png`; one per op, one per bundled preset | 2 (ops), 5 (new presets) |
| Neutral | `golden.rs` (existing: `strength_zero_is_neutral`, `every_slider_changes_output`) | 2 |
| GPU parity | `crates/core/tests/parity.rs` | 1 (slice ops), 2 (every op), 3 (zoom/level parity), 5 (new presets, re-run of S02-A34) |
| Round-trip | `edit_model.rs`, `migrate.rs` (S01); `library.rs` (S04); `presets.rs`, `share.rs` (S06); `sync.rs` (S07); `export.rs` (S08); `crates/cli/tests/cli.rs` (CLI JSON) | 2, 3, 4, 5, 6, 7 |
| Property | `edit_model.rs` (S01-A6, A28), `pipeline.rs` (S02-A29), `share.rs` (S06-A27, A32), `merge.rs` (S07-A11) | 2, 5, 6 |
| Kill/resume | `fp_migrate.rs`, `fp_library.rs`, `fp_workflow.rs`, `fp_presets.rs`, `fp_sync.rs`, `fp_export.rs`, `fp_preview.rs`, `fp_mechanisms.rs`, the S12 `fp_*` file; `backup.rs` (existing) | 1, 2, 3, 4, 5, 6, 7 |
| Refusal | `backup.rs` and `card.rs` (existing, must keep passing); `export.rs` (S08-A10, A43), `sync.rs` (S07-A3, A16) | 2, 6 |
| Component | `app/src/**/*.test.tsx` (Vitest) | 1, 3, 4, 5, 6, 7 |
| End to end | `app/e2e/` (driver per S09 Q12): Phase 1 runs the thin slice (open folder → edit → export); later phases add the full chain | 1 |
| Not in §4 | `samples.rs`, `mechanisms.rs` (S11-A1…), `cases.rs`, `fp_*.rs`, `app/src-tauri/tests/commands.rs` (S09), `tools/ab-compare.sh` | 1, 2, 3 |

Existing and unchanged: `golden.rs` (3 tests), `backup.rs` (one scenario, needs rclone), `card.rs`, `bad-presets/` (11 files).

### 3.3 Cases to suites (the Phase column is read by `cases`)

Suite files are in `crates/core/tests/` unless a path is given. Ids are single ids or ranges (`S04-A1–A30`); a case with a UI clause also has an app test. A row lists the failpoint file of its kill cases.

| Ids | Suite | Phase | Note |
|---|---|---|---|
| S01-A1–A7, S01-A9–A21, S01-A28, S01-A30–A33, S01-A35 | `edit_model.rs` | 2 | A6, A28 property |
| S01-A39 | `edit.rs` unit tests | 2 | own range and the floor |
| S01-A40 | `edit_model.rs`; CLI in `crates/cli/tests/cli.rs` | 2 | retouch list |
| S01-A41–A44, S06-A82 | `doc_v3.rs` | 2 | document version 3, preset schema 3 |
| S01-A38 | `crates/cli/tests/cli.rs` | 2 | CLI JSON |
| S01-A8, S01-A22–A25, S01-A27, S01-A34, S01-A37 | `migrate.rs` | 2 | A8, A22 exact v1 hashes |
| S01-A26, S01-A29, S01-A36 | `fp_migrate.rs` | 2 | kill/resume |
| S02-A2, S02-A5, S02-A21, S02-A27, S02-A31, S02-A33, S02-A47, S02-A51–A52 | `golden.rs` | 2 | A2 first; A52 owner look: §5a |
| S02-A3–A4, S02-A6–A7, S02-A11–A20, S02-A22, S02-A24–A26, S02-A28–A30, S02-A32, S02-A37–A41, S02-A44–A46, S02-A49–A50, S02-A53–A54 | `pipeline.rs` | 2 | A20 needs the model; A3 GPU half in `parity.rs` |
| S02-A8–A10, S02-A36, S02-A42–A43, S02-A48 | `decode.rs` | 2 | A48 truncated-ARW clause in `samples.rs` |
| S02-A1, S02-A34–A35, S02-A55 | `parity.rs` | 2 | GPU halves of A1; A3's GPU half also here |
| S02-A23 | `samples.rs` | 2 | sample set |
| S03-A2–A4, S03-A6–A7, S03-A9, S03-A12–A14, S03-A29–A30, S03-A32, S03-A39–A43 | `preview.rs` | 1 | CPU path; A3 and A13's GPU clause in `parity.rs` (GPU halves) |
| S03-A8, S03-A37 | `preview.rs` | 2 | `wb_preset` in a session: no decode, no file read (RAW halves need the sample set) |
| S03-A20, S03-A31 | `fp_preview.rs` | 1 | failpoint; A20 needs a GPU (skip `gpu`, §4) |
| S03-A1, S03-A10 | `parity.rs` | 1 | GPU parity |
| S03-A27 | `parity.rs` | 2 | GPU parity |
| S03-A16–A18, S03-A35 | `parity.rs` | 3 | GPU parity |
| S03-A19, S03-A21, S03-A23–A24, S03-A34, S03-A36, S03-A38, S03-A45–A47 | `preview.rs` | 3 | |
| S03-A25, S03-A44 | `preview.rs` | 5 | hover |
| S03-A48–A49 | `fp_preview.rs` | 3 | memory bounds; A49's `decoded_px` clause in `preview.rs` |
| S03-A50–A51 | `preview.rs` | 3 | memory bounds |
| S03-A11, S03-A15, S03-A26 | `app/src/**/*.test.tsx` | 1 | UI clauses of A12, A14, A30–A32 too |
| S03-A5, S03-A22, S03-A33 | `app/src/**/*.test.tsx` | 3 | UI clause of A45 too |
| S03-A28 | §5a | 1 | manual |
| S04-A1–A5, S04-A7–A9, S04-A11–A38, S04-A42, S04-A45–A50, S04-A52–A57 | `library.rs` | 4 | |
| S04-A6, S04-A10, S04-A39–A40, S04-A43–A44, S04-A51 | `fp_library.rs` | 4 | kill/failpoint; A39–A40 non-kill part in `library.rs` |
| S04-A58 | `crates/cli/tests/cli.rs` | 4 | CLI JSON |
| S04-A59 | `fp_library.rs` | 4 | memory bounds; `mem.decode_held` Count |
| S04-A60–A67 | `library/info.rs` unit tests (A60), `photo_info.rs` (A61–A64, A67), `details.rs` unit tests (A65), `crates/cli/tests/cli.rs` (A66) | 4 | photo details |
| S04-A68–A74, S04-A76 | `copies.rs`; unit tests in `library/copies.rs` (A70, A71) | 5.5 | copies of the library |
| S04-A75 | `fp_library.rs` | 5.5 | kill/failpoint |
| S04-A77–A79 | `presets.rs` (A77), `crates/cli/tests/cli.rs` (A78), `app/src-tauri/tests/commands.rs` (A79) | 5.5 | |
| S04-A80 | `mac/Tests/RawflowKitTests/LibraryCopyTests.swift` | 5.5 | Swift, `FakeTransport` |
| S04-A82–A84 | `crates/core/tests/library.rs` | 5.5 | cards and drives swapped or pulled out |
| S05-A6, S05-A9–A21, S05-A23–A26, S05-A28–A32, S05-A34–A35, S05-A37–A44, S05-A47–A58 | `workflow.rs` | 3 | A9 and A37 cover `reset_group` and the panel header's `reset_section` |
| S05-A1–A5, S05-A7–A8, S05-A27, S05-A33, S05-A45–A46 | `app/src/**/*.test.tsx` | 3 | UI clauses of A20, A25, A30, A41 too |
| S05-A22, S05-A59 | `fp_workflow.rs` | 3 | kill/failpoint |
| S05-A36 | `crates/cli/tests/cli.rs` | 3 | |
| S05-A60–A67, S05-A70 | `versions.rs` | 3 | versions of one photo |
| S05-A68 | `app/src-tauri/tests/commands.rs` | 3 | |
| S05-A69 | `crates/cli/tests/cli.rs` | 3 | |
| S05-A71–A75 | `crates/core/src/edit/masks.rs` | 5.5 | `local_edit`: the list, shapes, strokes, limits |
| S05-A76 | `crates/cli/tests/cli.rs` | 5.5 | `edit local` |
| S06-A1–A4, S06-A6–A13, S06-A15–A23, S06-A25, S06-A45, S06-A48, S06-A51–A57, S06-A59–A60, S06-A63, S06-A66, S06-A69, S06-A76–A79, S06-A81 | `presets.rs` | 5 | A81 two threads |
| S06-A14, S06-A58 | `fp_presets.rs` | 5 | kill/resume |
| S06-A27–A43, S06-A61–A62, S06-A67–A68, S06-A70–A75 | `share.rs` | 5 | A27, A32 property |
| S06-A83 | `crates/core/src/presets.rs` | 5.5 | the neutral look first |
| S06-A5, S06-A47 | `golden.rs` | 5 | A47 owner approval: §5a |
| S06-A49–A50, S06-A64–A65, S06-A80 | `crates/cli/tests/cli.rs` | 5 | |
| S06-A24, S06-A26, S06-A44, S06-A46 | `app/src/**/*.test.tsx` | 5 | UI clauses of A22, A41, A43; A44, A46 also §5a |
| S07-A5–A11, S07-A29 | `merge.rs` | 6 | A11 property; A8 also §5a; A29 merge part (chain, 64-entry cap) |
| S07-A29 | `sync.rs` | 6 | history, `conflicts_kept`, Conflicts list and the invalid-sidecar clause |
| S07-A1–A3, S07-A12–A14, S07-A16–A18, S07-A20–A25, S07-A27–A28 | `sync.rs` | 6 | rclone `local` remote; fake rclone for A24 and A28 (waits for OAuth); A27 also §5a |
| S07-A4, S07-A15, S07-A19, S07-A26 | `fp_sync.rs` | 6 | kill/resume; A26 `Call` |
| S08-A1–A3, S08-A5–A21, S08-A24–A28, S08-A30–A31, S08-A33–A36, S08-A38–A43 | `export.rs` | 2 | A27 uses a small volume |
| S08-A4, S08-A22–A23, S08-A29, S08-A37, S08-A44–A45 | `fp_export.rs` | 2 | A4 `Count`; A29 `preview.no_adapter`; the rest kill/failpoint |
| S08-A32, S08-A51 | `crates/cli/tests/cli.rs` | 2 | |
| S08-A46–A50, S08-A52–A53 | `export.rs` | 2 | 16-bit and ICC land with the float-geometry change (§7 item 4) |
| S08-A54 | `export.rs` | 7 | Enlarge hook (§7 item 4) |
| S08-A55 | `fp_export.rs` | 2 | memory bounds; `mem.decode_held` Count |
| S08-A56–A58 | `versions.rs` | 2 | export of every version |
| S08-A59 | `export.rs`, `crates/core/src/render.rs` | 5.5 | Sharpening after a shrink |
| S08-A60–A61, S04-A81 | `crates/core/tests/models.rs` | 5.5 | feature `clip`; one test with a data folder of its own; a file of the model's size stands in for the model; the last part of A61 needs the real one (skip `model`) |
| S09-A1–A3, S09-A8, S09-A17, S09-A34 | `app/src-tauri/tests/commands.rs` | 1 | A3 is a lint step; A1 and A3 check the commands and job kinds built up to `exited_phase` (card at 4, upscale at 7); the full set is checked at Phase 7 |
| S09-A4–A5, S09-A7, S09-A9–A14, S09-A23–A24, S09-A26, S09-A32–A33, S09-A36, S09-A38, S09-A40, S09-A43–A46 | `app/src-tauri/tests/commands.rs` | 3 | A7 covers six enums at Phase 3; `UpscaleError` joins its test in Phase 7; A43 paste-batch clause; its `sync_setup` clause is §5a and Phase 6. Clauses that need a module not yet built join their case's test in that module's phase (Phase 3 run, STATE entry 62): A10 `sync_download_original` and A12 `sync_run`, A24 "uploaded `settings/ui.json`" at 6; A12 `upscale_run` at 7 |
| S09-A41 | `app/src-tauri/tests/commands.rs` | 4 | `library_remove_folder` needs S04's `remove_folder` (Phase 4) (STATE entry 72) |
| S09-A47, S09-A48 | `crates/core/src/models.rs` (A47), `crates/api/src/models.rs` (A48) | 5.5 | feature `clip`; a small server on this computer, never a real model |
| S09-A49 | `app/src-tauri/tests/commands.rs` | 5.5 | mask commands, frame header |
| S09-A28, S09-A37 | `app/src-tauri/tests/commands.rs` | 5 | share and `open_external` (S06), with the opener plugin's capability (STATE entry 62) |
| S09-A16 | `app/src-tauri/tests/commands.rs` | 6 | `sync_status` events (S07) (STATE entry 62) |
| S09-A6, S09-A21 | `app/src-tauri/tests/fp_commands.rs` | 3 | §7 item 5 |
| S09-A15, S09-A18–A20, S09-A22, S09-A30, S09-A39 | `app/src/**/*.test.tsx` | 3 | UI clauses of A4, A7, A21, A26 too (A21's screens with a mocked `library_migrate_v1` job and its `E_LIBRARY_IO` failure) |
| S09-A25, S09-A27, S09-A29, S09-A31, S09-A42 | §5a | 3 | manual |
| S09-A35 | §5a | 7 | manual |
| S10-A1–A5, S10-A8, S10-A10–A12, S10-A15–A16, S10-A19–A32, S10-A34–A39, S10-A42–A48, S10-A51, S10-A56 | `app/src/**/*.test.tsx` | 3 | Edit, Start, Export, adaptive panel, keys; A19's no-flash part and A39's real-window focus pass are §5a rows; A36's Sync and Presets clauses are checked when those views are built (Phases 6 and 5). The Mac app's table and rules (white balance as a section, Subject light, sections that always show everything: A20, A23–A29, A43–A45) are checked in `crates/core/src/library/panel.rs` and `mac/Tests/RawflowKitTests/PanelKeyTests.swift`; the app tests hold the Tauri app's older table (S10 §2.2) |
| S10-A6–A7, S10-A9, S10-A33, S10-A49–A50, S10-A52 | `app/src/**/*.test.tsx` | 4 | Library, selection, pending photos |
| S10-A13–A14 | `app/src/**/*.test.tsx` | 5 | Presets view |
| S10-A17–A18, S10-A53–A55 | `app/src/**/*.test.tsx` | 6 | Sync view |
| S10-A57–A63 | `crates/core/src/edit.rs`, `crates/core/src/edit/curve.rs`, `crates/core/src/edit/fine.rs`, `crates/core/tests/edit_model.rs` | 5.5 | Edit composites in core for native parity (curve points, crop nudge, rotate, panel `fields`, fine-tune values: A61–A63); the Swift views are judged in the real window |
| S10-A64 | §5a | 5.5 | manual: Look / Fine-tune tabs, judged by the owner |
| S10-A65–A67 | `crates/core/src/edit.rs`, `crates/core/tests/edit_model.rs` | 5.5 | Crop corners, ratio lock, fit, swap and the ratio menu in core |
| S10-A68 | §5a | 5.5 | manual: Crop and Level in the real window, judged by the owner |
| S10-A69–A70 | `crates/core/src/edit.rs` | 5.5 | Edited sections and colour tracks; how the tracks look is judged by the owner |
| S10-A71 | `mac/Tests/RawflowKitTests/PanelKeyTests.swift` | 5.5 | Fine-tune's order, stops, Edited marks and what is read when; the layout is judged by the owner |
| S10-A72 | `mac/Tests/RawflowKitTests/CanvasZoomTests.swift` | 5.5 | the arithmetic and the model; the click itself in the real window is the owner's |
| S10-A73 | `mac/Tests/RawflowKitTests/LookTabTests.swift` | 5.5 | Look's stops and favourites; the layout is judged by the owner |
| S10-A74 | `mac/Tests/RawflowKitTests/ExtrasTests.swift` | 5.5 | Swift, `FakeTransport`; the layout is judged by the owner |
| S10-A75 | `mac/Tests/RawflowKitTests/PanelKeyTests.swift` | 5.5 | Swift, `FakeTransport` |
| S10-A76 | `mac/Tests/RawflowKitTests/PanelKeyTests.swift` | 5.5 | the layout is judged by the owner |
| S10-A77 | `mac/Tests/RawflowKitTests/PanelKeyTests.swift` | 5.5 | the layout is judged by the owner |
| S10-A78 | `mac/Tests/RawflowKitTests/RetouchTests.swift` | 5.5 | the layout is judged by the owner |
| S10-A79–A81 | `mac/Tests/RawflowKitTests/MaskToolTests.swift` | 5.5 | Swift, `FakeTransport`; the layout is judged by the owner |
| S02-A56–A57 | `geometry.rs` | 5.5 | Uncropped canvas and `crop_space` |
| S02-A58–A59 | `decode.rs`, `samples.rs` | 5.5 | Blown highlights; A59's real files in `samples.rs` |
| S02-A60 | `parity.rs` | 5.5 | Rebuilt highlights, GPU against CPU |
| S02-A61 | `pipeline.rs` | 5.5 | Tone sliders never invert tones |
| S02-A62 | `decode.rs` | 5.5 | `wb_preset` against a decode at its coefficients |
| S02-A63 | `parity.rs` | 5.5 | Tone limit and `wb_preset`, GPU against CPU |
| S02-A64–A65 | `geometry.rs` | 5.5 | Catmull-Rom sample; resize in linear light |
| S02-A66 | `pipeline.rs` | 5.5 | Raw maximum of the subject mask (skip `model`, `samples`) |
| S02-A67 | `golden.rs` | 5.5 | Goldens of the highlight rebuild and the tone limit |
| S02-A68 | `decode.rs`, `samples.rs` | 5.5 | Sensors that stop below the white level; real files in `samples.rs` (skip `samples`) |
| S02-A69–A71 | `crates/core/src/local.rs` | 5.5 | Mask shapes, parts and ranges, skipped masks |
| S02-A72 | `golden.rs` | 5.5 | Goldens of the masks |
| S02-A73–A77 | `masks.rs` | 5.5 | Masks in the pipeline |
| S02-A80 | `parity.rs` | 5.5 | `nr` planes kept on the GPU while their input is the same (skip `gpu`) |
| S02-A81 | `golden.rs`, `parity.rs` | 5.5 | Colour grading with midtones; GPU half in `parity.rs` (skip `gpu`) |
| S02-A82 | `golden.rs`, `parity.rs` | 5.5 | Black and white mix; GPU half in `parity.rs` (skip `gpu`) |
| S02-A83 | unit test in `lens.rs`; `golden.rs`, `parity.rs` | 5.5 | Manual distortion; GPU half in `parity.rs` (skip `gpu`) |
| S02-A84 | unit test in `retouch.rs`; `golden.rs`, `parity.rs` | 5.5 | Clone spots; GPU half in `parity.rs` (skip `gpu`) |
| S02-A85 | unit tests in `render.rs` and `faces.rs` | 5.5 | Automatic exposure held back for faces |
| S03-A52 | `preview.rs` | 5.5 | Uncropped frame; GPU half in `parity.rs` (skip `gpu`) |
| S03-A53 | `preview.rs` | 5.5 | `Engine::crop_frame` |
| S03-A54 | `preview.rs` | 5.5 | `Engine::faces` |
| S03-A55 | `preview.rs` | 5.5 | Negative decoded values never show as shot |
| S03-A56–A57 | `preview.rs` | 5.5 | Subject mask independent of the edit; model installed later (skip `model`, `samples`) |
| S03-A58 | `fp_preview.rs` | 5.5 | failpoint: a failed re-decode is remembered |
| S03-A59 | unit test in `preview.rs` (`src`) | 5.5 | Places on the photo follow the manual distortion |
| S03-A60 | `crates/core/src/local.rs` | 5.5 | Kept mask grids equal fresh ones |
| S03-A61–A62 | `parity.rs` | 5.5 | Masks on the GPU, and what is sent there (skip `gpu`) |
| S03-A63–A65 | `preview.rs` | 5.5 | Masks: preview equals export, `show_mask`, a missing model |
| S03-A66 | `crates/core/src/preview.rs` (`mod mask_tests`) | 5.5 | People masks with a made-up answer, memory |
| S03-A67 | `fp_preview.rs` | 5.5 | failpoint, feature `clip`: the model runs outside the render lock |
| S03-A68–A70 | `crates/core/src/preview/masks.rs` | 5.5 | New masks, points and marks on the shown frame |
| S03-A71 | `crates/core/src/preview.rs` (`mod face_tests`) | 5.5 | The same with a made-up answer, preview against export |
| S03-A72 | `preview.rs` | 5.5 | The same on real photos, feature `clip` (skip `samples`) |
| S10-A40 | §5a | 3 | manual: contrast in the four theme modes |
| S10-A41 | §5a | 4 | manual: 1,000-photo scroll gate on the owner's Mac; component clause (visible + 40 tiles) in `app/src/**/*.test.tsx` |
| S12-A1–A19 | `crates/core/tests/*.rs` (A18–A19), `app/src/text/en.test.ts` (A1–A2), `app/src/**/*.test.tsx` (the rest); the core halves of A1 and A13–A16 (explain plan and pair) are in `crates/core/src/edit.rs` `explain_tests`, `crates/core/tests/preview.rs` and `app/src-tauri/tests/commands.rs` | 3 | text file, tips, help line, "?" renders, explained Auto; A17's 1 s fill is also a §5a row |
| S12-A20–A40 | `crates/core/tests/*.rs`, `fp_*.rs` (A23, A28, A35), `crates/cli/tests/*.rs` (A39; CLI clauses of A29 and A37), `app/src/**/*.test.tsx` (A29, A40 dialog) | 7 | Enlarge and models |
| S13-A1–A6 | `crates/core/src/trips.rs` (A1), `crates/core/tests/trips.rs` (A2–A6; failpoint cases of A4–A5 need `--features failpoints`) | 5 | trips (S13) |
| S13-A7 | `app/src/**/*.test.tsx` | 5 | trips screen and rail menu |
| S13-A8–A15 | `crates/core/tests/trip_flow.rs`; the table of A8 also in `crates/core/src/trips/flow.rs` | 5.5 | status, backup parts, run log, restore; A12's stop needs `--features failpoints`; A14 needs rclone |
| S13-A16 | `app/src-tauri/tests/card.rs` | 5.5 | the commands |
| S13-A17–A19 | `crates/core/tests/card_flow.rs` | 5.5 | every photo format, clashing names, not enough space |
| S13-A20–A21 | `crates/core/src/exif.rs` and `crates/core/tests/samples.rs` (A20), `crates/api/tests/trips_rows.rs` (A21) | 5.5 | dates from the start of a file, the import folder kept |
| S11-A1–A8, S11-A10–A12, S11-A16–A17 | `mechanisms.rs` (failpoint cases A2–A8 in `fp_mechanisms.rs`) | 1 | |
| S11-A14–A15 | `cases.rs` | 1 | |
| S11-A9 | `mechanisms.rs` | 2 | owner's Mac only; CI skips `slow` (§4) |
| S14-A1–A2, S14-A5, S14-A9, S14-A24–A25, S14-A27–A29, S14-A35 | `crates/cli/tests/serve.rs` | 5.5 | Phase N1 (§2.1). Spawns the binary; also A14's serve clause; A24 also §5a |
| S14-A3–A4, S14-A7, S14-A10, S14-A31, S14-A34 | `crates/api/tests/fp_serve.rs` | 5.5 | Phase N1; `api::serve::run` in process, failpoints of §3.4 |
| S14-A8, S14-A30 | `crates/api/src/serve/ring.rs` (unit tests) | 5.5 | Phase N1; A8's reader half in `mac/Tests` |
| S14-A11 | `crates/cli/tests/schema.rs` | 5.5 | Phase N1; `--features schema` |
| S14-A13 | `crates/cli/tests/deps.rs` | 5.5 | Phase N1; runs `cargo tree` |
| S14-A14 | `crates/core/src/edit.rs` (`mod panel_tests`) | 5.5 | Phase N1; `edit::range` is `pub(crate)`; app test `S14-A14 …` and the serve clause too |
| S14-A15–A16 | `crates/api/tests/registry.rs`, `crates/api/tests/mac_fixtures.rs` | 5.5 | Phase N1; A16's decode half in `mac/Tests` |
| S14-A6, S14-A12, S14-A17–A20, S14-A26, S14-A32–A33, S14-A36–A37, S14-A39 | `mac/Tests/RawflowKitTests/` | 5.5 | Phase N1; Swift Testing, counted by the `cases` Swift scan (S14-A40) |
| S14-A21–A23, S14-A38 | §5a | 5.5 | Phase N1; manual |
| S14-A40 | `cases.rs` | 5.5 | Phase N1; the scanner change, first N1 code task |
| S11-A13, S11-A18 | `mechanisms.rs` | 2 | A13 needs S02's `render::exact_math` (Phase 2); A18: timers are Phase 2 task one (§3.5) |

Phase 1 slice: S09-A34 is a Phase 1 case. Phase 1 builds the S01, S04 and S08 functions it calls only as far as A34 needs; their own cases keep their later phases.

Phase 1 also builds `Engine::hover`, `hover_doc` and the `preview_hover` command only as far as S03-A43 and S09-A17 need (and S03-A47 at Phase 3): a hover request is accepted and returns a frame with `kind` Hover. S03-A25 and A44 keep Phase 5.

Phase 2 slice: S08-A7, A13, A15, A36 need S04's `exif::read`; Phase 2 builds it; S04's cases keep Phase 4. S01-A38 resolves a file path through S04's `ensure_hashed`; Phase 2 builds it only for a path already in `paths` (no folder, no scan).

Phase 3 slice: S09-A10, A12, A16, A24, A28, A37, A43 and A45 call S06 share (S09-A28: `share::open_link`, `clickable`) and S07 sync functions; S05-A35, A40, A47, A56 and S09-A10, A15, A22, A38, A41 call S04 scan, pending-hash and folder functions. Phase 3 builds those functions only as far as these cases need; the S04, S06 and S07 cases keep Phases 4–6.

### 3.4 Failpoint registry

"Sheet" = the sheet names the point; "S11" = named by S11 by the rule `<core function>.<before|mid|after>_<step>` (the owning sheet adopts it). "Abort" = kill test (§2.3).

| Name | Case | Place in the code path | Action | Name by |
|---|---|---|---|---|
| `preview.gpu_fail` | S03-A20 | the GPU draw call of `Engine::render`, before it submits | Error (GPU lost) | Sheet |
| `preview.alloc_fail` | S03-A31 | each `try_reserve` for the session and for a zoom level | Error; set before `open` for `open`, after for `level` | Sheet |
| `preview.no_adapter` | S08-A29, any "GPU disabled" case | adapter lookup in `Engine::new` | Error | S11 |
| `remove_folder.mid` | S04-A51 | in the one transaction of `remove_folder`, after the first delete | Abort | Sheet |
| `merge_folders.mid` | S04-A51, A39–A40 | in the transaction of `add_folder` that merges nested folders | Abort | Sheet |
| `commit_batch.mid` | S05-A22 | in `commit_batch`'s one transaction, after half the items | Abort | Sheet |
| `undo_batch.mid` | S05-A59 | in `undo_batch`'s one transaction, after half the items | Abort | Sheet |
| `export.after_hash` | S08-A45 | `export::run`, after A's document is hashed, before the render | Call (commit an edit to A) | Sheet |
| `migrate_v1.after_index` | S01-A26 | after the first of 3 indexes is recorded | Abort (`@1`) | S11 |
| `commit.in_tx` | S01-A29 | inside the `commit` transaction, before it ends | Abort | S11 |
| `migrate_v1.mid_copy` | S01-A36 | while an index is copied into `library/tmp/` | Abort | S11 |
| `scan.after_row` | S04-A6 | after each `pending_files` row is committed | Abort (`@400`) | S11 |
| `hash_pending.before_move` | S04-A10, A44 | after the hash is computed, before the row move | Abort (A10); Call (A44 removes the folder) | S11 |
| `hash_pending.mid_stat` | S04-A43 | between the first and second `stat` | Call (rewrite the file) | S11 |
| `library_copy.before_rename` | S04-A75 | `copy_daily`, after the checked temp file, before its rename | Abort | S11 |
| `library_restore.before_swap` | S04-A75 | `restore_copy`, with both files ready, before the rename | Abort; Error | S11 |
| `library_restore.after_swap` | S04-A75 | `restore_copy`, after the rename, before the folder is synced | Abort | S11 |
| `install.after_cube` | S06-A14 | after the `.cube` is written, before the JSON | Abort | S11 |
| `delete.after_tombstone` | S06-A58 | `preset::delete`, after the tombstone, before the JSON goes | Abort | S11 |
| `delete.after_json` | S06-A58 | `preset::delete`, after the JSON is gone, before the LUT goes | Abort | S11 |
| `sync_upload.after_part` | S07-A4 | after the `.part-` object is written, before the rename | Abort | S11 |
| `remove_from_cloud_apply.after_tombstone` | S07-A15 | after the tombstone, before the move | Abort | S11 |
| `sync_run.after_sidecar` | S07-A19 | after each sidecar is done | Abort (`@40` of 100) | S11 |
| `sync_run.after_apply_remote` | S07-A19 | after `apply_remote`, before the upload | Abort | S11 |
| `sync_run.after_merge` | S07-A26 | between `merge` and `apply_remote` | Call (commit an edit) | S11 |
| `export.after_tmp` | S08-A22 | after the tmp file is written, before the rename | Abort | S11 |
| `export.after_rename` | S08-A23, A37 | after the rename, before the `done` update | Abort (`@3` at `jobs` 2 for A23; first hit for A37) | S11 |
| `preview.lane_free` | S03 latest-wins cases | in the preview render lane, when a lane is released | Call (signal the test) | S11 (Phase 1) |
| `export.before_link` | S08 no-overwrite cases | after the temp file is written, before it is linked to its final name | Abort or Call (create a rival file) | S11 (Phase 1) |
| `export.no_hard_link` | S08 fallback on drives without hard links (exFAT) | when export tries a hard link | Return true (behave as if hard links fail) | S11 (Phase 1) |
| `export.before_render` | S08-A4 | at the start of each render | Count | S11 |
| `mem.decode_held` | memory bounds (decode gate) | after a real decode permit is taken, while it is held (not on a nested acquire) | Count, Call (park the holder) or Panic (the permit is still freed). Tests size the gate with `mem::set_decode_permits(total)`, where `total` counts the reserved interactive permit (`total` 2 = 1 background + 1 reserved; 1 = one shared permit; 0 panics) | S11 |
| `mem.pool_load` | memory bounds (model pools) | in `mem::Pool::get`, after a load slot is taken and before the model loads (outside the pool lock) | Count (loads; `auto_one` twice loads the scene and subject models once) or Panic (the slot is freed, nothing is kept) | S11 |
| `preview.decode` | S03-A48–A49, S03-A58 | `Engine::open` and the re-decode, under the interactive decode permit after room is made, before `render::decode` | Call (read `stats().held`) or Error (`E_DECODE_CORRUPT`) | S11 |
| `preview.find_people` | S03-A67 | `Decoded::people`, before the model runs, without the session's render lock | Call (blocks) | S11 |
| `record_export.before_row` | S08-A44 | `record_export` for A, after its file is written | Error (library code) | S11 |
| `app_command.before_call` | S09-A6 | a test-only command wrapper | Panic | S11 |
| `app_job.before_body` | S09-A6 | a test-only job body | Panic | S11 |
| `migrate_v1.before_start` | S09-A21 | start of `migrate_v1` | Error (`E_LIBRARY_IO`) | S11 |
| `upscale.alloc_fail` | S12-A23 | the memory reservation before the first tile | Error (`E_UPSCALE_MEMORY`) | Sheet |
| `upscale.after_sidecar` | S12-A35 | after the sidecar is linked (and its tmp removed), before the image's tmp is written | Abort | Sheet |
| `trips.merge.mid` | S13-A5 | `trips::merge_apply`, after each file is moved | Error | S11 |
| `trips.rename.after_move` | S13-A4 | `trips::rename`, after the folder move, before the index is rewritten (no rollback: a stop) | Error | S11 |
| `backup.restore.mid` | S13-A12 | `backup::restore_apply`, after each file | Error | S11 |
| `trips.rename.after_index` | S13-A4 | `trips::rename`, after the index rows are rewritten, before the index file is renamed | Error (rollback); Panic (a kill) | S11 |
| `preview.before_render` | S14-A3 | `preview::Engine::render_doc`, after the lane is entered, before the render | Call (signal, then block until released) | Sheet |
| `preview.lane_wait` | S14-A3 | `Session::enter`, when a request takes the waiting slot | Call (signal) | Sheet |
| `scan.after_row` (above) | S14-A4, S14-A10 | as above | Call (block until released; or block 30 s ignoring cancel) | Sheet |
| `dispatch.before_call` | S14-A7, S14-A34 | `api::dispatch`, inside `guard`, before the command body | Panic (A7); Call, block (A34) | Sheet |
| `ring_create.mid_fill` | S14-A31 | `Ring::create`, after the first 1 MiB chunk of the fill | Error (`ENOSPC`) | Sheet |

### 3.5 Benchmark gates (blueprint §3.6c; checked on the owner's Mac at phase exit, never in CI)

Rule 0: no optimisation lands without a before and after number in `docs/spikes.md`, recorded as measured. Phase 2 task one: add per-stage timers to `render()` (`RAWFLOW_TIMINGS=1`) and sweep `export --jobs 1..N` on `/Volumes/ExtSSD/rawflow/samples-sep` (v1 baseline: 390 s for 259 photos at 3 jobs); the table is written to `docs/spikes.md` before any other Phase 2 pipeline change.

| # | Technique | Target | Recorded in | Checked |
|---|---|---|---|---|
| 1 | Decode once, linear image kept | slider step p95 ≤ 50 ms (goal ≤ 16 ms) at view size | `docs/spikes.md`, beside K1 | Phase 1 and 3 exit |
| 2 | Latest request only, coalesced events | no stale frame queued in a drag (S03-A14, A15 are the CI proof) | `docs/spikes.md` | Phase 3 exit |
| 3 | Embedded JPEG shown at once | open → first image ≤ 110 ms; real render time recorded | `docs/spikes.md` | Phase 1 exit |
| 4 | Thumbnail cache, visible-only draw | 1,000-photo folder scrolls with no dropped frames; frame time recorded | `docs/spikes.md` | Phase 4 exit |
| 5 | Parallel lens rows, split export tail | export wall time; keep if ≥ 5 %; A/B passes | `docs/spikes.md` | Phase 2 exit |
| 6 | `look auto` loads once | ≥ 3× on that command; A/B passes (exact tier) | `docs/spikes.md` | Phase 2 exit |
| 7 | Release profile LTO, one codegen unit | keep if ≥ 5 %; A/B passes | `docs/spikes.md` | Phase 2 exit |
| 8 | Skip work that cannot change a pixel | only if timers show the stage matters; A/B passes | `docs/spikes.md` | Phase 2 exit |
| 9 | Lookup tables for sRGB encode and tone curve | estimated 3–5× on the main pass; sweep and invisible check pass | `docs/spikes.md` | Phase 2 exit |
| 10 | One composed geometry resample | saves one full pass; owner judges the look | `docs/spikes.md` | Phase 2 exit |
| 11 | Faster JPEG encode on Apple Silicon | estimated 3–6× on encode; decoded difference ≤ 1 | `docs/spikes.md` | Phase 2 exit, inside the one bump, if S08 §7 adopts the encoder by then; otherwise dropped unless the owner accepts a second bump |
| 12 | One baked 3D table, preview only | CPU fallback slider step | `docs/spikes.md` | Phase 3 exit |

Items 9–10, and 11 if adopted (S08 §7), ship with the float-geometry change under one `PIPELINE_VERSION` bump and one re-bless. The "visible but small" tier (blueprint §3.6c): nothing is planned; if a candidate appears, it needs a "Faster processing" off-by-default test plus a manual look check.

### 3.6 Fixtures (photos are never committed)

| Fixture | Made by | Committed |
|---|---|---|
| `crates/core/tests/golden/*.png` (41 today: 19 `preset-*`, 22 `slider-*`) | `RAWFLOW_BLESS=1 cargo test -p rawflow-core --test golden` after an intended look change | yes |
| New goldens (S02 §3.12: `curve_luma`, `curve_luma_lift`, `curve_rgb`, `flip_h`, `flip_v`, `wb_pick`, `tone_limit`, `blown_as_shot`, `blown_tungsten`, `nonraw_<edit>`, `nr_luma`, `nr_color`, `sharpen`, `sharpen_masking`; S06: one per new preset) | same command; blessed in Phase 2 after the owner's contact sheet, in Phase 5 after preset approval | yes |
| `crates/core/tests/golden/v1-hashes.json` | one-off recorder run on the unmodified v1 build (first task of Phase 1): BLAKE3 of every old golden render, every S01 migration fixture render, and v1 `apply_geometry` of `chart` (rotate 90; crop `[0.25,0.25,0.5,0.5]`). Never regenerated | yes |
| `edit-p1-flat.json`, `edit-v1-full.json`, the `{}` document (S01-A7, A8) | written by hand from the v1 format; folder `crates/core/tests/fixtures/` (§7 item 1) | yes |
| v1 index files for S01-A22, A25, A26, A36 | built in a temp dir at run time through the v1 index code; their BLAKE3 is taken in the test | no |
| `detail_chart` (S02 §3.12) | built in `golden.rs` from the LCG in S02 | no (code) |
| `crates/core/tests/bad-presets/*.json` (11) | by hand; used by `presets validate` tests | yes |
| Schema-1 preset fixture (S06-A5, A52) | the 19 `presets/*.json` plus one hand-written file with every `adjust` field | yes |
| Zips, QR PNG/JPEG, truncated JPEG, HEIC stub, 0-byte ARW (S02-A36, S04-A35, S06-A28–A42, A67–A68) | built in the test from bytes or by `to_qr_png`; folders are temp dirs | no |
| Fake rclone script (S07-A24) and the `local` remote (S07) | written to a temp dir by the test, as `backup.rs` does | no |
| Sample photos | owner's disks; read-only; writes go to a temp copy | never |
| `docs/spikes.md` numbers | by hand, from the owner's Mac runs | yes |

## 4. Failure modes

A skip is never silent. `skip(kind, reason)` prints `SKIP <kind>: <reason>` to stderr, appends the line to `target/test-skips/<binary>.log` (each test binary truncates its own log at process start) and returns; the test returns early. With `RAWFLOW_NO_SKIP=1`, `skip` panics; the phase-exit run on the owner's Mac sets it. A skip kind that is not in the table panics. GPU cases are split (§2.6), so a skip never hides a CPU half.

| Missing | Suites hit | What happens | CI |
|---|---|---|---|
| Sample set (`RAWFLOW_SAMPLES` unset or folder absent) | `samples.rs`, S02-A23, S02-A48 truncated ARW, invisible check on real photos | skip `samples`. A path under `/Volumes/Sony A6100` is an error, not a skip | skip allowed; the owner's Mac run must have none |
| `RAWFLOW_SAMPLES_SEP` | cull and auto-look regression | skip `samples-sep` | skip allowed; none on the owner's Mac |
| GPU adapter | `parity.rs`, `fp_preview.rs` (S03-A20), GPU halves of S02-A1/A3/A34/A55, S03-A1/A3/A10/A13/A16–A18/A27/A35, S08-A29 | skip `gpu`; the CPU halves still run | skip allowed; none on the owner's Mac |
| rclone | `sync.rs`, `fp_sync.rs`, `backup.rs` | skip `rclone` locally; with `CI` set, panic (as `backup.rs` does today); CI installs it | **fails CI** |
| Model file (`clip`, subject) | S02-A20 | skip `model`. S03-A40 runs: it assumes no model | skip allowed; none on the owner's Mac |
| Network | all suites | none needs the network; S09-A31 is manual | not applicable |
| Small volume (S08-A27) | `export.rs` | if the test cannot make a size-limited volume it fails, not skips | fails |
| Build time (A/B harness) | S11-A9 | runs at phase exit on the owner's Mac; CI skips with `skip("slow", …)` | skip allowed; none on the owner's Mac |

Rule: no case with a row in §3.3 may be skipped on both CI and the owner's Mac.

## 5. Acceptance cases

| Id | Case |
|---|---|
| S11-A1 | Feature off: the check builds the CLI without the feature, runs `strings` on the binary and finds no failpoint name of §3.4; the build with `--features failpoints` holds them. |
| S11-A2 | Feature on, no action set: a probe function with `failpoint!("probe.a")` returns as without the macro; an unset or empty `RAWFLOW_FAILPOINTS` changes nothing. |
| S11-A3 | `Action::Error` at `probe.a` makes the probe return its error; `probe.b` in the same function is not affected. `Action::Panic` panics at `probe.a` only. |
| S11-A4 | `Action::Call` runs its closure once per hit; a `Send + Sync` closure sets a flag the test reads. `Action::Count` adds 1 per hit across 4 threads and reads exactly the hit total. |
| S11-A5 | `kill_rerun` with `probe.a=abort`: the child ends by signal SIGABRT at that point; a file written before the point exists in the temp dir, one written after does not; the child ran no setup and asserted nothing; a re-run without the variable completes. |
| S11-A6 | `probe.a=abort@3` lets two hits pass and aborts on the third. |
| S11-A7 | Counted abort: 4 threads hit `probe.a` in a loop that writes one file per pass, `abort@5`: after the abort exactly 4 files exist, on 20 repeats. |
| S11-A8 | A test in a non-`fp_` binary never sees an action set in an `fp_` binary (run together); two `fp_` tests in one binary run one after the other (a holder counter never above 1). After a `Guard` drops, also when its test panics, no action is set and the next test takes the guard without a poison error. |
| S11-A9 | `tools/ab-compare.sh HEAD HEAD <dir of 3 generated PNGs>` exits 0 and reports 3 files equal at each of the four settings and 1 thread against default within the new ref. Owner's Mac only (§4). |
| S11-A10 | A one-byte change in one output file (`tools/ab-compare.sh --compare <dir-a> <dir-b>`) makes the harness exit non-zero and name that file; with the byte restored it exits 0. A change visible only at `RAYON_NUM_THREADS=1` is flagged. |
| S11-A11 | `invisible_check` returns a failure naming the pixel and channel for two `Frame32` images differing by 2/255 in one channel, and passes a pair differing by 1/255 everywhere. |
| S11-A12 | `sweep` of every f32 bit pattern in the encode range: a table with error 1/300 after encoding fails (bound 1/4096); a 4096-entry table with interpolation passes and prints its measured maximum. A lookup that passes the sweep but differs by 2/255 in an image fails `invisible_check`. |
| S11-A13 | `invisible_check` runs the goldens' `develop` frames (`Frame32`, in memory) with `render::exact_math` on and off in the same build; no file from an older build is read. |
| S11-A14 | `cases` on a temp sheet with row `\| S99-A1 \|` and no test or §5a row, phase ≤ `exited_phase`, returns `S99-A1`; with a test `s99_a1_x` it returns none; with that test `#[ignore]` it returns it again; `s99_a1_` does not satisfy `S99-A10`; an app title `S99-A1 …` satisfies it. |
| S11-A15 | `cases` returns an id cited in text with no row and an id missing from §3.3, and ignores ids whose phase is above `exited_phase`. |
| S11-A16 | `skip("gpu","no adapter")` prints `SKIP gpu: no adapter` to stderr and adds the line to `target/test-skips/<binary>.log`, which the binary truncates at start; with `RAWFLOW_NO_SKIP=1` it panics; `skip("rclone", …)` panics when `CI` is set; an unknown kind panics. |
| S11-A17 | With `RAWFLOW_SAMPLES` unset every `samples.rs` test prints its skip notice; set to a path under `/Volumes/Sony A6100`, `samples_dir()` returns an error; after the tests run, every file under the sample set has the same BLAKE3 and the file list is unchanged. |
| S11-A18 | `RAWFLOW_TIMINGS=1` makes `render` of the chart print exactly the stages `decode`, `scene_linear`, `tone`, `display`, `geometry`, `resize`, `quantize`, `encode` in that order, one JSON line each with `stage`, `ms` and `photo`; unset, it prints none. |

### 5a. Manual cases

The tester is the owner unless stated. Each row is checked off in `docs/v2/REVIEW-CHECKLIST.md`. A row that a real-window driver (S09 Q12) can automate moves into a test and out of this table.

| Case | Phase | The tester does | The tester sees |
|---|---|---|---|
| S02-A52 and each new op | 2 | Opens the contact sheet per new op and the straighten before/after | The look matches the intent; approves or names the op to fix |
| Preview against export (no id) | 1 | Opens the golden chart at `Fit`; exports the same document; compares both on screen at 100 % | Same colours and edges; no resampling blur |
| S03-A28 | 1 | Runs the slice on real photos on the owner's Mac; reads the p95 of each S03 §3.5 latency budget | Numbers in `docs/spikes.md` beside K1, as measured |
| Gates 1–12 | 1–4 | Runs §3.5 on the owner's Mac | Each target met, or the measured number recorded |
| Phase 3 exit | 3 | Owner and two people new to RAW editors each do five tasks: open a folder, fix a dark photo, apply and adjust a preset, crop, export | Each finishes without help; time and stumbles written down |
| Phase 3 exit (owner) | 3 | Edits 20 real photos without the CLI | Defects listed in `docs/v2/REVIEW-CHECKLIST.md` |
| S06-A44 | 5 | Opens a credit view with an `https://` link and one with `javascript:` | `https` is clickable and asks before opening; the other is plain text |
| S06-A46 | 5 | With a network monitor running, opens the Community tab | "Community — coming soon"; no outgoing connection |
| S06-A47 | 5 | Opens each of the 58 presets on a test photo | Each look is approved; "Red Filter Sky" is a red filter in mono |
| Phase 5 exit | 5 | Shares a preset by code from one Mac and imports it on another | Both rendered goldens have the same hash |
| S07 real cloud | 6 | Sets up a real Google Drive and a real OneDrive Personal account; runs S07-A1, A2, A3, A12–A14, A17, A21 | The results of those cases hold; nothing is deleted without a confirm |
| S07-A8, S07-A27 | 6 | Edits one photo offline on two real Macs, syncs both twice; copies `library.db` to the second Mac | Both edits survive (one as a loser entry); after both Macs sync, the two libraries have different device ids |
| S09-A25 | 3 | Starts the app twice; drags the window smaller | One process, first window focused; no smaller than 1100 × 700 |
| S09-A27, S09-A29 | 3 | In the built app opens the test page; opens a thumbnail and an original's path | CSP violations reported, no script runs; thumbnail loads, original refused |
| S09-A42 | 3 | Starts an export of 100 photos and quits | Closes within 10 s; no `.rawflow-tmp` left in the destination; the next `Pending` plan holds only the unwritten photos |
| S09-A43 | 6 | Starts `sync_setup`, waits at the browser sign-in, then cancels | Job cancelled; no rclone process left; no remote saved |
| S09-A31 | 3 | Starts the app with the network off; then, with a network monitor and sync off, does open folder → edit → export | The app starts to the Library workspace; no outgoing connection |
| S10-A19 | 3 | Sets Dark, restarts the built app | No flash of the wrong theme before first paint |
| S10-A39 | 3 | Tabs through Edit in the real window from the top bar | Order and 2 px focus ring as in S10-A39 |
| S10-A40 | 3 | Runs `python3 design/check_contrast.py` in each of the four theme modes and checks the UI | Passes; body text ≥ 4.5:1 (7:1 High contrast); every status is icon + text |
| S10-A41 | 4 | Scrolls a 1,000-photo folder top to bottom in 5 s on the owner's Mac | No frame longer than the refresh interval; rate and frame times recorded |
| S10-A64 | 5.5 (N1) | In the real `Rawflow.app`, switches between Look and Fine-tune; picks a card; changes Strength; resets a control; opens a split hue with no own saturation and a black and white preset; looks at the tone curve; undoes and runs Auto | A card pick stays on Look; ticks move with Strength; Reset returns to the tick; the split hue is disabled ("From the preset") and black and white is locked; the preset curve is a dashed line under the photo's; undo and Auto update the totals; the owner judges the look |
| S10-A68 | 5.5 (N1) | In the real `Rawflow.app`, drags the crop frame, each edge and each corner; picks a ratio, uses Swap and Lock; turns the level joystick with the mouse and the keys (← → 0.1, ⇧ 1.0), resets it by double-click and Backspace | The frame follows the pointer; a ratio fits the largest frame centred in the old one and turns Lock on; Swap turns the ratio around (not for Original and 1:1); a locked ratio does not drift; while cropping and levelling the whole turned picture shows and the area outside the kept frame is faded; the owner judges the look |
| S12-A17 | 3 | Runs the S12-A17 step in the built app | Both panes fill within 1 s |
| S14-A21 | 5.5 (N1) | In the real `Rawflow.app`, in every appearance, looks at the photo surround, the floating action bar and the chrome | No glass, material, blur, tint or shadow on or around the photo or the action bar; glass only behind the icon-only tool rail; no text on glass |
| S14-A22 | 5.5 (N1) | Takes screenshots of the release `Rawflow.app` in each S14 §2.14 state, in the default theme and in high contrast | The owner judges the look and approves or names the fix |
| S14-A23 | 5.5 (N1) | Runs the `Rawflow --perf` sweep on an idle Mac | slider→pixels, handoff, copy-out, serve start, load average, thermal state and ring-file disk writes recorded as measured in `docs/spikes.md` and STATE, with a feel verdict beside the Tauri app |
| S14-A24 | 5.5 (N1) | Builds `Rawflow.app` with `mac/scripts/bundle.sh`, launches it from Finder with a temp `RAWFLOW_DATA_DIR`, opens a sample photo, changes Exposure, commits, undoes, redoes, quits and relaunches | Two history entries, the initial one and the edit, with the cursor on the edit (S14-A24); the last state is there after relaunch |
| S14-A38 | 5.5 (N1) | In the release `Rawflow.app`: VoiceOver on, then Full Keyboard Access on, then Reduce motion, Reduce transparency and Increase contrast on | Every Edit control read with label and value; commit and undo announced; Tab order and 2 px ring as S14 §2.13 item 4; sliders step by `step` and ⇧ by 10; nothing animates; the rail is solid; high contrast applies |
| S09-A35 and Phase 7 exit | 7 | Opens the app bundle; on a Mac that never ran rawflow opens the downloaded `.dmg`, runs `spctl --assess` and `stapler validate`; installs by double-click and runs the Phase 1 slice (open folder → edit → export) | rclone is inside the bundle; no "unidentified developer" warning; both commands pass; slice completes |

## 6. Non-goals

Fuzzing campaigns; cross-platform CI (macOS only, as v1); benchmark numbers as CI gates; judging looks by machine (the owner judges renders); a coverage percentage.

## 7. Open questions

Decided by the orchestrator (2026-12-07):
1. Fixtures live in `crates/core/tests/fixtures/` (S01's `edit-p1-flat.json`, `edit-v1-full.json` and the rest).
2. The compare step is `tools/ab-compare.sh --compare <dir-a> <dir-b>` (S11-A10).
3. Cull and auto-look regression on the `-sep` set: the first task of Phase 1 records, from the v1 build, how many of
   the 124 photos agree with the owner's three review files (cull pick/reject; look choice) in `docs/spikes.md`.
   Later runs fail when agreement drops by more than 1 photo on either count.
4. S08-A46–A53 (16-bit output, ICC) are Phase 2, with the float-geometry change and the one `PIPELINE_VERSION`
   bump (blueprint §3.6a, §3.6c). S08-A54 (Enlarge hook) is Phase 7.
5. The app crate is `app/src-tauri/` (S09 §2.1); its failpoint tests are `app/src-tauri/tests/fp_*.rs`.
6. Failpoint names marked "S11" in §3.4 are the names; the owning sheets use them as written here.
7. S04 no longer cites an A41 case (item 8 now cites A16 and A52).

Still open:
8. S09 Q12 (end-to-end driver), resolved in Phase 1; §5a rows move to tests if a driver exists.
