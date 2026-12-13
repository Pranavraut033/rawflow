# Native Mac front end (planned) and side branches

**Status: planned, not on `main`.** The owner decided (2026-12-12) to explore a native SwiftUI app on
macOS that talks to the Rust core through a long-running `rawflow serve` process. Tauri stays for
Windows and Linux ([tauri-app.md](tauri-app.md)).

## What exists, and where

| Where | What |
|---|---|
| `main`: `spikes/k7-mac/` | Spikes K7 and K7b: a Swift package (`Package.swift`, `Sources/K7`, `Sources/K7B`) and bench scripts |
| `main`: `spikes/src/bin/k7_serve.rs` | The spike's serve process: JSON lines in on stdin, a JSON header line plus raw RGBA bytes out on stdout |
| `main`: `docs/spikes.md`, section "v2 — K7" | The question, method and measured results |
| branch `feat/serve` (worktree `../rawflow-serve`) | The real build. As of this writing the branch has **no commits of its own** (`git log main..feat/serve` is empty); the work there is uncommitted |

Not yet verifiable on any branch: a `crates/api` crate and a `rawflow serve` command. Treat both as
planned names. Before relying on them run `git log --oneline main..feat/serve` and
`git ls-tree -r --name-only feat/serve | grep -E 'crates/api|serve'`. **Never edit the `../rawflow-serve`
worktree from another session.**

## Direction (the owner's rules for this work)

- Every UI stays a thin renderer, as the Tauri app is: no logic in Swift. Same rule as
  `CLAUDE.md` Architecture: core function first, then the surface.
- One versioned serve protocol, with types generated from a schema, not hand-written twice.
- Copy the existing Tauri layouts; no new design without a wireframe the owner has OK'd.
- In the spike, each serve process runs one serial loop and the client keeps one render in flight
  (latest wins), like the Tauri preview.

## Other places that are not `main`'s workspace

| Where | What |
|---|---|
| `spikes/` | A separate throwaway crate (own `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`), **not** a workspace member. Spike binaries in `spikes/src/bin/` (`k1`, `k3`, `k6`, `k7_serve`, `clip`, `libraw`); results in `docs/spikes.md`. Don't import spike code into the product; rewrite it in the core. |
| branch `perf/memory` (worktree `../rawflow-memory`) | Memory work, not merged: adds `crates/core/src/mem.rs` (RAM-sized limits, a decode gate that caps full-resolution decodes, a shared ONNX model pool) plus `crates/core/tests/mem.rs` and `crates/core/tests/fp_mem.rs`. Until it merges, none of these exist on `main`. |

Check a side branch's files with `git show <branch>:<path>` or `git ls-tree`, never by switching
branches in someone else's worktree. The owner merges branches.
