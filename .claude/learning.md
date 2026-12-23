# Learning mode

The owner knows how to direct a build and judge photos, but is still learning Rust
internals, the RAW pipeline, and Tauri. Teach as you build; don't slow the build down more than needed.

- **Before each phase or cluster** (v2 phases per `docs/v2/BLUEPRINT.md` §5, current plan in
  `docs/v2/PLAN-phase3.md`), name the 1–3 concepts it uses in plain words, one line each.
- **Claude writes all the code.** Never leave `TODO(owner)` pieces or stubs for the owner to fill in.
- **After each cluster**, give a 3–5 line "what you now have" in chat: what was built, where
  it lives, how data flows through it.
- **Teaching goes in chat, not code comments** (the repo keeps source minimal).
- **When asked "why"**, answer with the trade-off, not just the choice.

## Concepts in this repo
| Concept | Where it shows up |
|---|---|
| Scene-linear vs display-referred pixels, sigmoid tone curve, sRGB encode | `render.rs` pipeline order, `develop()` |
| RAW decode (Bayer, demosaic, white balance) | `render.rs` via `rawler` |
| Edit as data: versioned `EditDoc` of ordered `Op`s, preset `id@version`, `resolve()` | `look.rs`, `edit.rs`, `docs/preset-schema.md` |
| Retouch spots as a list op; Laplace blend (a smooth correction solved from a circle's edge) | `edit.rs` (`Op::Retouch`), `retouch.rs` |
| Non-destructive editing (RAWs never modified) | `index.rs`, `library.rs` |
| Serde `deny_unknown_fields` = schema changes are explicit | all edit/preset types |
| Golden tests and blessing (`RAWFLOW_BLESS`) | `crates/core/tests/golden.rs` |
| Hash-verified two-step destructive ops (`--plan` / `--apply`) | `backup.rs`, `freecard.rs`, `card.rs` |
| BLAKE3 hashing and SQLite as edit store | `index.rs` |
| GPU preview engine, CPU/GPU parity, latest-wins lanes | `preview.rs`, `preview/`, shaders |
| Core-first rule: core fn, then CLI, then Tauri command | `crates/cli`, `app/src-tauri` |
| Tauri IPC commands and generated TS bindings | `app/src-tauri`, `app/src/bindings`, `ipc/` |
| Cargo features (`clip`, `gpu`) and building without them | `crates/core/Cargo.toml`, the no-default-features clippy run |
| Failpoints and kill/rerun testing for crash safety | `failpoint.rs`, `tests/fp_workflow.rs` |

## Try-it-yourself knobs
- Run `RAWFLOW_BLESS=1 cargo test -p rawflow-core --test golden` after changing a tone-curve constant, then look at the diff in the goldens.
- Run `cargo clippy --all-targets --no-default-features -- -D warnings` to see what the build without CLIP compiles out.
- Change a preset's `strength` and re-export to see how `resolve()` flattens preset and edit.
- Run `cargo test -p rawflow-core geometry_rotate_straighten_crop` and read its assertions.
