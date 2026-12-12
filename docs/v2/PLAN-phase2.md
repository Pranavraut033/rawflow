# rawflow v2 — Phase 2 plan (orchestrator, 2026-12-08)

Scope: blueprint §5 Phase 2 row, §3.6c items 5–11; S11 §3.3 rows with Phase 2 (139 ids unhomed at start, listed by
`cargo test -p rawflow-core --test cases -- --ignored --nocapture`, now `cases_dry_run_phase2`). Gates: ENGINEERING §1.
Builds: `CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target[/<cluster>]`. Nothing is committed by this session.

## Done by the orchestrator (before any worker)

| Item | Where |
|---|---|
| Baseline release CLI of the untouched tree (exact-tier reference; `ab-compare.sh --compare` needs it because nothing is committed) | `/Volumes/ExtSSD/rawflow/p2-baseline/rawflow` (outside git) |
| T1 per-stage timers, `RAWFLOW_TIMINGS=1` (S11 §3.1); stages 2 and 3 run as two passes only while timing (same bytes) | `render.rs` (`timing` module) |
| T2 `export --jobs 1..8` sweep on a temp copy of `-sep` (124 ARW), baseline vs timers-off vs timers-on byte compare | `docs/spikes.md` "Phase 2 task one"; data `/Volumes/ExtSSD/rawflow/p2-sweep/` |
| T3 before-numbers for exact-tier items with no worker running: `look auto` (item 6), LTO release profile (item 7), encode alone (item 11) | `docs/spikes.md`; `Cargo.toml` `[profile.release]` only if ≥ 5 % and byte-equal |
| S02-A4 reference: `edit_hash` of each S01 fixture at `PIPELINE_VERSION` 3, recorded before any pipeline change | value handed to P1's brief |
| Research: CCT coefficients against US 7024034 B2 and Wikipedia (one digit wrong in S02: x term `0.2343589e6` → `0.2343580e6`); CC0 RAW samples of 4+ makers (raw.pixls.us); sRGB ICC (Compact-ICC-Profiles `sRGB-v2-micro.icc`, CC0) | STATE entries; files outside git |
| Shared surface pre-made so no two workers share a file: new `Params` fields, `Geometry.flip_h/flip_v`, `geometry` module stub with fixed signatures | `look.rs`, `geometry.rs`, `lib.rs` |

## Lanes and clusters

At most 3 workers at once, disjoint files, each with its own target dir. A dependent cluster starts after its
prerequisite's checks pass. Tier per blueprint §6.1: sonnet for core code with judgment; haiku only for fixed patterns.

| # | Cluster | Tier | Owns | Cases | Depends on |
|---|---|---|---|---|---|
| L | S01 library: history (commit/undo/redo/restore/snapshot/reset, bound 200, pins), revisions + `vv_*`, offline, `migrate_v1` (copy-then-read, `migration_sources`, unreadable rows), `resolve_photo` and `ensure_hashed` for a known path, library open errors; no-panic lints on `index.rs` | sonnet | `library.rs`, new `migrate.rs`, `index.rs`, `tests/edit_model.rs`, `tests/migrate.rs`, `tests/fp_migrate.rs` | S01-A1, A2, A13–A27, A29–A32, A35, A36 | T2 done (no build during the sweep) |
| P1 | S02 stages 1–4: `resolve` for v2 documents (S01 §3.3, replaces `edit::to_v1` in the render path), non-RAW rules + `RenderInfo.ignored`, `wb_preset` (CCT, coefficients, `has_matrix`), `pick_white`, `nr`, `curve`, `sharpen`, clamps, LUT tables + `render::exact_math`, `frame`; no-panic lints on its files | sonnet | `render.rs`, `look.rs`, `edit.rs` (resolve/`to_v1` only), `tests/pipeline.rs`, `tests/decode.rs`, `tests/golden.rs`, `tests/samples.rs`, goldens | S01-A11, A12; S02-A3–A9, A11–A32, A36–A39, A42–A50; S11-A13, A18 | T2 |
| P2 | S02 stage 5 as a library: `geometry::output_to_source`, `view_to_source`, one bilinear resample of `Frame32` in parallel rows, flips, float resize; lens as a mapping; no-panic lints on `lens.rs` | sonnet | new `geometry.rs`, `lens.rs`, `tests/geometry.rs` | S02-A40, A41; unit parts of A33 | T2 |
| W | Stage-5 wiring (second brief to the P1 worker): `frame`/`render` use `geometry`, `PIPELINE_VERSION` 3→4 (all look changes in one bump), flip goldens, re-bless of straighten/lens goldens with old-vs-new numbers | sonnet | P1's files + `index.rs` constant (after L) | S02-A2 kept, A10, A33, A51–A54 | P1, P2, L |
| X | S08 export: settings, plan/run per S08 §2, name tokens, metadata via new `exif::read`, 16-bit TIFF/PNG, ICC, lock, repair, disk full, stale plan; `exif.rs` lints | sonnet | `export.rs`, `exif.rs`, `tests/export.rs`, `tests/fp_export.rs`, `crates/core/assets/` | S08-A1–A31, A33–A50, A52, A53 (CLI clauses of A32/A51 go to C) | W (needs `frame`) |
| N | No-panic lints on the untouched v1 modules (ENGINEERING §1: "brought under it in Phase 2"), behaviour unchanged | sonnet | `card.rs`, `cull.rs`, `faces.rs`, `freecard.rs`, `lut.rs`, `presets.rs`, `scene.rs`, `shoot.rs`, `subject.rs`, `tiff.rs` | — (existing tests + byte compare) | P1 started (render reads `lut`/`subject` but does not edit them) |
| G | GPU: shaders for `nr`, `curve`, `sharpen`, flips and the float geometry chain; `wb_preset` re-decode in sessions; parity | sonnet | `preview.rs`, `preview/**`, `tests/parity.rs`, `tests/preview.rs` | S02-A1, A34, A35, A55; S03-A8, A27, A37 | W |
| C | CLI on `Library` (S01 §2.13): `photo *`, `edit snapshot|reset|undo|redo|history|restore`, `library *` (entry 29), export flags (S08 §3.5), backup/free-card read the reject flag through `Library` (S01-A37), `look auto` loads presets once (§3.6c item 6); lints on `auto.rs`, `backup.rs` | sonnet | `crates/cli/src/main.rs`, `crates/cli/tests/cli.rs`, `backup.rs`, `auto.rs` | S01-A34, A37, A38; S08-A32, A51 | L, X |

Orchestrator after the clusters: S11-A9 (`ab-compare.sh` on the owner's Mac), multi-maker decode check, contact sheets
(`/Volumes/ExtSSD/rawflow/spikes/phase2-contact/`), §3.6c measurements (items 5, 8–11 after), STATE entries, gates.

Waves: 1 = T (alone, timing) · 2 = L, P1, P2 · 3 = W, X, N · 4 = G, C. Reviewer (`rawflow-reviewer`) after every
cluster's verdict; one fix-up round to the same worker, then escalate.

## Rules every brief carries

- ENGINEERING.md is lent; the cluster's spec sheet sections are named by line.
- Photos: only temp copies of `/Volumes/ExtSSD/rawflow/samples*`; never `/Volumes/Sony A6100`.
- No new dependency (none is needed: `image` already has png and tiff). No edits to `Cargo.toml`/`Cargo.lock`.
- A test that needs the sample set calls `samples_dir()` and `skip`; with `RAWFLOW_NO_SKIP=1` nothing may skip.
- Test names start with the case id (`s02_a28_…`); `cases` reads function names, not files.
