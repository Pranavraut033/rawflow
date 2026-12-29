# S14 — Native macOS shell (SwiftUI over `rawflow serve`)

> Status: accepted by the owner 2026-12-13, after review and one fix-up round, with the proposed answers to §7 Q1–Q11 and a ring cut to 4 slots. Contract for Phase N1 (blueprint §5).
> It builds on the owner decisions of 2026-12-12 (blueprint decisions log; plan for the real serve build in
> `docs/spikes.md`, K7). Commands, types, codes and events are S09's and the owning sheets', except what this sheet
> adds: the serve envelope, the `serve_ready` event and the wire types (§3.1, §3.7), the frame ring (§3.3),
> `edit::panel()` and the command `edit_panel` (§3.4), the `schema` and `serve` features and the Swift codegen
> (§2.10), and the failpoints of §3.6. It adds no error code. File:line references are as of commit `8979c63` on
> `feat/serve`; Step 2 rebases the worktree, so the reviewer re-checks them then.

## 1. Purpose and scope

Fix how the native macOS app talks to the core and how it looks and behaves. The app is a SwiftUI package (`mac/`) that
starts the bundled `rawflow serve` and speaks JSON lines to it. Preview frames go through a shared-memory ring. Like
the Tauri shell, it adds no logic: every rule it shows lives in a core function (ENGINEERING §2.2, CLAUDE.md
"Architecture"). Serve is one more front door over the same command table as Tauri (`crates/api`, §2.1).

**First slice = the Edit view.** It opens a photo from the library, edits it with every basic slider, and saves through
`library_commit`, with undo, redo and history (blueprint §5, Phase N1 exit). Its layout is the approved compact mockup
`design/wireframes/v2-edit-compact.html`. The owner's approval covers the SwiftUI version, with glass on the chrome
only and never on or around the photo (blueprint decisions log, 2026-12-12). **Mac app:** layout changed by S15 §3.1.

**Not in this slice** (later slices, or Phase 7):
- the Library, Card, Presets, Settings and Export views; the Start screen beyond §2.9;
- adaptive panel promotion (S10 §2.4), tips and the learning text (S12), the shortcut overlay;
- crop, the white-balance picker, explain popovers, paste and paste picker, Auto, rating and flag (the §2.4 second tier);
- signing, notarisation, a universal binary and a `.dmg` (Phase 7);
- moving the Tauri app onto serve (§7 Q4).

## 2. Behaviour

### 2.1 `crates/api` extraction

1. **Move, do not rewrite.** `app/src-tauri/src/{commands,jobs,error,card,log}.rs` move into a new workspace crate
   `crates/api` (package `rawflow-api`). It holds no Tauri code: these five files use no `tauri` item today (the only
   mention is a doc comment). `AppState`, `IpcError`, `ErrorCode`, `Event`, `JobTable`, `JobKind` and the `Emit` trait
   (`jobs.rs:209`) keep their names, fields and serde shapes. `wind_down` and `QUIT_WAIT` (`lib.rs:30-37`) move with
   them, so both front ends quit the same way. (`S14-A15`)
2. **One table, four expansions.** The `registry!` table (`registry.rs:157-226`, 68 rows at `8979c63`) moves into
   `crates/api`. It expands to:
   - the `#[tauri::command(async)]` wrappers and the invoke handler. These stay in `app/src-tauri` through a macro
     that `crates/api` exports, so the Tauri crate still owns every `tauri` item;
   - `commands()`, the list the TypeScript generator reads (unchanged);
   - `dispatch(state, emit, name, req: serde_json::Value) -> Reply`, a `match` on the name, used by serve. `Reply` is
     `Json(Value)`, `Bytes(Vec<u8>)` (the Raw rows) or `Err(IpcError)`. An unknown name is `E_IPC_ARG`;
   - under the `schema` feature, `schema_table()`: each name with its request type, response type and kind, read by
     the schema export (§2.10 item 2).
   (`S14-A11`, `S14-A15`, `S14-A28`)
3. **Feature gates keep the CLI lean.** The request types, `IpcError`, `Event` and `JobKind` carry 77 unconditional
   `derive(TS)` today (commands.rs 47, card.rs 17, jobs.rs 11, error.rs 2). In `crates/api` each becomes
   `#[cfg_attr(feature = "ts", derive(ts_rs::TS))]`, and each `#[ts(...)]` field attribute becomes a `cfg_attr` too.
   `crates/api` features: `ts` (dep `ts-rs`, plus `rawflow-core/ts`), `schema` (§2.10), `serve` (module
   `api::serve`, dep `memmap2`, item 5), `gpu`, `clip` and `failpoints` (each forwarded to `rawflow-core`). The Tauri
   app enables `ts`, `gpu` and `clip`, never `serve`. `bindings.rs` and `export_bindings` stay in the Tauri crate.
   (`S14-A13`)
4. **The Tauri app behaves byte for byte the same.** Every `app/src-tauri/tests/*` test and `bindings_are_current`
   pass with no change to `app/src/bindings/`. Tests of the moved modules may move with them, but their names and
   assertions stay. One accepted change (owner, 2026-12-13): every `*Req` type has `deny_unknown_fields` (§2.3 item 4),
   so the Tauri app also answers `E_IPC_ARG` for an unknown key in `req`, where it used to ignore it. It cannot be
   serve-only, because Cargo unifies features across the workspace. (`S14-A15`)
5. **The serve protocol lives in `crates/api`, not in the CLI.** Module `api::serve` (folder
   `crates/api/src/serve/`, feature `serve`) holds the envelope types, the reader, request and writer threads,
   `ServeEmit`, the quit sequence and submodule `ring`. Its entry point is
   `api::serve::run(state, input, output, ring_dir) -> Result<Exit, StartError>`, which takes any `BufRead` and
   `Write`, so tests can run it in process (§2.16). `crates/cli/src/serve.rs` only parses the flags of §3.5, opens
   `AppState`, calls `run` on stdin and stdout, and maps the result to an exit code. So the CLI keeps no logic
   (ENGINEERING §2.2), and `crates/api` holds transport only: the command table, job plumbing, the envelope and the
   ring. No photo, file or sync rule lives there.

### 2.2 Serve process model

1. **One process, four kinds of thread.** `rawflow serve` builds `Arc<AppState>` with `AppState::open_default()`, as
   the Tauri app does. A library that cannot open does not stop it: every library command answers the open error
   (S09 §2.8).
   - **One stdout writer thread** owns stdout. It starts first. Every reply and event is sent to it over one `mpsc`
     channel, and it writes one line per message and flushes. Lines never interleave.
   - **`serve_ready` is the first line.** Serve queues `serve_ready` on the writer channel before it starts the reader
     thread, so no reply or event can come before it, even when the client wrote a request before serve started.
     (`S14-A1`)
   - **One stdin reader thread** reads lines, parses the envelope (§2.3) and starts a request thread. It never waits
     for an answer.
   - **One request thread per request** calls `api::dispatch` on the shared `Arc<AppState>`. When at most 32 requests
     are in flight, the reader keeps reading; at 32 it waits until one ends. Preview requests never get that far in
     practice, because the engine supersedes old ones at once (item 2).
   - **Job threads** are `JobTable`'s own, unchanged: `max(2, cores − 2)` slots (S09 §3.2).
2. **Latest wins in the engine.** Preview requests enter the engine's lanes (`Session::enter`, `preview.rs:313`). A
   request a newer id replaces returns `E_PREVIEW_SUPERSEDED` and its thread replies with that error (S03 §2 row 17).
   Serve adds no queue of its own. The K7 spike's serial loop could never supersede; this model can. (`S14-A3`)
3. **Events go through `Emit`.** `ServeEmit` implements the `Emit` trait (`jobs.rs:209`) by sending
   `{"event":…,"payload":…}` (§3.1) to the writer channel. `Event` has no serde derive; its wire form is
   `Event::name()` and `Event::payload()` (`jobs.rs:179-206`). One channel keeps each job's order: `library_changed`
   is sent before that job's `job_done` (S09 §3.5). A job event can reach the client before the reply that carries
   its `JobId`, as in Tauri; the client buffers it (S09 §2.6). (`S14-A5`, `S14-A6`)
4. **Quick commands never wait behind a job** (S09-A13). Job commands return a `JobId` at once and the work runs on
   `JobTable` threads, so a request thread is never held by a job. (`S14-A4`)
5. **Frames.** A Raw row's bytes go into the ring (§2.5) on the request thread. The reply is queued only after the ring
   write has finished.
6. **A stdout write error starts quit.** Rust ignores SIGPIPE, so when the client has gone, the writer gets an error
   (`EPIPE`) instead of a signal. On the first write error the writer logs it once, stops writing, and serve runs the
   quit sequence of §2.9 item 2 at once, as for end of input, then exits with code 1. (`S14-A35`)

### 2.3 Wire envelope and versioning

1. **Requests:** `{"v":1,"id":<u64 ≥ 1>,"cmd":"<registry name>","req":<request JSON>}`. A command with no request sends
   `"req":null`, as Tauri does (`{ req: null }`). Command names are exactly the `registry!` names, so both front ends
   share one contract (S09 §3.1). `doc_json` stays the one string payload, passed through `EditDoc::parse`
   (`edit.rs:889`), so S01's codes are the boundary (S09 §2.3, S10 Q5 unchanged). (`S14-A1`)
2. **Replies:** `{"id":<id>,"ok":<response JSON>}` or `{"id":<id>,"err":<IpcError>}`. Replies can come in any order; the
   client matches them by `id`. `id` is the client's message id and is separate from a preview `request_id`. The
   client may use one counter for both, as long as `request_id` rises for each (session, lane) (`preview.rs:313-341`).
   (`S14-A1`)
3. **Events:** `{"event":"<S09 §3.5 name>","payload":<payload JSON>}`. Serve sends every S09 §3.5 event except `menu`,
   which only the Tauri menu sends. Its first line is always `serve_ready` (§2.2 item 1). (`S14-A1`, `S14-A5`)
4. **Strict parsing, and the `id` is echoed whenever it can be read.** The reader first parses the line as
   `serde_json::Value`. If that value is an object whose `id` is a `u64` ≥ 1, that `id` is kept. Then it
   deserialises the envelope strictly (`deny_unknown_fields`, as every request type does). Each of these gets
   `E_IPC_ARG` (S09 §3.3) with the kept `id`, and serve keeps running (`S14-A2`):
   - an unknown key in the envelope or in `req`;
   - a `v` serve does not support;
   - an unknown `cmd`;
   - a `req` that does not deserialise into the command's request type.

   Only a line with no readable `id` (not JSON, not an object, `id` missing, 0 or not a `u64`), or longer than
   8 MiB, gets `{"id":0,"err":…E_IPC_ARG…}`; the rest of an over-long line is discarded. `id` 0 is reserved for these.
   Each is logged as a bug (S09 §3.3).
