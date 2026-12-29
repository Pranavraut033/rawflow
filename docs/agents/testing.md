# Testing, gates and builds

What must pass, how tests reach real photos, and where builds go. The test plan and acceptance-case
homes are spec S11 (`docs/v2/specs/S11-tests.md`); the required tests per change are in
`docs/ENGINEERING.md` §4. Area-specific test files are listed in each area's knowledge file.

## Rules

- **A skip is never silent.** Tests skip through `common::skip(kind, reason)` in
  `crates/core/tests/common/mod.rs`, which prints `SKIP <kind>: <reason>` and appends it to
  `target/test-skips/<binary>.log`. Kinds: `gpu`, `samples`, `samples-sep`, `rclone`, `model`, `slow`,
  `platform`. Never `return` early from a test without it.
- `RAWFLOW_NO_SKIP=1` turns every skip into a panic. Phase-exit gates run with it and with
  `cargo test --no-fail-fast`.
- With `CI` set, a missing `rclone` panics instead of skipping.
- **A test half that a feature compiles out is absent, never a skip** (GPU without `gpu`, subject model
  without `clip`). Use `#[cfg(feature = ...)]`.
- Tests never touch real app data: point `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR` (and `RAWFLOW_PHOTO_DIR`,
  `HOME` where needed) at a temp dir. Environment variables are process-wide, so tests that set them hold
  a lock.
- Owner photos, `out/` and `*.onnx` models are never committed (except the two embedded face models,
  see [core-auto.md](core-auto.md)). Real-photo folders are only read.

## Environment variables

| Variable | Effect |
|---|---|
| `RAWFLOW_SAMPLES=<dir>` | Real sample photos; tests that need them skip (`samples`) when unset |
| `RAWFLOW_SAMPLES_MAKERS=<dir>` | Sample RAWs from other camera makers (`library.rs`, `samples.rs` tests) |
| `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR` | Redirect index/library and the working copy |
| `RAWFLOW_PHOTO_DIR` | Redirect where trips go (default `~/Pictures/rawflow`) |
| `RAWFLOW_PRESETS_DIR` | Redirect the bundled presets folder |
| `RAWFLOW_NO_SKIP=1` | Every skip panics |
| `RAWFLOW_AB=1` | Run S11-A9 (two release builds, about 5 min) |
| `RAWFLOW_BLESS=1` | Rewrite golden PNGs ([core-pipeline.md](core-pipeline.md)), `crates/core/tests/fixtures/panel.json` (`cargo test -p rawflow-core --lib s14_a14`) and `mac/Tests/Fixtures/*.json` (`cargo test -p rawflow-api --features serve --test mac_fixtures`) |
| `RAWFLOW_NO_GPU=1` | Force the CPU preview backend |
| `RAWFLOW_TIMINGS=1` | Print pipeline stage timers |
| `RAWFLOW_FAILPOINTS=a=abort,b=abort@3` | Abort at failpoints (feature `failpoints`) |
| `RAWFLOW_SKIP_LOG` | Override the skip-log path |

`RAWFLOW_SAMPLES_SEP` (the cull and auto-look sample set) is defined in S11 §2 item 8 and exported by
`tools/phase-gates.sh`, but no Rust test reads it yet; only the `samples-sep` skip kind exists.

Phase-exit run: `tools/phase-gates.sh <phase>` runs every `docs/ENGINEERING.md` §1 gate and writes one
summary line per gate (logs under `/Volumes/ExtSSD/rawflow/p<phase>-gates/`). By hand that means
`RAWFLOW_NO_SKIP=1`, `RAWFLOW_SAMPLES`, `RAWFLOW_SAMPLES_MAKERS`, `RAWFLOW_AB=1`, and `RAWFLOW_DATA_DIR`
pointing at a dir whose `models/` holds the subject model (S02-A20). `tools/ab-compare.sh` is the A/B
step. Record measured numbers as measured in the phase exit check.

## Failpoint tests

`failpoint!("name")` marks a crash or error point in core code (`crates/core/src/failpoint.rs`; used in
export, library, migrate, preset, preview and trips). Without the `failpoints` feature it expands to
nothing, so release builds carry no failpoint code.

`fp_*.rs` files compile only with the `failpoints` feature and share process-wide state, so run each
alone and single-threaded:

