# rawflow v2 — Phase 1 plan (orchestrator, 2026-12-08)

Scope: blueprint §5 Phase 1 row and §7 "Thin-slice acceptance"; S11 §3.3 rows with Phase 1. Gates: ENGINEERING §1.
Builds: `CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow-target[/<cluster>]`. Nothing is committed by this session.

## Done by the orchestrator (before any worker)

| Item | Files |
|---|---|
| T1 v1 byte reference (S02 §3.12): 103 BLAKE3 hashes from the unmodified v1 core at ff0457b (goldens, 3 S01 fixture docs × every bundled preset + a grain+split fixture preset, 2 `apply_geometry` cases); same at 1 thread and in debug; test `s02_a2_v1_hashes_exact` | `crates/core/tests/golden/v1-hashes.json`, `tests/fixtures/{edit-p1-flat,edit-empty,edit-v1-full,preset-grain-split}.json`, `tests/golden.rs` |
| v1 CLI binary kept for the S11 §7.3 cull/look baseline | `/Volumes/ExtSSD/rawflow-v1-bin/rawflow` (outside git) |
| Owner cluster: core features `gpu` (default; wgpu, pollster, bytemuck), `ts` (ts-rs 12), `failpoints`; CLI forwards `failpoints` | `crates/core/Cargo.toml`, `crates/cli/Cargo.toml`, `Cargo.lock` |
| Failpoint module and `failpoint!` macro (S11 §2.2–2.3) | `crates/core/src/failpoint.rs`, `lib.rs` |
| Test helpers `skip`, `skip_log`, `samples_dir` (S11 §4) | `crates/core/tests/common/mod.rs` |
| Module stubs so workers never share `lib.rs` | `preview`, `edit`, `library`, `export` |

## Lanes and clusters

At most 3 workers at once. Two core workers may run together on disjoint files of `rawflow-core`, each with its own
target dir; a build error in a file the worker does not own is retried, then reported, never fixed.

| # | Cluster | Tier | Owns | Depends on | Checks |
|---|---|---|---|---|---|
| A | Preview engine: `render::decode`/`Linear`/`RenderError`, `develop` + `scale`, `develop_region`, `preview` (CPU + WGSL port of the whole v1 stage 2–4 chain, latest-wins, memory, drag mode, embedded first frame), S03 Phase 1 cases | opus | `render.rs`, `preview/**`, `tests/preview.rs`, `tests/parity.rs`, `tests/fp_preview.rs` | — (`_doc` forms after B's `edit::to_v1`) | golden + `s02_a2` (protected), preview, parity, fp_preview, clippy both builds + no-panic lints |
| B | Edit doc v2 (S01 §3.1–3.3), `Library` subset (S01 §3.4–3.5, S04 §3.1–3.2) and `export` subset (S08) as far as S09-A34 and the slice need | sonnet | `edit.rs`, `library.rs`, `export.rs`, `tests/edit_model.rs`, `tests/library.rs`, `tests/export.rs` | — | its tests, golden protected, clippy |
| S | Spikes: S11 §7.3 v1 cull/look baseline, K3 remaining, K6 upscale models; K4/K5 written up as owner tasks | sonnet | `spikes/**` (own workspace), `docs/spikes.md` | — | spike builds; numbers in `docs/spikes.md` |
| C | S11 mechanisms: `kill_rerun`, `invisible_check`, `sweep`, `tools/ab-compare.sh`, `cases.rs`, `mechanisms.rs`, `fp_mechanisms.rs`, `samples.rs` | sonnet | those files, `tests/common/mod.rs` (additions) | A or B finished (lane) | S11-A1–A8, A10–A12, A14–A17 |
| D | App crate `app/src-tauri` (S09): commands, jobs, events, raw frames, `ts-rs` bindings, capabilities/CSP, `commands.rs` (S09-A1–A3, A8, A17, A34); Vite/React/Tailwind/Vitest scaffold and `package.json` | sonnet | `app/src-tauri/**`, `app/package.json`, app config, workspace member | A, B | cargo tests of the app crate, bindings check, `npm run typecheck && npm run lint` |
| E | UI per wireframe `design/wireframes/v2-edit-library.html`: Library filmstrip, Edit with Exposure and live preview canvas, export one JPEG; in-app latency readout; component tests (S03-A11, A15, A26 + UI clauses of A12, A14, A30–A32) | sonnet | `app/src/**` except `bindings/` | D | `npm run typecheck && npm run lint && npm test` |

Reviewer (`rawflow-reviewer`) after every core or sonnet cluster's verdict, and on the orchestrator's own core code.

## Deliberate Phase 1 limits (logged in STATE)

- Rendering of the new v2 ops (curve, sharpen, NR, `wb_preset`, `wb_pick`, flips, `optics.distortion` false) lands with
  S02 in Phase 2. Phase 1 renders a v2 document through the v1 pipeline (`edit::to_v1`); those fields are parsed,
  validated and stored but not yet drawn.
- Float stage 5 and the `PIPELINE_VERSION` 4 bump are Phase 2; the preview applies v1 geometry to its 8-bit frame on both backends.
- Export settings beyond JPEG q90 with `{name}` and `scope` are Phase 2 (S08 cases keep their phases).

## Status at the SAFE POINT (2026-12-08)

All clusters (S, A, B1, B2, C, D, E) done in two rounds each, each reviewed by `rawflow-reviewer` after its verdict;
Round-2 fixes were checked by tests, not a second full review (B2's no-clobber fix had a focused re-review, which found one more blocker, fixed and tested; STATE entry 31). Every ENGINEERING §1 gate passes (list in `docs/v2/STATE.md`, "Phase 1 build").
Open items are the owner tasks and known gaps in STATE.md; `exited_phase` stays 0 until the owner has run the slice.