5. **Version rule** (ENGINEERING §2.5). The protocol version is `v`, 1 in Phase N1. Serve accepts the versions in
   `SUPPORTED_PROTOCOLS`, which is `[1]` now. `serve_ready` reports `protocol` (serve's newest) and `supported` (the
   whole list).
   - **Additive changes keep `v`:** a new command, a new event, a new reply field, or a new request field with
     `#[serde(default)]`. The generated Swift decoders ignore unknown reply keys.
   - **Anything else bumps `v`:** a renamed, removed or retyped field, or a new required request field. Serve keeps
     reading the previous version for one release.
   - **Replies and events carry no `v`.** A reply uses the shapes of the version its request carried. An event payload
     only ever changes additively; a change that is not additive is a new event name. So an event needs no version.
   - **The client checks the version once.** The Swift client is generated for one version. If that version is not in
     `serve_ready.supported`, it sends no request, closes serve's stdin, and shows the §2.14 error state with this
     sheet's text "This rawflow engine does not match the app. Reinstall rawflow." and Quit only. (`S14-A39`)
   - **The old fixture exists from the first build of the protocol:** `crates/cli/tests/fixtures/serve/v1.jsonl` is
     recorded when serve is first built (Step 3), not at N1 exit, and a test replays it. So the first bump already has
     its guard. (`S14-A27`)

### 2.4 Command set for the first slice

`dispatch` serves the whole registry, so serve answers every command the Tauri app has. The first slice's Swift client
calls only the commands in §3.2, and S14's tests cover those plus the job commands that the job, quit and buffering
cases need (`library_scan`).

- **Edit, 18 commands.** The research inventory's "16" headline lists 18 names (`preview_backend`, `preview_open`,
  `preview_close`, `preview_render`, `edit_before_doc`, `preview_histogram`, `preview_look_thumbs`, `library_state`,
  `library_commit`, `library_undo`, `library_redo`, `library_reset`, `library_restore`, `library_history`,
  `edit_origin_label`, `library_query`, `library_thumbnail`, `preset_list`). All 18 are in the slice.
