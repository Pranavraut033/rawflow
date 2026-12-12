# rawflow v2 — Phase 3 plan (Editor; Opus planner, lean run, 2026-12-08)

Scope: BLUEPRINT §5 row 3. `cases_dry_run_phase3` listed **161 unhomed** at start (S03 16, S05 59, S09 30, S10 38,
S12 18). Builds use `CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target/<cluster>`. Gates: `tools/phase-gates.sh`.
(`.claude/plans/` is not writable from a side session, so the plan lives here, as in Phase 0.)

## Hard calls made here (logged in STATE "Decided by default" 62 on)

- **62 Sync, share and upscale clauses wait for their module.** S07 sync (Phase 6), S06 share (Phase 5) and S12
  upscale (Phase 7) are not built. Their clauses inside S09 cases move to the phase that builds the module (S11 table):
  S09-A16 whole → 6, S09-A37 whole → 5; clauses A10 `sync_download_original`, A12 `sync_run` / `upscale_run`, A24
  "uploaded settings/ui.json", A28 `open_external`, A43 `sync_setup` → 6/7/6/5/6. The rest of each case is tested now
  under its id. No stub sync or share code is written (ENGINEERING §2.11).
- **63 Views missing from the approved wireframe** (Start, Export, Settings): the wireframe file says they follow
  later. Drawn here in `design/wireframes/v2-start-export-settings.html`; **owner approved it 2026-12-08**, so the three
  views are built in F3.
- **64 Auto on one photo** (S10 Q6): core `workflow::auto_one(&Library, hash) -> Result<AutoDoc, EditError>`
  (`AutoDoc { doc: EditDoc, reason: String, expect_cursor: Option<u64> }`, writes nothing) and quick command
  `workflow_auto`; the UI commits it with `library_commit`, origin `auto` (S10-A34, S05-A25).
- **65 Presets panel in Phase 3**: `preset_list` returns S06's `PresetEntry` built from the v1 preset loader
  (`builtin` true, `state` Ok); Phase 5 replaces the loader, the type stays.
- **66 One key table**: `app/src/keys.json` (S10 §2.5 as data, written by the orchestrator) is read by the TS key
  handler and, through `include_str!`, by the Rust native menu.
- **67 Dialogs inside Edit** (paste picker, "show details", shortcut overlay, history list) are built from S05/S10
  text as parts of the approved Edit view, with no separate wireframe.
- `before` (S03-A19) is wired by the orchestrator in `preview.rs` after W1 lands `edit::before_doc`.
- `Library` settings live in `crates/core/src/library/settings.rs` (child module; `settings::ensure` is called from
  `open_in`); the orchestrator added that hook so W1 and W2 own disjoint files.

## Clusters

| Id | Tier | Owns (only these) | Cases | Depends |
|---|---|---|---|---|
| W1 workflow core | sonnet + reviewer | `crates/core/src/workflow.rs` (new), `edit.rs`, `library.rs`, `lib.rs`, `failpoint.rs`, `tests/workflow.rs`, `tests/fp_workflow.rs`, `crates/cli/src/main.rs`, `crates/cli/tests/cli.rs` | S05 core halves, `auto_one` | — |
| W2 settings, guidance core, preset list | sonnet + reviewer | `crates/core/src/library/settings.rs`, `auto.rs`, `presets.rs`, `tests/settings.rs`, `tests/guidance.rs` | S09 §3.7 core (A23, A44, A45), S12-A18, A19, `PresetEntry` | — |
| W3 preview core | sonnet + reviewer | `crates/core/src/preview.rs`, `preview/gpu.rs`, `shaders/*`, `tests/preview.rs`, `tests/parity.rs` | S03-A16–A18, A21, A23, A24, A34, A36, A38, A45–A47 | — |
| W4 guidance text | haiku | `app/src/text/**` | S12-A1–A3 | — |
| W5 app commands | sonnet + reviewer | `app/src-tauri/**`, `app/src/bindings/**` | S09 command cases | W1, W2, W3 |
| F1 Edit interactions | sonnet | `app/src/views/Edit.tsx`, `app/src/views/edit/**` except `panel/`, `app/src/keys.ts`, `app/src/state/edit*.ts` | S05 UI, S10 Edit keys and states, S03 UI, S09-A18 | W5 |
| F2 Edit panel, learning mode | sonnet | `app/src/views/edit/panel/**`, `app/src/state/panel*.ts` | S10 adaptive panel, S12-A4–A17 | W4, W5 |
| F3 Shell, Library states, Start/Export/Settings | sonnet | `app/src/App.tsx`, `app/src/state/app.tsx`, `app/src/views/Library.tsx`, `app/src/views/{Start,Export,Settings}.tsx`, `app/src/components/**`, `app/src/App.test.tsx`, `app/index.html`, `app/public/**` | S09 UI start/listener cases, S10 Library states, Start, Export, Settings, global keys | W5; three views need wireframe OK |

At most 3 workers at once: W1, W2, W3 → W4 → W5 → F1, F2, F3. No new dependency planned; `Cargo.toml`, `Cargo.lock`,
`app/package.json` change only through the orchestrator. Library schema: additive tables only (W2), `schema_version` 1.

## Checks

Rust clusters: fmt; clippy default, `--no-default-features`, `-p rawflow-core --features failpoints,ts` (`-D warnings`);
the cluster's tests. App clusters: `cd app && npm run typecheck && npm run lint && npm test` (W5 also `bindings:check`).

## Exit

`tools/phase-gates.sh` (every ENGINEERING §1 gate with `RAWFLOW_NO_SKIP=1`, one line per gate in
`/Volumes/ExtSSD/rawflow/p3-gates/`), `cases_dry_run_phase3` = 0 unhomed (else the wireframe-blocked ids, reported),
then SAFE POINT steps (a)–(g).
