# rawflow desktop shell (P5 start): plan

Branch `app/desktop-shell`, worktree `../rawflow-app`. Touches only `app/` (and `design/` if a token fix is needed).
Authorities: `docs/SPEC.md` (§2a, §3c, §4a), `research/ui-ux.md`, `design/HANDOVER.md`, `docs/cli.md`.

## Goal

`npm run tauri dev` opens a Mac window where every screen renders from fixture JSON.
There is no real I/O yet. It's a shell the core plugs into later.

## Stack

- **Tauri 2 + Vite + Svelte 5 + TypeScript.** This is the official `create-tauri-app` template, with no UI kit, router or state library.
  Svelte compiles away, so the bundle stays small. A plain `$state` store is enough for 6 screens.
- Styling: plain CSS on `--rf-*` variables. `design/themes.json` is imported at build time and applied with the `applyTheme()` from HANDOVER. No hex values in CSS.
- Icons: inline SVGs for the ~15 we need (check, x, sparkle, cloud-*, file-check, refresh, clock…), so no icon-font dependency.

## Contract: one data layer

`app/src/lib/core.ts` is the **only** module that knows where data comes from:

```ts
run(command: string, args: string[]): Promise<CliResult>   // {schema:1, command, ok, ...}
```

- **Now:** `run()` returns `app/fixtures/<command>.json`. The fixtures copy the `docs/cli.md` shapes
  (`import`, `status --json` with `photos[]` incl. `reason`/`look_source`, `look auto`, `export`, `presets list`).
- **Later:** the same function calls the `rawflow` binary as a Tauri sidecar with `--json` and parses stdout.
  Exit codes 2/3/4 map to typed errors.
- One `Photo` type in `core.ts` holds the optional future fields: `sharpness`, `blink[]` (P4), `scene`, `scene_p`, `facts` (P3).
  Screens read `photo.sharpness ?? null` and show nothing when it's missing. Adding P3/P4 means adding fields there and in the fixtures, without touching any screen.
- Fixtures for commands that don't exist yet (`cull`, `backup`, `free-card --plan`) are **marked as guesses** in `fixtures/README.md` and are replaced when the CLI ships them.

**Spec conflict to confirm:** SPEC's repo layout says the app "calls core directly". This brief and §4a ("no logic the CLI lacks") favour the CLI JSON. I'll follow the brief, CLI JSON through a sidecar. Rust core-direct calls stay possible later behind the same `run()`.

## Screens (order of build)

1. **App frame:** a step bar (Import → Cull → Back up → Edit → Export → Free SD card), a theme/appearance setting (System, Light, Dark, High contrast) applied before first paint, and count-filter chips.
2. **Review queue** (main screen, §2a "review queue, not a grid"): one proposal at a time, keep/reject + look + reason chip, P/X/U/Z and ←/→ keys (only when the photo view has focus), and Undo. A batch "Confirm the rest (N)" button.
3. **Cull view:** large photo on the `photo-surround` grey with a filmstrip and two badge slots. The sharpness/blink verdict chips render only when the fields exist (P4).
4. **Look picker:** preset list with name, "by @creator · licence" and a one-line "why" per photo, plus Override, Strength 0–150 % and one-shot "Apply to N" + Undo. Hover preview is a placeholder until `render --preset` is wired.
5. **Export:** "Export remaining (N)" and progress with done/total, failed (with details) and Cancel, as in HANDOVER.
6. **Free SD card:** a checklist (copied, hash-verified per remote) and an `alertdialog` that lists counts and sizes. It asks the rejects-backup question once and shows the "cloud will be the only copy" warning. Delete sits opposite Cancel, and Enter never deletes. The button is disabled with a stated reason when any file is unverified. The shell never deletes anything; the action only logs the plan id.
7. **Import + Back up:** simple fixture screens to complete the step bar.

Out of scope (§2a): albums, timelines, browsing grid as a home, face search, sharing. There's also no single-photo slider editor in this slice; it comes after the shell.

## Not doing yet

Real sidecar calls, Google sign-in, rclone, the CI contrast step, packaging (.dmg) and tests beyond one `core.test.ts` that loads every fixture and checks `schema === 1` and that `ok` is present.

## Done

- `npm install && npm run tauri dev` in `app/` opens the window on macOS, and every screen renders from fixtures in all three Studio variants.
- `app/README.md` lists prerequisites (Node 24, Rust, Xcode CLT) and the build steps.
- Commits on `app/desktop-shell` only, never pushed.

## Questions for the owner

1. Is Svelte OK, or do you want React (RapidRAW uses it) or plain TS?
2. Should the review queue be the first screen after Import, with Cull as the detail view? Or keep the six-step bar as designed?
3. Ship only the Studio theme in the shell, or include the theme picker with all 12 now?