- **New:** `edit_panel` (§2.11), with its S09 §3.1 row.
- **Start-up, 3 commands:** `library_migrate_v1` (S09 §2.8 step 2), `settings_get` (the `theme` choice, §2.13) and
  `local_get` (`last_folder`, the filmstrip's scope).
- **Events used:** `library_changed`, `preview_notice`, `settings_changed`, `job_progress`, `job_done`, `job_failed`.
- **Second tier, later:** `preview_hover`, `preview_pick_white`, `preview_explain`, `workflow_auto`, `auto_reason_parts`,
  `library_metadata`, `library_set_rating`, `library_set_flag`, `edit_rotate`, `edit_crop_nudge`, `edit_crop_fit`,
  `edit_crop_swap`, `preview_crop_frame`, `edit_curve`, `edit_explain_plan`, `edit_fine_tune`, `preview_explain_pair`.
- **`share_qr_png`** is the one Raw row that is not a frame. Its serve form is decided in the Presets slice; until then
  the client does not call it.

### 2.5 Frames: the shared-memory ring

1. **The file.** `<cache_dir>/serve/<pid>-frames.bin`, where `cache_dir` is `shoot::cache_dir()` (`shoot.rs:27`, so
   `RAWFLOW_CACHE_DIR` applies).
   - Serve creates the `serve/` folder with mode 0700 and the file with mode 0600. It creates and locks the file as `<pid>-frames.bin.new` and only then renames it into place, so a second serve starting at the same moment can never sweep it (a `*.new` is never swept, since that would race the same way; only a crash between create and rename leaves one).
   - It takes an exclusive `File::try_lock` and holds it until exit.
   - At start, serve deletes any other `*-frames.bin` in that folder that it can lock (its owner is gone) and leaves
     the locked ones alone.
   - On exit (§2.9) it deletes its own file. (`S14-A9`)
2. **The file is written in full before it is mapped.** Serve writes all 104,923,136 bytes as zeros with
   `std::io::Write`, in 1 MiB chunks, so every page has disk blocks before the map exists. A write through the map
   then never needs a new block. A sparse file would: on a full or quota-limited volume a write to an unbacked page
   can raise SIGBUS, which kills serve with no code and no log line. If any write fails (for example `ENOSPC`), serve
   deletes the partial file, writes one line to stderr and to the log if it is open, and exits with code 1 (§3.5).
   This uses std only, so it adds no `unsafe` and no crate. The start-up cost is unmeasured; it is measured in
   Phase N1 (§4, §6). (`S14-A9`, `S14-A31`)
3. **The volume.** The ring lives on the volume of `cache_dir()`. The default is the local
   `~/Library/Caches/rawflow`. A `RAWFLOW_CACHE_DIR` on an external or network volume is not supported for serve: it
   works, but nothing here is measured or tested there (§6).
4. **The map.** `memmap2::MmapMut::map_mut` maps the file. `memmap2` 0.9.12 is already in `Cargo.lock` through rawler,
   so no crate is added to the lock (§2.15).
5. **Slots.** The ring has 4 slots of 26,230,784 bytes each (§3.3), so the file is 104,923,136 bytes (owner, 2026-12-13: 4 slots, one per lane, instead of 8). A slot holds a
   16-byte slot header (`gen`, `len`), then the payload. The payload is the Tauri raw response unchanged: one or more
   frames, each the existing 32-byte frame header plus RGBA8 pixels (S09 §3.6, `frame_bytes` at `commands.rs:1127`).
6. **Capacity.** S03 §3.3 caps the viewport's long edge at 2560, so the largest frame is 2560 × 2560 RGBA8 plus its
   header, 26,214,432 bytes. That fits a slot. A payload larger than a slot is `E_INTERNAL`, logged as a bug with its
   size. The client caps a look-thumbs batch at 24 ids with `long_edge` ≤ 320 (about 9.8 MB). (`S14-A30`)
7. **Writes, all under one mutex.** One `Mutex` guards the ring and a `gen` counter that starts at 1. A writer takes
   the mutex, and only then takes the next `gen` and computes the slot, `(gen − 1) mod 4`. Holding the mutex, it:
   1. stores `gen = 0` (busy);
   2. runs a release fence;
   3. writes `len` and the payload;
   4. runs a release fence;
   5. stores the new `gen`;

   and then releases the mutex. So two writers never share a slot, and `gen` values are published in order. The
   mutex is held for one copy of at most one slot (§4). (`S14-A8`)
8. **The reply** (§3.1, `FrameRef`) carries the plan's fields `{slot, gen, len, w, h, kind, request_id, backend, ms}`
   plus three more:
   - `session` and `embedded`, which the client's drop rule and the embedded-first frame need (S03 §2 rows 17 and 22);
   - `count`: 1 for render, hover and explain, N for look-thumbs, whose frames lie back to back in one slot, each
     sized by its own header, as today (`commands.rs:1198-1212`).

   For the first frame, the reply's fields copy its in-slot header, and that header is authoritative.
9. **Copy-out in Swift.** The client maps the file once, read-only (`PROT_READ`, `MAP_SHARED`). On the thread that reads
   replies, before anything reaches the UI, it:
   1. validates the reply (item 10);
   2. checks that the slot's `gen` equals the reply's `gen`, then runs an acquire fence;
   3. checks that the slot's `len` equals the reply's `len`, and copies `len` bytes into a buffer it owns;
   4. runs an acquire fence and reads `gen` again;
   5. validates the frame headers in its own copy (item 10).

   The fence is `atomicMemoryFence(ordering: .acquiring)` from Swift's `Synchronization` module (macOS 15). Each `gen`
   read is an acquire load (`__atomic_load_n(p, __ATOMIC_ACQUIRE)`) through the one-function C target
   `mac/Sources/RawflowAtomic`, since Swift's `Atomic` cannot overlay a raw address in a shared map; the client refuses
   a `slot_bytes` that is not a multiple of 8, so `gen` is aligned (§6). Either way the double `gen` check is what
   detects a tear.

   If either `gen` check fails, the slot was reused and the frame is dropped, like a superseded one (never shown,
   logged at debug level). Slots are reused only after 3 newer writes, so a torn copy means the client fell far
   behind. The copy is an estimate of about 1 ms for 5–7 MB; it is measured in Phase N1 (§4). (`S14-A8`)
10. **The client never trusts the reply or the slot.** All sizes are `Int`, and every product and sum uses
    overflow-checked arithmetic (`multipliedReportingOverflow`, `addingReportingOverflow`), so a bad value never
    traps. The client drops the frame and logs it at error level through `os.Logger` (the unified log; the app writes
    no file) when any of these fails:
    - `slot < slots`, with `slots` and `slot_bytes` taken from `serve_ready`; `count ≥ 1`;
    - `32 ≤ len ≤ slot_bytes − 16`;
    - walking the copy, each frame header has `w ≥ 1`, `h ≥ 1` and `w × h × 4 + 32` no larger than the bytes left;
    - there are exactly `count` frames and their sizes sum to exactly `len`;
    - the first header's `w`, `h`, `kind`, `request_id` and `session` equal the reply's.

    A dropped frame shows nothing new; the last good frame stays. (`S14-A32`)
11. **A restarted serve is a new ring.** A `ServeClient` is bound to one serve process (its `pid` from `serve_ready`).
    On restart (§2.7 item 4) the client first closes the old pipes, fails every request still waiting with "engine
    stopped", and unmaps the old file. Only then does it start the new serve. So no reply from the old process can
    reach the new mapping, even though the new serve's `gen` starts again at 1. (`S14-A33`)
12. **The two `unsafe` items** (ENGINEERING §2.12; the second added by the owner 2026-12-13 after review) are
    `MmapMut::map_mut` in `Ring::create` and `AtomicU64::from_ptr` over the slot's `gen` bytes in `Ring::write`
    (`crates/api/src/serve/ring.rs`). The second exists because the client reads `gen` from another process while
    serve writes it, so plain stores would be a data race by Rust's rules. It is sound because the pointer is inside
    the live map, 8-byte aligned (`Ring::create` refuses a `slot_bytes` that is not a multiple of 8), touched only
    atomically, and no `&mut` over those bytes is used while the atomic lives; the ring mutex makes serve the one
    writer. The rest of this item describes the first.
    - **Why it is unsafe:** mapping a file is unsafe because another process could truncate or change it while it is
      mapped.
    - **Why it is sound here:**
      - serve creates the file in its own 0700 folder with mode 0600, writes it in full once and never truncates it;
      - serve holds the exclusive lock for its whole life;
      - the client maps it read-only;
      - serve only writes through the map and never reads from it, so a foreign write cannot change a value Rust
        relies on.
    - **Enforced by the compiler:** `crates/api/src/lib.rs` and `crates/cli/src/main.rs` carry
      `#![deny(unsafe_code)]`. Only the two statements named above carry `#[allow(unsafe_code)]`. (`forbid` would not work here:
      an inner `allow` cannot relax it.) The lint gate (ENGINEERING §1) then fails on any other `unsafe`.
    - **No panics:** `api::serve` and `crates/cli/src/serve.rs` carry
      `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]`. Slot code uses
      `get(..)` and `get_mut(..)` ranges and returns an error when they are `None`. `copy_from_slice` is called only on
      a `get_mut` range whose length the line above set from the source. The `#[cfg(test)]` modules carry
      `#[allow(...)]` for the three lints, since tests may unwrap (ENGINEERING §2.3). (`S14-A30`)

### 2.6 Drag scheduling and histogram cadence (the client owns both)

1. **Coalescing.** The client sends at most one `preview_render` per display refresh, carrying the newest values (S03
   §2 "Preview fidelity rule"). (`S14-A20`)
2. **Drag mode.** While a slider gesture is active the client sends `dragging: true`. It sends `dragging: false` on
   release, or 150 ms after the last change, whichever comes first (S03 §2 row 16, `S03-preview.md:32`, where "S09
   owns that scheduling"; for the native app this sheet assigns it to the Swift client). Serve has no timers.
   (`S14-A20`)
3. **The drop rule.** Per `(session, kind)` the client drops a frame whose `request_id` is not above the newest it has
   drawn for that pair. It also drops every frame whose `session` is not the active photo's (S09 §2.7, S03 §2 row 17).
   `E_PREVIEW_SUPERSEDED` replies are dropped and never shown. (`S14-A19`)
4. **Histogram.** On the GPU backend the client asks for `preview_histogram` after each main frame it draws; on the CPU
   backend, only after 150 ms with no change (S03 §2 row 19). The histogram has no lane and no latest-wins, so the
   client keeps at most one in flight and remembers only the newest pending ask. (`S14-A20`)
5. **Commits.** A slider commits through `library_commit` when the gesture ends. A keyboard nudge commits after 600 ms
   of quiet, and a reset commits at once, as in the Tauri app (`Slider.tsx:3, 11`). One commit is one history entry
   (S05).

### 2.7 Errors

1. Replies carry S09's `IpcError` unchanged (S09 §3.3–3.4, `error.rs:76`). The client shows `message` on the §3.4
   surface and never writes its own text for a core error.
2. A panic in a request body is caught by `guard` (`error.rs:199`) inside `dispatch`. It becomes `E_INTERNAL`, logged
   with a backtrace, and the poisoned `Library` mutex is cleared, so later commands still answer (S09 §2.4). Job bodies
   are already wrapped. (`S14-A7`)
3. `E_PREVIEW_SUPERSEDED` and `E_PREVIEW_SESSION` have `message` "" and are never shown (S09 §3.4). On
   `E_PREVIEW_SESSION` the client opens the photo again.
4. **Serve stops** (exit, crash, or a broken pipe): the app shows the error state of §2.14 with this sheet's text "The
   rawflow engine stopped. Restart it to keep editing.", plus Restart and Quit. Restart runs §2.5 item 11, launches
   serve again and reopens the photo; the document is in the library, so the last commit is kept. (`S14-A26`)

### 2.8 Logging

1. Serve installs the `crates/api` `FileLogger` at start: `<data_dir>/logs/rawflow.log`, rotated at 2 MiB, 5 files kept,
   every line through `scrub` (S09 §2.12; `log.rs:13-14, 48`). Its panic hook writes `log::panic_line`.
2. **A log that cannot open does not stop serve.** S09 §2.12 has no rule that makes logging fatal, and `AppState`
   keeps a library that failed to open as its error and answers it to every library command
   (`commands.rs:94-114`), as S09 §2.8 needs. `log::init` cannot fail: it opens the file at the first line, and a
   line it cannot write is dropped (`log.rs:159-161, 194, 201`). So after `log::init`, serve opens
   `<data_dir>/logs/rawflow.log` for append once itself. If that fails (for example an unwritable or locked
   `RAWFLOW_DATA_DIR`), serve writes one line to stderr saying so and keeps running; later log lines are dropped,
   as in the Tauri app. The client then reaches S09's start screen for the library's own open error. Otherwise
   serve's own lines all go to the log under S09's rules, and serve itself writes nothing to stderr. The only start
   failures that exit 1 are a ring that cannot be created or filled (§2.5 item 2), each with one stderr line.
   (`S14-A25`)
3. **Stderr from dependencies** (wgpu, ONNX Runtime) still reaches serve's stderr. The client reads it line by line
   and keeps the last 4 KiB; when serve stops, it shows the last line under the §2.7 item 4 text. So such lines are
   not in the rotated log. This departs from the brief ("stderr into the same log"), because writing the log from two
   processes races its rotation; §7 Q8 asks the owner. (`S14-A25`)

### 2.9 Start-up and quit

1. **Start-up** follows S09 §2.8 with serve as the process:
   1. the client launches `Contents/MacOS/rawflow serve` and waits for `serve_ready`. A debug build (`#if DEBUG`, as
      under `swift run` and `swift test`) takes the binary from `RAWFLOW_SERVE_BIN` when it is set. A release build
      ignores that variable, so the environment can never swap the engine of an installed app;
   2. it checks the protocol version (§2.3 item 5);
   3. `settings_get` gives the theme; it is applied before the first window draws (§2.13);
   4. `library_migrate_v1` runs as a job; meanwhile the loading state shows `job_progress`. On `job_failed`, the error
      state shows its `message` with Retry and Quit, and no Edit view opens;
   5. `edit_panel`, `local_get("last_folder")` and `library_query` fill the panel and the filmstrip.
2. **Quit.** The client closes serve's stdin. On end of input (or a stdout write error, §2.2 item 6) serve runs these
   steps, each with a hard limit:
   1. stops reading;
   2. calls `wind_down(jobs, QUIT_WAIT)`, which sets every cancel flag and waits up to 10 s (S09 §2.10);
   3. waits for request threads in flight to answer, up to `REQUEST_WAIT` = 1 s in total. Threads still running then
      (for example one held in a lane) are abandoned and logged;
   4. gives the writer up to 0.5 s to write what is queued. It does not wait longer, because a write can block on a
      full pipe;
   5. deletes the ring file and exits: code 0 after end of input, 1 after a write error.

   So serve exits at most 11.5 s after stdin closes. Process exit ends any abandoned thread. A job still running is
   abandoned and resumes on its next run (ENGINEERING §2.9). If serve is still alive 12 s after stdin closes, the
   client terminates it (`Process.terminate()`, SIGTERM). Serve installs no signal handler (§7 Q10), so SIGTERM and
   SIGKILL end it at once and leave the ring file; the next serve start deletes it (§2.5 item 1). When the parent
   dies, stdin closes, so serve never outlives the app. (`S14-A9`, `S14-A10`, `S14-A34`)

### 2.10 Types: the `schema` feature and Swift codegen

1. **Core.** `rawflow-core` gets `schemars = { version = "0.8", optional = true }` (0.8.22 is in the lock through Tauri,
   so no crate is added) and a feature `schema = ["dep:schemars"]` next to `ts` (`crates/core/Cargo.toml:25, 40`).
   Under each `#[cfg_attr(feature = "ts", derive(ts_rs::TS))]` line goes
   `#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]`, the one inside `opt_struct!` included. The
   `ts(optional)` field attributes need no twin: schemars reads `serde(default, skip_serializing_if)`, `rename_all`,
   `tag`, `content` and `deny_unknown_fields` itself. `crates/api` does the same for its request types, `IpcError`,
   the event payload types, `JobKind`, `JobResult` and the wire types of §3.7. (`S14-A11`)
2. **Export.** The CLI gets a feature `schema = ["rawflow-api/schema"]`, off by default.
   `rawflow serve --schema <path>` writes one JSON Schema (draft-07, schemars 0.8), then exits 0. Its `definitions`
   hold every type below, and two extra top-level keys tie names to types, so no Swift code has to guess:
   - `commands`: one entry per `api::commands()` name, built from `schema_table()` (§2.1 item 2):
     `{"req": <$ref or null>, "res": <$ref>, "kind": "quick" | "job" | "raw"}`. A job's `res` is the `JobId`, and its
     `job_done` value type is the `JobResult` variant of the same name. A raw row's `res` is `FrameRef`.
     `share_qr_png`, the one Raw row that is not a frame, is left out of the map until the Presets slice decides its
     serve form (§2.4);
   - `events`: one entry per event name serve sends (S09 §3.5 without `menu`, plus `serve_ready`): the `$ref` of its
     payload type.

   The definitions cover the wire types of §3.7, `Panel`, and every request and response type the `commands` map
   names. The flag exists only in a `schema` build; elsewhere it is a clap usage error, exit 2. The committed output
   is `mac/schema/rawflow.schema.json`. (`S14-A11`)
3. **The default CLI build stays free of both generators.** This keeps the intent of S09-A2: `cargo tree -p rawflow-cli
   -e normal` lists neither `ts-rs` nor `schemars`. With `--features schema` it lists `schemars` and still no `ts-rs`.
   (`S14-A13`)
4. **Swift.** `mac/tools/gen.sh`:
   1. runs the export (`cargo run -q -p rawflow-cli --features schema -- serve --schema mac/schema/rawflow.schema.json`);
   2. runs `quicktype` on the schema's `definitions`, pinned to an exact version in `mac/tools/package.json` with its
      lock committed and run with `npx --prefix mac/tools`, into
      `mac/Sources/RawflowProtocol/Generated.swift`;
   3. runs `mac/tools/commands.mjs` (plain Node, no package) on the `commands` and `events` maps. It writes
      `mac/Sources/RawflowProtocol/Commands.swift`: one typed method per command on `ServeClient`'s `Calls`
      protocol (for example `func libraryState(_ req: HashReq) async throws -> PhotoState`) and one case per event
      in `enum ServeEvent`, each with its generated payload type;
   4. writes into each generated file the SPDX line and a header line holding two SHA-256 values: of the schema file,
      and of the file's own body below the header.

   Both outputs are committed. The drift check is `mac/tools/gen.sh` followed by `git diff --exit-code mac/`; CI runs
   it (§2.16 item 3). No type in `RawflowKit` or the app re-declares a generated one, and no Swift code holds a
   command name string outside `Commands.swift`. (`S14-A12`, `S14-A16`)
5. **Tagged enums.** Several types are serde-tagged enums: `ControlKind` (internally tagged, `kind`, §3.4),
   `JobResult` (adjacently tagged, `kind` and `value`, `jobs.rs:83`), `Setting` (S09 §3.9) and the `Option` fields of
   `IpcError.detail`. quicktype may flatten an internally tagged enum into one struct of optional fields, which would
   let an impossible value decode. Whether it does is not known (§6). The first task of Step 4 runs `gen.sh` and
   S14-A16 on these types before any view code uses them. If quicktype's output does not round-trip them as enums,
   `commands.mjs` also generates those enums from the schema's `oneOf`, and quicktype skips them. Either way they stay
   generated. (`S14-A16`)
6. **GPU in the CLI.** The CLI gets `gpu = ["rawflow-core/gpu", "rawflow-api/gpu"]` and default features
   `["clip", "gpu"]`. Without it serve would be CPU-only (the CLI has never enabled `gpu`). Export and `render` stay
   on the CPU reference; only `preview::Engine` uses the GPU. The `--no-default-features` build stays CPU-only and must
   stay clippy-clean (CLAUDE.md "Commands").

### 2.11 The edit panel from core

1. **`edit::panel() -> Panel`** (`crates/core/src/edit.rs`) returns the S10 §2.2 control table as data (§3.4): sections
   in S10 order, each control's id (its S01 path), label, `front` flag, kind, range, step and default. It moves the
   table in `app/src/controls.ts` into core. The Tauri app may adopt it later; until then a fixture keeps the two in
   step (`S14-A14`).
2. **Ranges come from the core validator,** so the panel can never offer a value that `EditDoc::parse` refuses. The
   validator for document paths is `edit::range` (`edit.rs:676`), which is `pub(crate)`. `panel()` lives in the same
   module and calls it, so `range` stays `pub(crate)` and the public API does not change. The plan and the K7 note name
   `look::range_for` (`look.rs:297`); that one is private, keyed by the last path segment, and validates v1 preset
   `Basic` values. It gives −100..100 for `detail.nr.luma`, `detail.nr.color`, `detail.sharpen.masking`,
   `detail.sharpen.radius`, `geometry.straighten` and `strength`, where S01 and `controls.ts` have 0..100, 0..100,
   0..100, 0.5..3, −45..45 and 0..1.5. This sheet uses `edit::range`; §7 Q1 asks the owner to confirm. (`S14-A14`)
3. **Steps and defaults.** Steps are S10 §2.2's, as in `controls.ts`, for example 0.05 EV for exposure; ⇧ gives 10
   steps (S10-A38). Defaults are S01 §3.2's, and a `null` default means the field is absent.
4. **Command `edit_panel`** (`() => Panel`, Quick) wraps it one to one. Its S09 §3.1 row is added with this sheet, so
   S09-A1 passes once the command is registered (the Phase 5 `BUILT` list in `app/src-tauri/tests/commands.rs` then
   gains it).
5. **Not in the panel yet:** adaptive promotion and `panel_layout` (S10 §2.4), tips, "?" help text (S12). The first
   slice shows the compact layout's default panel: `front` controls first in each section, the rest under the
   section's "More".
6. **Editing stays as S10 Q5 decided.** The client sets a control's value in the document JSON by its S01 path and sends
   `doc_json`. A reset sets the panel default, or removes the field when the default is `null`. The core validates on
   render and commit.
7. **How a default meets the validator.** `EditDoc::set(&mut self, key: &str, value: &str)` (`edit.rs:970`) takes the
   value as a string and parses it by path (`leaf`, `edit.rs:1077`): a slider default is written with Rust's `{}` for
   `f64` (so `0`, `0.5`, `-45`), a switch default as `true` or `false`, and a choice default as its string. S14-A14
   uses exactly these forms.
8. **Width** (owner, 2026-12-13): the label column is as wide as the widest slider label, so no label wraps.
   That makes the panel about 338 pt, not the wireframe's 272.

### 2.12 The `mac/` package and the bundle

1. **Layout** (SwiftPM, tools 6.0, Swift 6 language mode, minimum macOS 15; no `.xcodeproj` is committed):
   - `mac/Package.swift`;
   - `mac/schema/rawflow.schema.json` (generated);
   - `mac/Sources/RawflowProtocol/` (generated only: `Generated.swift` and `Commands.swift`);
   - `mac/Sources/RawflowAtomic/` (C, ours): the acquire load of the ring's `gen` (§2.5 item 9);
   - `mac/Sources/RawflowKit/`, which holds no photo logic:
     - `ServeClient`: starts serve, checks the version, matches replies by `id`, routes events, buffers events for
       unknown job ids, and keeps one rising counter for `id` and `request_id`;
     - `FrameRing`: map, validation and copy-out (§2.5);
     - the split's geometry (`SplitGeometry`) and when to render the before frame (`BeforeTracker`);
     - `ThemePalette` (named apart from the generated `Theme` setting type; owner 2026-12-13): loads `themes.json` and resolves the appearance;
     - `KeyRouter`: reads `keys.json`;
     - `UIPolicy`: the accessibility settings of §2.13 as plain values (animation, chrome fill, focus ring, minimum
       target, focus order), so tests can check them without a window;
   - `mac/Sources/Rawflow/`: the app and the Edit view; glass and material appear only in `Chrome.swift`;
   - `mac/Tests/RawflowKitTests/` (§2.16) with `mac/Tests/Fixtures/` (core-made JSON);
   - `mac/tools/` (`gen.sh`, `commands.mjs`, `package.json`, `package-lock.json`);
   - `mac/scripts/bundle.sh`.
2. **Bundle.** `mac/scripts/bundle.sh`:
   1. runs `cargo build --release -p rawflow-cli` (default features) and `swift build -c release --package-path mac`,
      for arm64 only;
   2. assembles `mac/build/Rawflow.app` (git-ignored). It holds `Contents/MacOS/RawflowApp` (not `Rawflow`: APFS is case-insensitive and would clash with `rawflow`), `Contents/MacOS/rawflow`,
      `Contents/Info.plist`, and `Contents/Resources/` with `themes.json` and `keys.json` copied from
      `design/themes.json` and `app/src/keys.json`;
   3. signs nothing. The binaries keep the ad-hoc signature the linkers give them (§6, assumed enough to launch on
      Apple Silicon).

   Developer ID signing, notarisation and a universal build are Phase 7 and the owner's; the bundled `rawflow` binary
   is one of the binaries Phase 7 signs. The client finds serve with
   `Bundle.main.url(forAuxiliaryExecutable: "rawflow")`. Tests read the two JSON files from the repo through
   `#filePath`.
3. **Window.** One main window, at least 1100 × 700 points (S09 §2.10). The client reads the open view again when the
   window gains focus and after an `E_LIBRARY_BUSY` command later succeeds (S09 §2.6). The Tauri app and `Rawflow.app`
   on one library coordinate only through the core busy codes (S09 §2.10).

### 2.13 Native UI rules

**Mac app:** changed by S15 §3.1: the floating action bar, tool rail and versions strip in items 2 to 4 are gone.

1. **Tokens.** Colours come only from `design/themes.json` tokens (ENGINEERING §3.4), loaded at runtime from the bundle
   and never copied into Swift as hex.
   - **Theme:** the default is `themes.json`'s `"default": "darkroom/dark"` (`themes.json:18`), which is newer than
     `design/HANDOVER.md:112` (`studio`). The first slice has no theme picker: the theme comes from that default.
   - **Appearance:** from the synced `theme` setting (S09 §3.7):
     - `system` follows `colorScheme`, and `colorSchemeContrast == .increased` selects `high-contrast`;
     - `light`, `dark` and `high-contrast` are explicit;
     - an explicit `light` stays light under increased contrast (`HANDOVER.md:111-114`).
   - The theme is applied before the first window draws, and changes on `settings_changed` and on a system appearance
     change. (`S14-A17`)
2. **The photo surround** is the solid `photo-surround` token (R=G=B), with no tint, gradient, material, blur, shadow or
   glass on or around it (`HANDOVER.md:121`). That covers the canvas and the before/after divider. One exception (owner,
   2026-12-13): the floating action bar over the canvas (undo, redo, before) is a Liquid Glass capsule on macOS 26 and
   `.regularMaterial` on macOS 15. Its buttons are icons with no text, and under reduce transparency it is solid
   `surface`. (`S14-A21`, `S14-A32`)
3. **Liquid Glass on the chrome, never on the photo** (owner, 2026-12-13, replacing "glass only behind the rail").
   All glass code lives in `mac/Sources/Rawflow/Chrome.swift`. On macOS 26 (`#available`), the chrome uses:
   - **The window toolbar.** The header is the window's own `.toolbar` (Library/Edit segment, title and file
     name, Export), so the system draws Liquid Glass and keeps its text legible. On macOS 15 it is the standard
     toolbar.
   - **Tool-rail buttons.** These are icon-only. Off buttons are interactive `.glassEffect` in a
     `GlassEffectContainer`. The on button keeps a solid `accent` fill with an `onAccent` icon, because a glass
     tint fades in an inactive window. The rail backdrop is solid `surface`, so there is no glass on glass. On
     macOS 15 the backdrop is `.regularMaterial` and the on button is the same solid fill.
   - **The floating action bar** (item 2): an interactive glass capsule.
   - **State-card buttons.** Retry, Restart and Quit use `.glass` / `.glassProminent`; on macOS 15 they use
     `.bordered` / `.borderedProminent`.
   - **Text.** Text sits on glass only in system-drawn controls (the toolbar and glass button styles).
     `check_contrast.py` cannot check those, so S14-A21's screenshots are the check.
   - The right panel, filmstrip, footer and history list use solid `surface` or `bg`.
   - **Reduce transparency:** when `accessibilityReduceTransparency` is on, the rail backdrop is solid `surface` too,
     with no glass or material anywhere.
   - Icons are SF Symbols, each with an accessibility label (blueprint §6.1a). (`S14-A21`, `S14-A36`, `S14-A37`)
4. **Focus, motion and VoiceOver.**
   - A visible 2 px focus ring in the `text` colour, at least 3:1 (`HANDOVER.md:123`).
   - When `accessibilityReduceMotion` is on, nothing animates: every animation `UIPolicy` hands out is `nil`.
   - Focus order: top bar, presets, tool strip, versions strip, photo, action bar, right panel top to bottom, filmstrip, help line
     (S10 §2.7.3, `S10-views.md:207`). S10-A39 is the Tauri test; S14-A36 checks the native order as data and
     S14-A38 in the real window.
   - Click targets are at least 24 × 24 points.
   - Status is shown as icon plus text.
   - Live messages (commit, undo, redo, errors) use `AccessibilityNotification.Announcement`.
   - Photo alt text is the file name and its states.
   - With VoiceOver and with Full Keyboard Access on, every control of the Edit view is reachable and named.
   - Text size: macOS has no system-wide Dynamic Type for most apps; sizes come from the tokens. §7 Q11.
   (`S14-A36`, `S14-A38`)
5. **Keys** come from `app/src/keys.json` (S10 §2.5).
   - Every key is also a menu item. Actions outside this slice keep their menu items, shown disabled, so the menus do
     not change when later slices land. ⌘ combinations are `.keyboardShortcut` items in `.commands`. A bare key is shown
     as menu text only and is never a key equivalent, because a key equivalent would take it from text fields; it is
     handled with `.onKeyPress` on the focused canvas or filmstrip.
   - In a text field, bare keys type, and ⌘Z, ⇧⌘Z, ⌘A, ⌘C, ⌘V and ⌘X stay with the field (S10-A32).
   - Nothing fires while a modal is open (S10-A48).
   - A key and its menu item within 100 ms run the action once (`keys.ts:113`).
   - On a focused slider, plain arrows belong to the slider. (`S14-A18`)
6. **Sliders** are native `Slider`s with a label, value text and `.accessibilityValue`. Arrows move by the panel
   `step`, and ⇧ by 10 steps. Backspace or a double-click resets. A typed value field commits on Enter and reverts on
   Esc (S10 §2.2, `HANDOVER.md:125`). (`S14-A38`)
7. **Text from data** (preset names, file names, history labels) is drawn with `Text(verbatim:)`, so markdown in a name
   is never interpreted (S09 §3.8 "Text"). (`S14-A37`)
8. **Security.**
   - The app itself makes no network request; the core does, for what the person asks (S09 §3.8).
   - It writes no file; serve and the core write. Its own diagnostics go to the unified log (`os.Logger`).
   - It reads only the bundle's resources, the ring file, and the thumbnail paths `library_thumbnail` returns (under
     `<cache_dir>/thumbs/`).
   (`S14-A37`)

