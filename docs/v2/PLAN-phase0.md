# v2 Phase 0 plan — spec sheets and two spikes

> Intended path: `.claude/plans/v2-phase0.md`. This session shares the folder and may not write
> under `.claude/`, so the file is here; the owner or the top session can move it unchanged.

Source: `docs/v2/BLUEPRINT.md` §5 (Phase 0 row) and §6.2. Status lives in `docs/v2/STATE.md`.
Nothing here writes v2 product code, scaffolds `app/` or commits.

## Rules for every cluster

- Sheet template: Purpose · Behaviour · Data and API contract (type, range, default, neutral,
  version) · Failure modes (what the user sees, what state is left) · Acceptance cases with ids
  (`S03-A7`) · Non-goals · Open questions with owner. At most 250 lines.
- Per sheet: orchestrator writes the contract skeleton into the brief → worker drafts →
  `rawflow-reviewer` → one fix-up round → owner signs. A worker never chooses a type, rule or
  name; a gap is marked `OPEN` and the orchestrator decides.
- Lend to every sheet brief: `docs/ENGINEERING.md`, the blueprint sections named below, the
  signed sheets it depends on. Workers commit nothing.
- At most 2–3 workers at once, on disjoint files. A wave starts only when its dependencies are
  signed (sheets) or reported (spikes).
- Machine checks for a sheet (the `checks` of its brief), with `NN` the sheet number:
  - `test $(wc -l < docs/v2/specs/SNN-*.md) -le 250`
  - `grep -c 'SNN-A[0-9]' docs/v2/specs/SNN-*.md` is above zero
  - the seven template headings are present
  - `! grep -nE 'TBD|probably' docs/v2/specs/SNN-*.md`
  - `git diff --quiet -- crates/ presets/ Cargo.toml Cargo.lock && test ! -e app`

## Clusters

| Wave | Cluster | Tier | Files owned | Lend (blueprint §) | Depends on | Extra checks |
|---|---|---|---|---|---|---|
| 1 | S01 Edit model, storage, schema v2 | orchestrator | `docs/v2/specs/S01-edit-model.md` | — | — | reviewer: no blocker |
| 1 | K1, K2 spikes | sonnet | `spikes/**` (results in `spikes/out/*.json`); the orchestrator transcribes into `docs/spikes.md` | §3.6 | — | results files have every key, n = 100; no change outside `spikes/` |
| 2 | S02 Pipeline v2 (op maths for CPU and shader, order, colour spaces, goldens, parity tolerance) | opus | `docs/v2/specs/S02-pipeline.md` | §3.1, §3.6; `crates/core/src/render.rs` header; K1 section of `docs/spikes.md` | S01 signed, K1 | every op of S01 has a maths section |
| 2 | S04 Library and index (formats, folders, ratings, filters, thumbnails, DB migrations) | sonnet | `docs/v2/specs/S04-library.md` | §3.1 Library row, §3.3 rule 8 | S01 signed | table names match S01 |
| 2 | S07 Sync (data model, merge rules, tombstones, auth, verification, failure modes) | orchestrator | `docs/v2/specs/S07-sync.md` | §3.4 | S01 signed | reviewer: no blocker |
| 3 | S03 Preview engine (GPU path, CPU fallback, caches, latency budget, histogram) | opus | `docs/v2/specs/S03-preview.md` | §3.6; K1 and K2 sections | S02, K1, K2 | latency budget cites the measured K1/K2 numbers |
| 3 | S05 Editing workflow (undo/redo, copy/paste picker, batch apply, snapshots) | sonnet | `docs/v2/specs/S05-workflow.md` | §3.1 Editing workflow row, §3.3 rule 5 | S01 | history terms match S01 |
| 3 | S06 Presets (schema v2, catalogue of 50+, share file/code/QR, lineage, validation) | sonnet | `docs/v2/specs/S06-presets.md` | §3.5; `docs/preset-schema.md`; research §3 | S01, S02 | preset body matches S01 |
| 4 | S08 Export | sonnet | `docs/v2/specs/S08-export.md` | §3.1 Export row | S02 | — |
| 4 | S09 App shell and IPC (Tauri commands, typed contracts, errors, state, UI stack) | opus | `docs/v2/specs/S09-app-shell.md` | §3.2, §4; `docs/ENGINEERING.md` §3 | S03–S07 | every error code of S01–S08 appears |
| 4 | S11 Test strategy (maps `docs/ENGINEERING.md` §4 to suites and fixtures) | sonnet | `docs/v2/specs/S11-tests.md` | `docs/ENGINEERING.md` §4 | S01–S09 | every acceptance id of S01–S09 maps to a suite |
| 5 | S10 Views (states and wireframe briefs) | sonnet | `docs/v2/specs/S10-views.md` | §3.2; `design/HANDOVER.md` | S09 | wireframes are drawn by the orchestrator and approved by the owner |
| 5 | S12 Guidance and extras (guided mode, explained auto, N-tier items) | sonnet | `docs/v2/specs/S12-guidance.md` | §3.1 Guidance row; research §5 | S10 | — |
| 6 | Cross-sheet consistency pass (names, types, versions, error codes) | orchestrator + `rawflow-reviewer` | none (findings only) | — | all sheets | no contradiction left |

## Gates between waves

1. **Sign-off rule (blueprint §7, owner 2026-12-07):** no stopping for owner sign-off. A sheet is accepted after
   `rawflow-reviewer` reports no blocker and one fix-up round; majors left after that round are fixed by the
   orchestrator. Owner decisions take the proposed default and are logged in `docs/v2/STATE.md`.
2. K1's GPU path met the target, so S02 and S03 proceed. S05 depends only on S01 and runs in wave 2.
3. **Phase 0 exit:** K1/K2 numbers in `docs/spikes.md` as measured; consistency pass clean; the
   blueprint's verified/assumed table has no Unknown that blocks Phase 1; appetite stated by the owner.

## Spike briefs (wave 1, one sonnet worker)

- **K1** `spikes/src/bin/k1.rs`: exposure → bilateral noise reduction (5×5) → unsharp mask
  (Gaussian sigma 1, 7 taps) → tone-curve LUT → sRGB, once in Rust + rayon and once as `wgpu`
  shaders with the same maths. 100 exposure steps at 1600×1067, full chain per step, no stage
  caching. Reports min/median/p95/max per step for CPU, GPU render only and GPU render + readback,
  and the max per-channel 8-bit difference GPU vs CPU. Target (GPU): p95 ≤ 50 ms. Synthetic input
  by default; a real photo when `RAWFLOW_SAMPLES` is set.
- **K2** `spikes/k2/` (own Tauri 2 crate, static HTML, no npm): (a) a `wgpu` surface on the Tauri
  window under a transparent webview; (b) a 1600×1067 RGBA buffer to a webview canvas, by raw IPC
  response and by custom protocol. The worker reports mechanical facts; whether the surface is
  visible under the UI is for the owner to see (`surface-hold` mode).