```bash
cargo test -p rawflow-core --features failpoints --test fp_export -- --test-threads=1
cargo test -p rawflow-app --features failpoints --test fp_commands -- --test-threads=1
cargo test -p rawflow-api --features serve,failpoints --test fp_serve -- --test-threads=1
```

Core has `fp_export`, `fp_library`, `fp_mechanisms`, `fp_mem`, `fp_migrate`, `fp_presets`, `fp_preview`,
`fp_workflow`. Crash cases rerun the test binary as a child (`common::kill_rerun`).

## Acceptance-case bookkeeping

`common::tmp_dir` (and `common/temp.rs` `remove_at_end`, included by path elsewhere) removes a test's temp folder when the test ends, also when
it fails; never use it for a folder several tests share.

`crates/core/tests/cases.rs` checks that every spec acceptance case has a test home:

```bash
cargo test -p rawflow-core --test cases -- --ignored --nocapture
```

A new case needs its S11 §3.3 row in the same commit, or `cases_all_homed` turns CI red. Write the sheet prefix on
every range in the row: `S05-A60–A67, S05-A70`, since a bare `A70` after the comma is not read.

## Known flaky tests

Listed in `docs/TODO.md` § Tests. A test that waits for a background thread must wait for a signal the
thread sends, never a fixed sleep (see `held()` in `app/src-tauri/tests/commands.rs`). The same holds for a
second process that holds a lock: it holds until the test signals release (`s01_a30_lock_holder` in
`crates/core/tests/edit_model.rs`). SQLite's busy timeout counts nominal sleeps, so on a loaded runner a
5 s wait outlasted a fixed 6 s hold and the "busy" case passed as Ok.

## CI

`.github/workflows/ci.yml` on `macos-15` (GitHub retired `macos-14`; a job on it is cancelled in 1 s with
"configuration not supported"): `brew install rclone`, `cargo fmt --all --check`, both clippy builds (default
and `--no-default-features`), `cargo test --no-fail-fast`, `presets validate`. No sample photos, no npm steps.
Toolchain pinned in `rust-toolchain.toml`. A run takes about 25 min, mostly the GPU parity tests on the
runner's virtual GPU.
The runner has less RAM than the owner's Mac, and the preview budget follows RAM (`mem::limits_for`): a preview test
with a large decode calls `set_budget` itself, or it fails with `Memory { context: "open" }`, which is a RAM check and
not the GPU. Debug builds are slow there: a test about size, not speed, must not run under an app time limit
(`share::from_qr_image_within`).
Without `--no-fail-fast`, cargo stops at the first failing test binary and hides the later ones.

`.github/workflows/release.yml` runs on a `vX.Y.Z` tag (or by hand as a dry run that publishes nothing);
see `docs/RELEASING.md`.

## Where builds go

- The main checkout has a **local-only** `.cargo/config.toml` (listed in `.git/info/exclude`, never
  committed) that sends plain `cargo` builds to `/Volumes/ExtSSD/rawflow/target`.
  `Permission denied` on `/Volumes/ExtSSD/rawflow` means the SSD is not mounted: ask for it, don't redirect the build.
- If the SSD is mounted but every program's file access hangs or times out there, macOS's permission service is stuck (`kTCCService…`
  approvals time out in the system log). It is not the drive or the cable, and only a restart of the Mac fixed it.
- Cargo reads `.cargo/config.toml` from every parent directory, so worktrees under
  `.claude/worktrees/` inherit that target dir and share its build lock with the main checkout. Set
  `CARGO_TARGET_DIR` to a separate folder (under `/Volumes/ExtSSD/rawflow/`) to build in parallel.
- Never run heavy builds from several sessions at once on the ExtSSD: it drops out under that load, and the
  failures look like code failures (CLI tests get empty output, `extern location ... does not exist`). Take turns,
  and rerun the suite once the disk is back.
- Sibling worktrees (`../rawflow-*`) do not see that file and build into their own `./target` unless
  `CARGO_TARGET_DIR` is set.
- Kept on the SSD: `target/` (default `debug`, `release`), `target/D` (`app/.cargo`, `npm run bindings`),
  `target/spikes`, `target/test-skips`. Other folders there are throwaway per-cluster builds.