### 2.14 Edit view states (ENGINEERING §3.5; text from S10 §2.7.3 unless this sheet gives it)

| State | What the user sees | Next step |
|---|---|---|
| loading | serve starting or migration running: a progress line with "done of total". Photo opening: the base thumbnail at once, then the embedded JPEG frame, then rendered frames (S03 §2 row 22); a spinner on the photo after 200 ms | wait |
| empty | photos exist but none is open: "Choose a photo in the filmstrip, or press G for the grid." (G is inert until the Library slice). No photo in the library: §7 Q6 | choose a photo |
| error | a core error on the photo: its S09 §3.4 banner with its action. Serve stopped: §2.7 item 4. Protocol mismatch: §2.3 item 5, Quit only. Start failure: S01's text with Quit, and Retry for `E_LIBRARY_BUSY` and a failed migration | the banner's action; Restart; Retry; Quit |
| partial | the photo renders but a side part failed (look thumbnails, history, a filmstrip thumbnail): that part shows its `message`, or S04's "cannot open" tile, and the rest works | keep editing |
| offline | the photo's folder is unplugged: the base thumbnail with the "Offline" badge; edits still commit (S10 §2.7.3) | reconnect the drive |
| edit in progress | normal editing: frames follow the slider and history grows on each commit | — |

