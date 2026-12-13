# Engineering rules (the quality bar)

Short on purpose: this file is lent to every worker brief. "Bug-free" here means every rule below
is enforced by a machine gate (§1) where one exists, and otherwise by the `rawflow-reviewer` agent
(§5), whose checklist mirrors §2. Rules 2, 10 and 11 are reviewer-enforced; the rest have a gate or a test.

## 1. Definition of done (every change)

A change is done only when all of these pass, and the output is pasted in the report:

| Gate | Command |
|---|---|
| Format | `cargo fmt --all --check` |
| Lint, both builds | `cargo clippy --all-targets -- -D warnings` and the same with `--no-default-features` |
| Tests | `cargo test` |
| No panics in core (v2 code) | `cargo clippy -p rawflow-core -- -D clippy::unwrap_used -D clippy::expect_used -D clippy::indexing_slicing` on new v2 modules; existing v1 modules are brought under it in Phase 2. `crates/api/src/serve/` and `crates/cli/src/serve.rs` carry the same three lints as `#![deny(...)]`, so the lint row covers them (S14 §2.5) |
| Presets | `cargo run -q -p rawflow-cli -- presets validate presets` |
| Themes (UI changes) | `python3 design/check_contrast.py` |
| Frontend (once `app/` exists) | `npm run typecheck && npm run lint && npm test` in `app/` |
| Native macOS app (once `mac/` exists; S14) | `cd mac && swift build -c release && swift test` |
| Generated Swift types (once `mac/` exists; S14) | `mac/tools/gen.sh` then `git diff --exit-code mac/` (no drift from the core's JSON Schema) |
| Schema and serve (once `rawflow serve` exists; S14) | `cargo test -p rawflow-cli --features schema` and `cargo test -p rawflow-api --features serve,failpoints -- --test-threads=1` |

Plus: the spec sheet's acceptance cases for the feature each have a test, named after the case id.

## 2. Rules for core code (Rust)

1. **Spec first.** No behaviour without a spec sheet section. If the sheet is silent or wrong, stop
   and report; do not invent.
2. **Core owns logic.** CLI and app call core functions. No pixel maths, file rules or sync rules in
   `crates/cli`, `crates/api`, `app/` or `mac/`. `crates/api` holds transport only: the command table, job
   plumbing, and the serve envelope and frame ring (S14 §2.1).
3. **No panics on user data.** No `unwrap`/`expect`/indexing on anything read from a file, the
   network, the index or IPC. Return a typed error. `unwrap` is allowed in tests and on values
   proven by the line above.
4. **Typed errors with a stable code.** Each error the UI can show has an enum variant; messages say
   what happened and what the user can do.
5. **Persisted formats are contracts.** Edit docs, presets, sidecars, index tables and CLI JSON carry
   a version. Changing one needs: a version bump or an additive field, a migration, and a test that
   reads a fixture written by the previous version. Never break reading old data.
6. **Originals are immutable.** Nothing writes to a RAW/JPEG original. Deleting is only ever
   plan → verify by hash → human confirm → apply.
7. **Deterministic pixels (CPU reference).** The CPU pipeline is the reference: export, CLI and
   goldens use it. Every op is also implemented as a shader for the GPU preview, and a parity
   test holds the GPU result within the tolerance set in spec sheet S02. GPU output is never
   exported. Same input, edit and version give the same CPU output on every run and
   thread count. Every pipeline op has a golden image and a neutral test (default value changes no
   pixel). Re-bless goldens only for an intended look change, and say so in the commit.
8. **Ranges validated at the boundary.** Every numeric field has a documented range, checked where
   data enters (preset load, `edit set`, IPC, share code). Property-test the validators.
9. **Idempotent and resumable.** Re-running import, export, backup or sync does only what is left.
   Every multi-file operation survives being killed at any point; test it by killing it.
10. **No new dependency without a line in the report**: what it replaces, its licence (must be
    GPL-3.0 compatible), and why std or an existing crate cannot do it.
11. **No speculative code.** No abstraction with one user, no config for a constant, no code "for later".
12. **Unsafe**: none, unless a spec sheet names the block and why. A crate that has such a block denies
    `unsafe_code` at its root and allows it only on that item (S14 §2.5).

## 3. Rules for the apps (Tauri + web UI, and the native macOS app)

The same rules apply to the native SwiftUI app in `mac/` (S14): Swift holds layout, drawing and input only, and
every command type is generated from the core's schema.

1. The UI holds view state only. Truth lives in the core index; the UI re-reads after each command.
2. Every IPC command has a typed request and response generated from, or checked against, the Rust
   types. No stringly-typed payloads.
3. No blocking work on the UI thread; long work reports progress (done/total, failures, cancel).
4. Colours come from `design/themes.json` tokens only. Follow `design/HANDOVER.md` accessibility
   rules: icon + text for status, keyboard for everything, real range inputs, visible focus.
5. Every view state is built and tested: loading, empty, error, partial failure, offline.
6. A view is built only after its wireframe has the owner's OK.

## 4. Tests that must exist

| Kind | For | Where |
|---|---|---|
| Golden image | each pipeline op and each bundled preset | `crates/core/tests/golden.rs` |
| Neutral | each op at its default changes nothing | same |
| GPU parity | each op and each bundled preset: GPU preview vs CPU within the S02 tolerance; skipped with a logged notice when no GPU adapter exists | `crates/core/tests/` |
| Round-trip | every persisted format: write → read equals; old fixture → still reads | `crates/core/tests/` |
| Property | validators, share-code encode/decode, merge rules (commutative, idempotent) | `crates/core/tests/` |
| Kill/resume | import, backup, sync, export | `crates/core/tests/` |
| Refusal | every destructive path refuses when unverified or changed | `crates/core/tests/backup.rs` pattern |
| Component | each UI component state | `app/` |
| End to end | the thin slice: open folder → edit → export | `app/` |

## 5. Review

Every code cluster is read by the `rawflow-reviewer` agent before it is reported done. The reviewer
is read-only and reports findings; the orchestrator decides. Visual output (renders, layout,
presets) is judged by the owner only.

## 6. Reporting

Report what was done, the gate output, what was skipped and why, and anything in the spec that
looked wrong. A failing gate is reported as failing. Measured numbers are reported as measured.
