# rawflow desktop app (shell)

Tauri 2 + SvelteKit (SPA, adapter-static) + TypeScript + Tailwind CSS v4. UI rules and the component set: [CLAUDE.md](CLAUDE.md). Every screen renders from fixture JSON; nothing touches a card or a disk yet. The plan is in [PLAN.md](PLAN.md).

## Prerequisites (macOS)

- Node 24+ and npm
- Rust (stable) and Xcode Command Line Tools (`xcode-select --install`)

## Run

```bash
cd app
npm install
npm run tauri dev      # opens the native window (first build compiles ~340 crates, a few minutes)
npm run dev            # browser only, at http://localhost:1420
```

## Check

```bash
npm run check          # svelte-check / TypeScript
npm test               # fixtures match the CLI JSON envelope; every photo has a reason
npm run tauri build    # release .app/.dmg in src-tauri/target/release/bundle
```

## Layout

| Path | What |
|---|---|
| `src/lib/core.ts` | **Only** data source. `run(command, args)` returns `rawflow --json` results. Fixtures now, sidecar later. `Photo` holds the P3/P4 optional fields. |
| `src/lib/theme.ts` | Applies `../design/themes.json` (Studio only for now) as `--rf-*` CSS variables. Appearance: System / Light / Dark / High contrast. |
| `src/lib/app.svelte.ts` | Shared state: current step, shoot, Undo stack. |
| `src/lib/ui/` | Reusable components (Button, Badge, Card, FilterChip, Dialog, EmptyState, Progress, PhotoTile, Field). |
| `src/lib/badges.ts`, `Badges.svelte` | The two badge slots (cull, pipeline): icon + text, never colour alone. |
| `src/screens/` | Import, Cull (review queue + one by one), Back up, Edit (look picker with "why"), Export, Free SD card. |
| `fixtures/` | Sample shoot data. Regenerate with `python3 app/scripts/make_fixtures.py` from the repo root. |

## Fixtures

`status`, `look-auto`, `presets-list`, `import` and `export` follow `docs/cli.md`. `cull`, `backup` and `free-card-plan` are **guesses** (marked `"_guess": true`) for commands the CLI doesn't have yet. Replace them when those commands ship.
Photos are scene-coloured placeholders until `rawflow render` is wired in.

## Wiring the real CLI (next)

1. Bundle `rawflow` as a Tauri sidecar (`bundle.externalBin`) and allow it in `src-tauri/capabilities/default.json` (shell plugin, `rawflow` only).
2. In `core.ts`, make `run()` spawn `rawflow <command> <args> --json` and parse stdout. Exit codes 2, 3 and 4 become typed errors (docs/cli.md).
3. Delete the matching fixture once its command is real.

The shell never deletes anything: "Delete" on the Free SD card dialog only logs the plan id.