The owner gets screenshots of the real window in each of the six states (`S14-A22`).

### 2.15 Dependencies and `unsafe` (ENGINEERING §2.10, §2.12)

| Item | Replaces / why | Licence | New crates in the lock |
|---|---|---|---|
| `memmap2` 0.9.12, direct dependency of `rawflow-api` (feature `serve`) | the shared-memory map; std has no mmap, and `FileExt::write_at` would add one kernel copy per frame | MIT OR Apache-2.0 (to be read at the source in the N1 report) | none: already there through rawler |
| `schemars` 0.8.22, optional (`schema`) in core, api and cli | JSON Schema for the Swift types; ts-rs emits TypeScript only | MIT (to be read at the source) | none: already there through Tauri |
| `quicktype`, exact pin in `mac/tools/package.json` | the Schema → Swift `Codable` generator; a build tool, not shipped | Apache-2.0 (to be read at the source) | npm only, no Cargo change |
| `mac/tools/commands.mjs` | the command and event tables in Swift; quicktype does not read the `commands` map | ours, GPL-3.0-or-later | none |
| Swift packages | none; the app uses SwiftUI, Foundation, `os` and Darwin only | — | — |
| `mac/Sources/RawflowAtomic` (C target, one `static inline` function) | the acquire load of the ring's `gen` at a raw address in the shared map (§2.5 item 9); Swift's `Atomic` cannot overlay one | ours, GPL-3.0-or-later | none |

`unsafe`: §2.5 item 12, the only two items. No public API of `rawflow-core` changes except the new `edit::panel()`,
`Panel` and its types (`edit::range` stays `pub(crate)`).

### 2.16 Tests and gates

1. **Rust homes.** Names start `s14_aN_`.
   - `crates/cli/tests/serve.rs` spawns the built `rawflow` binary with temp `RAWFLOW_DATA_DIR` and
     `RAWFLOW_CACHE_DIR`. It holds the cases that need a real process: exit codes, the ring file on disk, stdout
     closing.
   - `crates/api/tests/fp_serve.rs` runs `api::serve::run` in process, on in-memory pipes, with failpoints set by
     `failpoint::set` (S11 §2.2). A spawned binary can read only `abort` from the environment (S11 §2.3), so every
     failpoint case that needs `Call`, `Panic` or `Error` lives here. It runs with
     `--features serve,failpoints -- --test-threads=1`, and its failpoints are those of §3.6.
   - `crates/api/src/serve/ring.rs` has a `#[cfg(test)]` module for the ring's unit cases.
   - `crates/api/tests/registry.rs` and `crates/api/tests/mac_fixtures.rs` hold the registry and fixture cases.
   - `crates/cli/tests/schema.rs` (`#![cfg(feature = "schema")]`) and `crates/cli/tests/deps.rs` (it runs
     `cargo tree` through `env!("CARGO")`) hold the schema and dependency cases.
   - The `edit::panel` cases live in a `#[cfg(test)] mod panel_tests` inside `crates/core/src/edit.rs`, because
     `edit::range` is `pub(crate)` and an integration test in `crates/core/tests/` cannot call it. The `cases` check
     reads `crates/**`, so it counts them.
2. **Swift homes.** `mac/Tests/RawflowKitTests/`, using Swift Testing `@Test` functions named `s14_aN_…`. Tests that
   spawn serve take the binary from `RAWFLOW_SERVE_BIN` (a debug build, §2.9). Without it, that half calls the S11 §4
   skip, which panics under `RAWFLOW_NO_SKIP=1`.
3. **Gates** (the same commands in ENGINEERING §1, S11 §2.11 and CLAUDE.md):
   - `cd mac && swift build -c release && swift test`;
   - `mac/tools/gen.sh`, then `git diff --exit-code mac/` (Swift types match the core schema);
   - `cargo test -p rawflow-cli --features schema` (the schema drift case, S14-A11);
   - `cargo test -p rawflow-api --features serve,failpoints -- --test-threads=1` for `fp_serve.rs`;
   - no panics and no stray `unsafe`: the `#![deny(...)]` attributes of §2.5 item 12, which the existing
     `cargo clippy --all-targets -- -D warnings` gate enforces.
4. **Case bookkeeping.** S14's ids have S11 §3.3 rows and, for the manual ones, S11 §5a rows, added with this sheet.
   The `cases` check (S11 §2.1) needs two changes in `crates/core/tests/cases.rs`. They are the first code task of
   Phase N1 and land before any S14 test (`S14-A40`):
   - it also walks `mac/Tests/**/*.swift` and counts a function `func s14_aN_…` whose attribute line above is
     `@Test` without `.disabled`;
   - it reads Phase N1 in §3.3 and in `exited_phase` (§7 Q7) as the decimal `5.5`. The S14 rows carry `5.5`, so
     they are checked once `exited_phase` is 5.5 or later and ignored while it is 5.

## 3. Data and API contract

### 3.1 Messages (one JSON object per line, UTF-8, `\n`-terminated)

| Message | Direction | Shape | Notes |
|---|---|---|---|
| Request | client → serve | `{"v":1,"id":7,"cmd":"library_state","req":{"hash":"…"}}` | `v` u32, `id` u64 ≥ 1, `cmd` a registry name, `req` the command's request type (from the schema's `commands` map) or `null`; `deny_unknown_fields` |
| Reply, success | serve → client | `{"id":7,"ok":{…PhotoState…}}` | `ok` is the `commands` map's `res` type; Job rows answer a `JobId` number; Raw rows answer a `FrameRef` |
| Reply, error | serve → client | `{"id":7,"err":{"code":"E_DOC_RANGE","message":"…","detail":{"path":"basic.exposure_ev","value":99,"lo":-3,"hi":3}}}` | S09 `IpcError` unchanged; `id` is the request's whenever it can be read (§2.3 item 4) |
| Protocol error | serve → client | `{"id":0,"err":{"code":"E_IPC_ARG","message":"Something went wrong. Please try again.","detail":null}}` | only a line with no readable `id`, or over 8 MiB (§2.3 item 4) |
| Event | serve → client | `{"event":"job_done","payload":{"kind":"scan","job":9,"result":{"kind":"scan","value":{…}}}}` | names and payloads of S09 §3.5 (`jobs.rs:156`); never `menu`; no `v` (§2.3 item 5) |
| `serve_ready` | serve → client, always first | `{"event":"serve_ready","payload":{"protocol":1,"supported":[1],"pid":4242,"ring":"/…/serve/4242-frames.bin","slots":4,"slot_bytes":26230784,"backend":{…Backend…}}}` | serve-only event (`ServeReady`); before it serve answers nothing |
| `FrameRef` | inside `ok` | `{"slot":3,"gen":12,"len":6828832,"count":1,"request_id":41,"session":2,"w":1600,"h":1067,"kind":0,"backend":0,"embedded":false,"ms":6.1}` | `len` = payload bytes; `kind` 0 main, 1 hover, 2 explain, 3 look; `backend` 0 GPU, 1 CPU (S09 §3.6); validated by the client (§2.5 item 10) |

### 3.2 First-slice commands (S09 §3.1 rows; the Swift client calls only these)

| Group | Commands | Kind |
|---|---|---|
| Start-up | `library_migrate_v1`, `settings_get`, `local_get` | J; Q; Q |
| Photo | `library_query`, `library_thumbnail`, `library_state`, `preview_backend`, `preview_open`, `preview_close` | Q |
| Render | `preview_render`, `preview_look_thumbs` (Raw → `FrameRef`); `preview_histogram`, `edit_before_doc` | Q |
| Edit and history | `library_commit`, `library_undo`, `library_redo`, `library_reset`, `library_restore`, `library_history`, `edit_origin_label`; S15 §3.7: `library_history_rows`, `library_history_go`, `library_history_name`, `library_history_doc` | Q |
| Presets, panel | `preset_list`, `edit_panel` (new, §3.4) | Q |

### 3.3 Frame ring (`<cache_dir>/serve/<pid>-frames.bin`; all little-endian)

| Item | Value |
|---|---|
| Folder | `<cache_dir>/serve/`, mode 0700 |
| Slots | 4 |
| Slot stride | 26,230,784 bytes: 16 + 26,214,432, rounded up to a 16 KiB page (1601 pages) |
| File length | 104,923,136 bytes, written in full with zeros at start (not sparse), never truncated |
| Slot bytes 0–7 | `gen` u64: 0 while being written, else the write's generation (global, from 1) |
| Slot bytes 8–15 | `len` u64: payload bytes |
| Slot bytes 16 … 16 + `len` − 1 | payload: one or more S09 §3.6 frames (32-byte header + RGBA8), back to back |
| Slot of a write | `(gen − 1) mod 4`, with `gen` taken under the ring mutex |
| Write order (under the mutex) | take `gen = G`, store `gen = 0`, release fence, `len` and payload, release fence, store `gen = G` |
| Read order (client) | validate the reply; `gen == G`?, acquire fence, `len` equal?, copy `len` bytes, acquire fence, `gen == G`?; validate the frame headers; if any check fails the frame is dropped |
| Lifetime | created with mode 0600 and an exclusive lock at start; deleted on exit; a lockable stale file is deleted at the next start |

### 3.4 The panel type (`edit::panel() -> Panel`; Serialize, Deserialize, TS, JsonSchema)

| Type | Fields |
|---|---|
| `Panel` | `sections: Vec<PanelSection>`, `strength: PanelControl` (the strength slider has no section, `group: null` in `controls.ts`) |
| `PanelSection` | `id: String` (a `Group` name: `light`, `wb`, `colour`, `detail`, `effects`, `geometry`, `optics`, in that order), `label: String` (S10 §2.2) |
| `PanelSection.controls` | `Vec<PanelControl>` in S10 §2.2 order |
| `PanelControl` | `id: String` (the S01 path, or a composite id such as `curve`), `label: String`, `front: bool`, `kind: ControlKind`, `fields: Vec<String>` (the S01 paths the control owns, in order: Reset makes each absent and a use of any counts as a use of the control; empty for `auto`), `group: Option<String>` (a heading shared with its neighbours), `short: Option<String>` (the name shown under that heading or tab), `track: Option<Vec<[u8; 3]>>` (the colours of a slider's track, sRGB, evenly spaced from low to high, S10 §2.2) |
| `ChoiceOption` | `value: String` (the serde name written to the document), `label: String` |
| `ControlKind` (tag `kind`, snake_case) | `slider { lo: f64, hi: f64, step: f64, default: Option<f64> }` with `(lo, hi) == edit::range(id)`; `switch { default: bool }`; `choice { default: String, options: Vec<ChoiceOption> }` (`basic.wb_preset`, option values = `WbPreset` names); `hsl { tabs: Vec<PanelSection> }` (tabs `h`, `s`, `l`, one slider per hue); `split_tone { controls: Vec<PanelControl> }` (the colour-grading sliders); `curve`, `crop`, `rotate`, `wb_picker`, `auto` (composites with no data; the curve is edited through `edit_curve`, rotate through `edit_rotate`, crop through `edit_crop_nudge`); `retouch` (no data; owned by the retouch tool, never drawn in the panel, S10 §2.2) |

### 3.5 `rawflow serve` command line

| Form | Effect | Exit |
|---|---|---|
| `rawflow serve` | runs the protocol on stdin/stdout until end of input; `--json` and `--shoot` are ignored | 0 after a clean quit; 1 when the ring cannot be created or filled (one stderr line), or after a stdout write error; 2 on a usage error. A log that cannot open is not a start failure (§2.8 item 2) |
| `rawflow serve --schema <path>` | only in a build with `--features schema`; writes the JSON Schema to `<path>` and exits | 0; 1 if `<path>` cannot be written |
| Environment | `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR`, `RAWFLOW_NO_GPU` as everywhere | — |

The Swift app takes one flag of its own, `--perf` (§4). A debug build of it also reads `RAWFLOW_SERVE_BIN` (§2.9).

### 3.6 Failpoints (S11 §3.4 rows; the preview ones follow the existing `preview.*` names, such as `preview.lane_free` at `preview.rs:306`; the rest follow the S11 rule `<function>.<before|mid|after>_<step>`)

| Name | Case | Place | Action |
|---|---|---|---|
| `preview.before_render` | S14-A3 | `preview::Engine::render_doc`, after the lane is entered, before the render | Call: signal the test, then block until it releases |
| `preview.lane_wait` | S14-A3 | `Session::enter`, when a request takes the waiting slot | Call: signal the test |
| `scan.after_row` (S11's, new actions) | S14-A4, S14-A10 | after each `pending_files` row is committed | Call: block until released (A4); block 30 s ignoring cancel (A10 second half) |
| `dispatch.before_call` | S14-A7, S14-A34 | `api::dispatch`, inside `guard`, before the command body | Panic (A7); Call: block until the process ends (A34) |
| `ring_create.mid_fill` | S14-A31 | `Ring::create`, after the first 1 MiB chunk is written | Error (`ENOSPC`) |

### 3.7 Wire types (`crates/api/src/serve/protocol.rs`, module `api::serve::protocol`; Serialize, Deserialize, JsonSchema)

| Type | Fields |
|---|---|
| `Request` | `v: u32`, `id: u64`, `cmd: String`, `req: serde_json::Value`; `deny_unknown_fields`. The `commands` map gives `req`'s type per `cmd` |
| `ReplyLine` | `id: u64` and exactly one of `ok: serde_json::Value` or `err: IpcError` |
| `EventLine` | `event: String`, `payload: serde_json::Value`; the `events` map gives the payload type per name |
| `ServeReady` | `protocol: u32`, `supported: Vec<u32>`, `pid: u32`, `ring: PathBuf`, `slots: u32`, `slot_bytes: u64`, `backend: Backend` |
| `FrameRef` | `slot: u32`, `gen: u64`, `len: u64`, `count: u32`, `request_id: u64`, `session: u64`, `w: u32`, `h: u32`, `kind: u8`, `backend: u8`, `embedded: bool`, `ms: f64` |

`Reply` (§2.1 item 2) is the in-process result of `dispatch`; it is not on the wire.

## 4. Performance budgets

Budgets are measured and recorded, never asserted by a test (S03 §2 row 24). They are checked on the owner's Mac at
phase exit (S11 §2.7). Numbers are recorded as measured (CLAUDE.md).

| Budget (p95, 1600 px `Fit`, owner's M1 Pro, idle) | Value | Source |
|---|---|---|
| slider step → pixels on screen | ≤ 50 ms to pass; goal ≤ 16 ms | S03 §3.5, blueprint |
| of which GPU render + readback | ≤ 15 ms | S03 §3.5 |
| of which transport + draw + frame wait | ≤ 20 ms (was K2's raw IPC, 17 ms) | S03 §3.5, re-budgeted here: |
| — handoff = (request written → frame copied out in Swift) − `Frame.ms` | ≤ 5 ms | new; it covers the request line, the copy into the ring, the reply line and the copy-out |
| — copy-out of one 6.8 MB frame | ≤ 2 ms (estimate ~1 ms, unmeasured) | new |
| — draw and display wait | the rest | — |
| serve start → `serve_ready`, including the ring fill of §2.5 item 2 | recorded, no budget yet | new; unmeasured |

The bytes are copied three times per frame: engine to `Vec` (`commands.rs:1147`), `Vec` to slot, and slot to the
Swift buffer. Each is estimated at no more than 1 ms at 6.8 MB. If handoff misses its budget, the next step is writing
the frame straight into the slot; that needs a before-and-after record in `docs/spikes.md` (blueprint §3.6 rule 0).

**How it is measured.** `Rawflow --perf` adds a footer readout over the last 100 frames: slider→pixels, round trip,
engine `ms`, handoff and copy-out (p50 and p95), plus display hitches. "Pixels" means the frame's image is committed and
the next display refresh has fired. It also adds a menu item that sweeps Exposure at 120 events per second for 3 s
through the same path as a drag (like K7's `bench.sh`). On quit it writes one JSON summary line to stdout, with the
serve start time. While a sweep runs, the app holds a `ProcessInfo` activity assertion, so App Nap cannot stall it
(K7b run 3). The owner runs it on an idle Mac, adds load average and thermal state, and records the result in
`docs/spikes.md` and STATE (`S14-A23`). The same run records disk writes to the ring file during the sweep and at
start (`fs_usage` or `iostat`; §6, §7 Q5).

**Measured so far** (`docs/spikes.md` K7, K7b; both on loaded machines, so neither is a verdict):

| Spike | slider→image p95 | Other | Conditions |
|---|---|---|---|
| K7 (one slider, one request in flight, 3 MB frames over the pipe) | best 60.9 ms, worst 306.7 ms; missed in every run | round trip − engine about 4–18 ms at p50; Python pipe check: round trip p95 39.80 ms, engine p95 19.46 ms | load average 20–27 on 8 cores |
| K7b (Edit layout, two serve processes, ~5 MB frames over the pipe) | 466.8–1362.2 ms (one stalled run: 17,074.3 ms) | pipe body read p50 37–187 ms; after review fixes p95 813.3 ms | load average 37–90 on 8 cores |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S14-A1 | `rawflow serve` writes `serve_ready` first, with `protocol` 1, `supported` `[1]`, the ring path, `slots` 4 and `slot_bytes` 26230784, also when the test writes a request to stdin before serve has started. `{"v":1,"id":5,"cmd":"library_state","req":{"hash":H}}` answers `{"id":5,"ok":…}` equal to `api::library_state` called directly on the same library; `preview_backend` with `"req":null` answers a `Backend`; two requests sent together, the slower first, are both answered and matched by `id`. Test `s14_a1_envelope_round_trip` (`crates/cli/tests/serve.rs`). |
| S14-A2 | Each of these answers `E_IPC_ARG` with S09's generic message and the request's own `id`, writes nothing, and a following `library_state` still answers: an envelope with an extra key `"x":1`; `"v":2`; `"cmd":"nope"`; `library_state` with `"req":{"hash":5}` (S09-A7); `req` with an unknown field. A line `not json`, a line `{"id":"7"}` and a line of 9 MiB each answer `{"id":0,"err":{"code":"E_IPC_ARG",…}}`. Test `s14_a2_strict_envelope` (`crates/cli/tests/serve.rs`). |
| S14-A3 | Render 4 is held at `preview.before_render`. The test sends render 5 and waits until `preview.lane_wait` signals that 5 holds the waiting slot; then it sends render 6. 5 answers `{"err":{"code":"E_PREVIEW_SUPERSEDED","message":""}}`; after release, 4 and 6 answer `FrameRef`s; a render 3 sent after 6 answers `E_PREVIEW_SUPERSEDED` at once; a hover 1 during this is answered with `kind` 1. Each step waits on a signal, never on a sleep. Test `s14_a3_superseded_reply` (`crates/api/tests/fp_serve.rs`). |
| S14-A4 | With both job slots held at `scan.after_row` (a `library_scan` of each of two folders, the pool at 2 slots as in S09-A13), `library_state` and `preview_render` each answer before either job is released. Test `s14_a4_quick_answers_during_job` (`crates/api/tests/fp_serve.rs`). |
| S14-A5 | A `library_scan` over a folder of 3 files: every `job_progress` and the `library_changed` line come before its `job_done`; `job_done` carries `kind` `scan` and the `ScanReport`; no `menu` event is ever sent. Test `s14_a5_job_event_order` (`crates/cli/tests/serve.rs`). |
| S14-A6 | `ServeClient` given `job_progress` and `job_done` for job 9 before the reply that returns `JobId` 9 applies both when the reply arrives, in order; events for a job id it never receives are dropped after quit. Test `s14_a6_buffers_unknown_job_events` (`mac/Tests`). |
| S14-A7 | `dispatch.before_call` set to Panic for `library_state` answers `E_INTERNAL`; the log holds `E_INTERNAL panic` with a backtrace; the next `library_state` answers `ok`; `run` is still running. Test `s14_a7_panic_is_internal` (`crates/api/tests/fp_serve.rs`). |
| S14-A8 | Ring: a write of a 1600×1067 frame gives a slot whose bytes 16.. equal `frame_bytes` of that frame and whose `gen` equals the reply's; 9 writes reuse slot 0 with a higher `gen`; 16 threads each writing 50 frames of distinct fill bytes leave every slot with a payload whose fill matches the frame its `gen` names, and the published `gen` values of one slot only rise. Reader rule: `FrameRing` copies a slot whose `gen` matches; a slot whose `gen` changes between the two checks (fixture file rewritten during the copy by the test) or is 0 gives "dropped", never a frame. Tests `s14_a8_ring_generation` (unit test in `crates/api/src/serve/ring.rs`) and `s14_a8_frame_ring_tear_dropped` (`mac/Tests`). |
| S14-A9 | After `serve_ready` the `serve/` folder has mode 0700 and the ring file exists with mode 0600, length 104,923,136 and allocated blocks (`MetadataExt::blocks() × 512`) of at least that length; after stdin closes and serve exits it is gone. A stale `<pid>-frames.bin` that is not locked is deleted at start; one locked by another running serve stays. A serve killed with SIGKILL leaves its file, and the next serve start deletes it. Test `s14_a9_ring_file_lifetime` (`crates/cli/tests/serve.rs`). |
| S14-A10 | Closing the input while a `library_scan` held at `scan.after_row` runs: serve sets its cancel flag, sends `job_done` with `ScanReport.cancelled` true, deletes the ring file and `run` returns a clean exit within 10 s; with a job that ignores cancel, `run` returns within 10 s plus 1.5 s and logs it as abandoned. Test `s14_a10_quit_cancels_jobs` (`crates/api/tests/fp_serve.rs`). |
| S14-A11 | `cargo test -p rawflow-cli --features schema` regenerates the schema into a temp file and compares it byte for byte with `mac/schema/rawflow.schema.json`; adding a field to `CommitReq` without re-running `gen.sh` fails it. The schema rejects (`additionalProperties: false`) an unknown key in `Request`. Its `commands` map has exactly the names of `api::commands()` except `share_qr_png` (§2.10 item 2), each with `req`, `res` and `kind` matching `schema_table()` (`library_state` → `HashReq`, `PhotoState`, `quick`); its `events` map has every S09 §3.5 name but `menu`, plus `serve_ready`. Test `s14_a11_schema_is_current` (`crates/cli/tests/schema.rs`). |
| S14-A12 | In `Generated.swift` and `Commands.swift`, the header's schema SHA-256 equals the SHA-256 of `mac/schema/rawflow.schema.json`, and the header's body SHA-256 equals the SHA-256 of the file below the header, so a hand edit fails the test. Test `s14_a12_generated_matches_schema` (`mac/Tests`), plus the CI drift step (`gen.sh`, then `git diff --exit-code mac/`), which catches a generator change. |
| S14-A13 | `cargo tree -p rawflow-cli -e normal` lists neither `ts-rs` nor `schemars`; with `--features schema` it lists `schemars` and no `ts-rs`; `cargo tree -p rawflow-app` still lists `ts-rs`. Test `s14_a13_cli_tree_has_no_generators` (`crates/cli/tests/deps.rs`). |
| S14-A14 | Every `slider` in `edit::panel()` has `(lo, hi) == edit::range(id)` and, when its default is not `null`, a default inside it; every id that is an S01 path and whose default is not `null` is accepted by `EditDoc::set(id, value)` on an empty document, where `value` is its default in the §2.11 item 7 form; sections are `light, wb, colour, detail, effects, geometry, optics` in order; the panel equals the committed fixture `crates/core/tests/fixtures/panel.json`. Test `s14_a14_panel_matches_validator` (`crates/core/src/edit.rs`, `mod panel_tests`). An app test `S14-A14 controls.ts matches panel.json` compares `app/src/controls.ts` with the same fixture, and `s14_a14_edit_panel_through_serve` (`crates/cli/tests/serve.rs`) checks that `edit_panel` answers the same JSON. |
| S14-A15 | After the extraction every `app/src-tauri/tests/*` test and `bindings_are_current` pass unchanged; `git diff app/src/bindings` is empty; `api::commands()` equals the fixture of names and kinds recorded before the move (68 rows at `8979c63`, or the rebased count), plus `edit_panel`. Test `s14_a15_registry_unchanged` (`crates/api/tests/registry.rs`). |
| S14-A16 | Fixtures made from real core values (`PhotoState`, `Vec<HistoryEntry>`, `Histogram`, `Vec<PresetEntry>`, `Panel` with every `ControlKind` variant, `IpcError` with and without `detail`, a `job_done` of each `JobResult` variant the slice meets, `FrameRef`, `ServeReady`, one of each event) are current: `crates/api/tests/mac_fixtures.rs` regenerates them and compares bytes, and writes them to `mac/Tests/Fixtures/` under `RAWFLOW_BLESS=1`. The Swift test decodes each with the generated types into the generated enum case (not a struct of optionals), re-encodes it, and gets equal JSON values. Tests `s14_a16_fixtures_current` (`crates/api/tests/mac_fixtures.rs`) and `s14_a16_protocol_decodes_fixtures` (`mac/Tests`). |
| S14-A17 | `ThemePalette` for `darkroom`: `system` + dark gives the `dark` variant; `system` + light gives `light`; `system` + increased contrast gives `high-contrast`; explicit `light` + increased contrast stays `light`; every token resolves to its `themes.json` value and `photo-surround` has R=G=B. Test `s14_a17_theme_tokens_per_appearance` (`mac/Tests`). |
| S14-A18 | `KeyRouter`: `Z` with a text field focused does nothing; with the canvas focused it sends the fit ↔ 1:1 action; ⌘Z in a text field stays with the field; nothing fires while a modal is open; a key and its menu item within 100 ms run once; no `keys.json` key is ⌘Q, ⌘W, ⌘H, ⌘M, ⌘Tab or ⌘Space, and no bare key is registered as a key equivalent. Test `s14_a18_keys_ignored_in_text_fields` (`mac/Tests`). |
| S14-A19 | The client's lane filter given main frames of session A with ids 5 then 4 passes only 5; after switching to B, A's late frame 40 is dropped and B's 1 passes; with main 40 passed, hover 3 passes and a hover 2 after it is dropped; an `E_PREVIEW_SUPERSEDED` reply produces no user-visible message; a torn frame (A8) is dropped. Test `s14_a19_lane_drop_rule` (`mac/Tests`). |
| S14-A20 | With a fake clock: a 10-step drag sends `dragging: true` and at most one render per display refresh; exactly one `dragging: false` render follows 150 ms after the last change, or at release if sooner; on the GPU backend one histogram ask follows each drawn main frame with at most one in flight; on the CPU backend none during the drag and one 150 ms after it. Test `s14_a20_drag_and_histogram_schedule` (`mac/Tests`). |
| S14-A21 | Manual (owner): in the real window, in every appearance, no glass, material, blur, tint or shadow lies on or around the photo surround, except the floating action bar's glass capsule; glass appears only where §2.13 item 3 lists it; text on glass appears only in system-drawn controls and stays legible; reduce transparency leaves no glass. S11 §5a row. **Mac app:** changed by S15 §3.1 (no action bar). |
| S14-A22 | Manual (owner): screenshots of the release `Rawflow.app` in each §2.14 state (loading, empty, error, partial, offline, edit in progress) in the default theme and in high contrast; the owner judges the look. S11 §5a row. |
| S14-A23 | Manual (owner): `Rawflow --perf` sweep on an idle Mac; slider→pixels, handoff and copy-out p50 and p95, serve start time, load average, thermal state and ring-file disk writes recorded as measured in `docs/spikes.md` and STATE, with the owner's feel verdict beside the Tauri app. S11 §5a row. |
| S14-A24 | `Rawflow.app` from `bundle.sh` holds `Contents/MacOS/rawflow` and the two JSON resources; launched from Finder with a temp `RAWFLOW_DATA_DIR`, it opens a sample photo, changes Exposure, commits, undoes, redoes and shows two history entries, the initial one and the edit, with the cursor on the edit (undo and redo move the cursor and add no entry, S01 §2.10; amended 2026-12-13, the sheet first said three; owner accepted); after quit and relaunch the last state is there. Manual (owner), S11 §5a row, plus test `s14_a24_edit_round_trip_through_serve` (`crates/cli/tests/serve.rs`) doing the same command sequence through serve on a fixture JPEG. |
| S14-A25 | With an unwritable `RAWFLOW_DATA_DIR`, serve still writes `serve_ready`; its stderr holds one line saying the log cannot open; `library_state` answers the library's open error (S09 §2.8; `E_LIBRARY_IO` expected for an unwritable folder, checked against `Library::open` when built); the process keeps running until stdin closes, then exits 0. In a normal run, an `E_DOC_PARSE` from `library_commit` puts a scrubbed line with the code in `<data_dir>/logs/rawflow.log`, and serve's stderr stays empty. Test `s14_a25_serve_logs_to_file` (`crates/cli/tests/serve.rs`). |
| S14-A26 | A serve killed with SIGKILL: the client shows "The rawflow engine stopped. Restart it to keep editing." with Restart and Quit; Restart starts a new serve and reopens the photo. Test `s14_a26_restart_after_serve_dies` (`mac/Tests`, needs `RAWFLOW_SERVE_BIN`). |
| S14-A27 | Replaying `crates/cli/tests/fixtures/serve/v1.jsonl` (requests and replies recorded on a fixture library when serve is first built, with `RAWFLOW_BLESS=1`) gives, for each request, a reply that holds every recorded key with its recorded value, ignoring `ms`, paths under the temp dirs and keys added since. Test `s14_a27_old_protocol_fixture` (`crates/cli/tests/serve.rs`). |
| S14-A28 | Every name in `api::commands()` dispatches through serve (a request with a wrongly typed `req` answers `E_IPC_ARG`, never "unknown command"), and `edit_panel` is among them. Test `s14_a28_dispatch_covers_registry` (`crates/cli/tests/serve.rs`). |
| S14-A29 | `preview_look_thumbs` with 3 preset ids at `long_edge` 160 answers one `FrameRef` with `count` 3 whose slot holds 3 frames, each walkable by its own header, `kind` 3. Test `s14_a29_look_thumbs_one_slot` (`crates/cli/tests/serve.rs`). |
| S14-A30 | A ring built with a 1 MiB slot, given a 2 MiB payload, refuses it with `E_INTERNAL`, logs the size as a bug, changes no slot, and then accepts a 0.5 MiB payload. Test `s14_a30_oversize_payload` (unit test in `crates/api/src/serve/ring.rs`). |
| S14-A31 | With `ring_create.mid_fill` set to Error, `run` returns the start error before it writes `serve_ready`, with one stderr line naming the ring path and the error, and no `*-frames.bin` is left in the folder; the CLI maps it to exit 1. Test `s14_a31_ring_fill_failure` (`crates/api/tests/fp_serve.rs`). |
| S14-A32 | `FrameRing` given, one at a time: `slot` 4 of 4; `len` 0; `len` = `slot_bytes` − 15; an in-slot `len` other than the reply's; a header with `w` 0; a header with `w` = `h` = 2^31 (overflow); `count` 3 with only 2 frames; a sum of frame sizes 1 byte short of `len`; a first header whose `request_id` differs from the reply's. Each gives "dropped" with an error log line, never a trap and never a frame; a valid `FrameRef` after them still gives its frame. Test `s14_a32_malformed_frame_ref_dropped` (`mac/Tests`). |
| S14-A33 | `ServeClient` on a fake transport: a request is waiting when the process stops; on Restart it fails with "engine stopped", the old mapping is gone before the new process starts, and a `FrameRef` delivered on the old pipe after that is never read from the new mapping. Test `s14_a33_restart_discards_old_replies` (`mac/Tests`). |
| S14-A34 | With `dispatch.before_call` blocking one `library_state` forever, closing the input makes `run` return within `QUIT_WAIT` + `REQUEST_WAIT` + 0.5 s (11.5 s), logs the abandoned request, and deletes the ring file. Test `s14_a34_quit_deadline_with_stuck_request` (`crates/api/tests/fp_serve.rs`). |
| S14-A35 | The test closes the read end of serve's stdout while serve runs and sends one more request: serve logs one write error, deletes the ring file and exits with code 1 within 11.5 s. Test `s14_a35_stdout_error_quits` (`crates/cli/tests/serve.rs`). |
| S14-A36 | `UIPolicy`: with reduce motion on, every animation it hands out is `nil`; with reduce transparency on, the rail backdrop is the solid `surface` token, and with it off, glass (or material) is used only for the rail; the focus ring is 2 pt in the `text` token; the minimum target is 24 × 24; the focus order equals §2.13 item 4's list; a commit, an undo and an error each post one announcement through the injected announcer. Test `s14_a36_accessibility_policy` (`mac/Tests`). **Mac app:** rail and focus order changed by S15 §3.1. |
| S14-A37 | A source lint over `mac/Sources/Rawflow/**` and `mac/Sources/RawflowKit/**` (read through `#filePath`) fails, naming file and line, on: `Text(` whose first argument is not a string literal or `verbatim:`; `URLSession`, `NWConnection` or `URLRequest`; `.write(to:`, `FileManager.default.createFile` or `createDirectory`; `Color(red:` or `#colorLiteral`; `.glassEffect(` or `Material` outside `Chrome.swift`. On a temp file holding each pattern it fails; on the real sources it passes. Test `s14_a37_source_rules` (`mac/Tests`). |
| S14-A38 | Manual (owner): in the release `Rawflow.app`, with VoiceOver on, every Edit control is reached and read with its label and value, and a commit and an undo are announced; with Full Keyboard Access on, Tab follows §2.13 item 4's order (the right panel's first stop is the Look | Fine-tune segmented control) with the 2 px ring visible, and every slider moves by its step with the arrows and by 10 steps with ⇧; with Reduce motion, Reduce transparency and Increase contrast on, nothing animates, the rail is solid and the high-contrast theme applies. S11 §5a row. **Mac app:** rail, tabs and focus order changed by S15 §3.1. |
| S14-A39 | `ServeClient` generated for version 1, given a `serve_ready` with `supported` `[2]`, sends no request, closes serve's stdin and shows "This rawflow engine does not match the app. Reinstall rawflow." with Quit only; given `supported` `[1, 2]`, it carries on. Test `s14_a39_protocol_mismatch` (`mac/Tests`). |
| S14-A40 | `cases` on temp sheets with the reserved `S99` prefix (S11 §2.1): a Swift file with `@Test func s99_a1_x()` homes case A1 of the temp sheet; with `@Test(.disabled("…"))` it does not; a §3.3 row with the N1 phase (as §7 Q7 settles it) is checked when `exited_phase` is N1 or later and ignored at 5. Test `s14_a40_cases_reads_swift_and_n1` (`crates/core/tests/cases.rs`). |

## 6. Verified and assumed (this sheet)

| Claim | Status | Evidence or plan |
|---|---|---|
| `commands`, `jobs`, `error`, `card` and `log` hold no Tauri code, so they can move to `crates/api` | Verified (read) | research pass over `app/src-tauri/src` at `8979c63`; only `registry.rs`, `lib.rs` and `menu.rs` use `tauri` |
| `memmap2` 0.9.12 and `schemars` 0.8.22 add no crate to the lock | Verified (lock) | `Cargo.lock:2853`, `schemars 0.8.22` through Tauri |
| `signal-hook` and `ctrlc` are not in the lock; `signal-hook-registry` 1.4.9 is, but its `register` is `unsafe` | Verified (lock) | `Cargo.lock:4533`; this is why §7 Q10 exists |
| Licences of `memmap2`, `schemars` and `quicktype` are GPL-3.0 compatible | Verified 2026-12-13 | read at the source: memmap2 0.9 `MIT OR Apache-2.0` (LICENSE-MIT, LICENSE-APACHE in the crate); schemars and schemars_derive 0.8.22 `MIT` (LICENSE); quicktype 26.0.0 `Apache-2.0` (LICENSE in the npm package; a build tool, not shipped). All are GPL-3.0 compatible. |
| `Engine` is `Sync`, so one `Arc<AppState>` serves many request threads | Verified (read) | `preview.rs` fields are `Mutex` or atomic, every method takes `&self`; the Tauri app already does this |
| `EditDoc::set` takes the value as a string and parses it by path | Verified (read) | `edit.rs:970`, `leaf` at `edit.rs:1077` |
| quicktype turns the schema's tagged enums (`ControlKind` internally tagged; `JobResult` adjacently tagged, `jobs.rs:83`; `Setting`) into Swift enums that round-trip | Verified: it does not | quicktype 26.0.0 (2026-12-13) writes each as one struct of optional fields plus a tag enum (`ControlKind` → `struct ControlKind` with optional `lo`, `hi`, `step`, `default`, `options` and `ControlKindKind`; `JobResult` → `kind` plus a `JobResultValue` union; `Setting.value` → `JSONAny`), so an impossible value decodes. The fallback is taken: `gen.sh` hands quicktype every top-level `oneOf` definition and the any-JSON schema as empty stubs and drops the stubs from its output, and `commands.mjs` writes those 15 enums (internal, adjacent and external tagging) and the `JSON` value type into `Commands.swift`; S14-A16 decodes each fixture into its enum case and refuses impossible values |
| Shared-memory frames cost less than the pipe | Assumed | K7b pipe body read p50 37–187 ms under load; measured by S14-A23 |
| Copy-out of a 6.8 MB frame takes about 1 ms | Assumed (estimate) | memcpy rate; measured by S14-A23 |
| Atomic `gen` stores (release) with a release fence after `gen = 0`, and the client's acquire loads of `gen` (through `RawflowAtomic`) and acquire fences, order the ring's `gen` and payload across processes on arm64 macOS | Assumed | the after-copy re-check (S14-A8) catches a tear either way; the reviewer checks the fence placement |
| A ring file written in full at start never faults for lack of space when written through the map | Assumed | the blocks exist before the map (§2.5 item 2). On APFS with local snapshots an overwrite may still need new blocks at writeback; a failed writeback loses only ring bytes, which serve never reads back. Not tested on a full volume |
| Filling 104,923,136 bytes at start costs little time | Assumed (unmeasured) | measured as serve start → `serve_ready` in the S14-A23 run (§4) |
| Dirty-page writeback of the ring file costs little SSD bandwidth | Assumed | measured in the S14-A23 run; §7 Q5 |
| The ring works on an external or network `RAWFLOW_CACHE_DIR` | Not verified, not supported | §2.5 item 3; the default cache is local |
| Native slider→pixels meets p95 ≤ 50 ms | Not verified | K7 best 60.9 ms, K7b far over, both on loaded machines; S14-A23 |
| The Swift acquire fence is available without a C shim (`Synchronization` or `OSMemoryBarrier`) | Verified (build) | `atomicMemoryFence(ordering: .acquiring)` from `Synchronization` builds for macOS 15 and emits `dmb ishld` (release build, arm64, 2026-12-13). The `gen` reads themselves need an atomic load at a raw address, which Swift lacks, so they go through the C target `RawflowAtomic` (`__atomic_load_n`, `__ATOMIC_ACQUIRE`): `objdump -d` of the release `FrameRing.swift.o` shows both inlined as `ldapr`, each beside its `dmb ishld` (2026-12-13) |
| An unsigned bundle (linker ad-hoc signatures only) launches on Apple Silicon from Finder | Assumed | S14-A24; if Gatekeeper refuses, an ad-hoc `codesign -s -` step is added and reported |
| `.glassEffect()` builds in CI | Unknown | needs the macOS 26 SDK; §7 Q2 |
| A notarised app with a bundled `rawflow` binary that spawns and maps a file passes Gatekeeper | Unknown | Phase 7 (§7 Q3) |

## 7. Open questions

| # | Question | Owner | Proposed here |
|---|---|---|---|
| Q1 | DECIDED 2026-12-13 (owner: proposed answer): the plan says the panel's ranges come from `look::range_for` (`look.rs:297`). That function is private and keyed by the last path segment, and it gives wrong ranges for six controls (§2.11 item 2). This sheet uses `edit::range` (`edit.rs:676`), the validator `EditDoc::parse` applies. Confirm. | owner | `edit::range` |
| Q2 | DECIDED 2026-12-13 (owner: proposed answer): does GitHub Actions offer a macOS 26 runner (Xcode 26 SDK) for the Swift job, since `.glassEffect()` must exist at compile time? If not: `#if compiler(>=6.2)` around the glass with the material fallback on the older runner, and the glass build checked on the owner's Mac. Pushing CI is the owner's. | owner | write the `ci.yml` Swift job for a macOS 26 image, with the `#if compiler` guard as the fallback |
| Q3 | DECIDED 2026-12-13 (owner: proposed answer): notarisation of `Rawflow.app` with a nested `rawflow` binary (signed first, hardened runtime) that maps a file in the cache folder: does it need any entitlement? | owner, Phase 7 | test submission in Phase 7; N1 ships unsigned (ad-hoc) only |
| Q4 | DECIDED 2026-12-13 (owner: proposed answer): does the Tauri app move onto `rawflow serve` later? Until it does, Tauri calls `crates/api` in process and serve calls the same table, so there is still one command table. | owner | not in N1 |
| Q5 | DECIDED 2026-12-13 (owner: proposed answer): if the S14-A23 run shows real disk writes from the ring file (at start, from the fill, or during a sweep), does the owner accept a POSIX `shm_open` ring instead? That needs a one-function C shim target in `mac/` and a second `unsafe` block in serve. | owner, after S14-A23 | keep the file ring until measured |
| Q6 | DECIDED 2026-12-13 (owner: proposed answer): the text for "no photo in the library" in a build without the Library view. S10 §2.7.2's line comes with an "Add folder…" button that this slice lacks. | owner | "No photos yet. Add a folder in rawflow's Library view." until the Library slice |
| Q7 | DECIDED 2026-12-13 (owner: proposed answer): how is Phase N1 written in S11 §3.3 and in `exited_phase`, and how does `cases` order it? Today's scanner reads both as integers (`cases.rs:175, 217`), so S14's rows carry the placeholder `6` (§2.16 item 4). Options: (a) decimals, N1 written `5.5`, with both reads changed to a decimal compare; (b) the label `N1` mapped to a rank between 5 and 6; (c) renumber the later phases (changes blueprint §5 names, so the owner's). The change lands with S14-A40, before any S14 test, and STATE then records N1's exit. | orchestrator | (a): S14 rows become `5.5`, and `exited_phase: 5.5` after N1 exits |
| Q8 | DECIDED 2026-12-13 (owner: proposed answer): dependency output on serve's stderr is kept only as the client's last 4 KiB, not written to the rotated log (§2.8 item 3); the brief asked for "stderr into the same log". Accept, or have serve redirect its own stderr into the log (needs `dup2`, a second `unsafe`)? | owner | accept as written |
| Q9 | DECIDED 2026-12-13, revised the same day (owner: "use the new glass UI component for mac if supported, with a fallback"): the header is the native window toolbar (system Liquid Glass), and the rail and state buttons are glass, per §2.13 item 3. The photo, canvas and action bar stay solid. **Mac app:** changed by S15 §3.1 (no rail or action bar). | owner | system glass toolbar in N1 |
| Q10 | DECIDED 2026-12-13 (owner: proposed answer): serve installs no SIGTERM handler, so a SIGTERM (the client's 12 s fallback, or `kill`) leaves the ring file until the next serve start deletes it (§2.9 item 2). A handler that deletes the ring needs either the `signal-hook` crate (new to the lock; safe API) or a second `unsafe` block (`libc::sigaction`, or `signal-hook-registry::register`). Accept the stale file, or add which? | owner | accept: no handler, cleanup at next start (S14-A9) |
| Q11 | DECIDED 2026-12-13 (owner: proposed answer): text size. `design/HANDOVER.md` has no rule for it, and macOS has no system-wide Dynamic Type for most apps. Should the native app offer its own text-size setting? | owner | no; sizes from the tokens in N1 |
