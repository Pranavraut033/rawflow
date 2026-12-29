# rawflow

[![ci](https://github.com/Pranavraut033/rawflow/actions/workflows/ci.yml/badge.svg)](https://github.com/Pranavraut033/rawflow/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/Pranavraut033/rawflow?include_prereleases)](https://github.com/Pranavraut033/rawflow/releases)
[![licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)

rawflow is an open-source RAW photo editor for photographers who want to take a whole shoot from the SD card to
finished JPEGs in one place: import, cull, back up, edit, export, then free the card.

It is a native macOS app and a command-line tool on one Rust core. Your RAW files are never modified: an edit is a
small document kept in a local library.

**Status: pre-release.** Builds of the macOS app and the `rawflow` command (macOS, Linux) are attached to
each [release](https://github.com/Pranavraut033/rawflow/releases); until the first one, build from source. The macOS app is the main front end.
A Tauri app for Windows and Linux is kept in the repository and catches up later.

## Features

- **Import** by trip: one card can hold several trips, and each gets its own folder.
- **Cull** with suggestions for soft, blurry and eyes-closed photos. They are only suggestions; your flags never change
  on their own.
- **Back up** to a local folder or any [rclone](https://rclone.org) remote, with every file verified.
- **Edit** with light, colour, tone curve, HSL, colour grading, noise reduction, dehaze, crop and straighten. The preview
  runs on the GPU and matches the export.
- **Edit part of a photo** with masks for people, sky, gradients and brush strokes, and remove spots or red eyes.
- **72 bundled presets**, plus your own. Share one as a file, a text code or a QR code.
- **Auto** corrects light, white balance and noise, and each part can be taken back. **Auto look** picks a preset for
  each photo and tells you why.
- **History** says what each step changed, and you can go back to any of them.
- **Export** to JPEG, 16-bit TIFF or 16-bit PNG. JPEGs leave the photo's location out unless you keep it.
- **Free the card** safely. rawflow lists what it would delete, checks every file again, and asks you before it deletes.

Card import and folders you add to the library take ARW, CR2, CR3, NEF, NRW, RAF, RW2, ORF, DNG, PEF, SRW, JPEG, PNG
and TIFF files.

## Requirements

| For | You need |
|---|---|
| Everything | [Rust](https://rustup.rs); the right version installs itself from `rust-toolchain.toml` |
| The macOS app | macOS 15 or later on Apple silicon, and Swift 6 (Xcode 16 or later) |
| Backups to a remote, and the test suite | [rclone](https://rclone.org/install/) on your `PATH` |

## Build and run

Run these from the repository root.

### macOS app

```bash
mac/scripts/bundle.sh
```

```bash
open mac/build/Rawflow.app
```

This local build is unsigned. Its presets are copied into the app, so it runs from anywhere.

### Command line

```bash
cargo install --path crates/cli --locked
```

```bash
rawflow --help
```

The installed command reads its presets from this checkout. If you move the folder, set `RAWFLOW_PRESETS_DIR`.
A downloaded release reads the `presets/` folder next to the binary.

## From card to JPEGs

Replace the card and folder paths with your own.

```bash
# Copy the card's photos in. The card is only read.
rawflow import "/Volumes/SD CARD/DCIM"

# Pick a look for every photo, from its EXIF data.
rawflow look auto

# See which photos might be rejects, then flag them yourself.
rawflow cull suggest
rawflow cull set DSC01408 DSC01409 reject

# Copy to a local folder and verify. For a cloud remote: --remote myremote:Photos
rawflow backup --local "/Volumes/Backup/Photos"

# See what would be written, then write it.
rawflow export --dest ~/Pictures/Finished --plan
rawflow export --dest ~/Pictures/Finished

# List what is safe to delete. This prints a plan id.
rawflow free-card --plan
```

`rawflow free-card --apply <plan-id>` then checks every file again, asks you to type `yes`, and deletes exactly the
files in the plan.

Add `--json` to any command except `serve` for output that scripts can read. [docs/cli.md](docs/cli.md) is the command
reference, with the exit codes.

### Optional models

Auto look works without any download. These models add to it, and rawflow asks before fetching one. In the Mac app they are under Settings › Extras:

| Command | Adds |
|---|---|
| `rawflow models fetch clip` | Scene detection for auto look |
| `rawflow models fetch subject` | Brightening people without changing the background |
| `rawflow models fetch animals` | Animal detection for culling |

## Configuration

| Variable | Changes | Default on macOS |
|---|---|---|
| `RAWFLOW_DATA_DIR` | Library, edits and logs | `~/Library/Application Support/rawflow` |
| `RAWFLOW_CACHE_DIR` | Working copies and thumbnails | `~/Library/Caches/rawflow` |
| `RAWFLOW_PHOTO_DIR` | Trip folders | `~/Pictures/rawflow` |
| `RAWFLOW_PRESETS_DIR` | Bundled presets | `presets/` next to the binary, else this checkout |
| `RAWFLOW_NO_GPU=1` | Draws the preview on the CPU | Off |

## How it is built

| Path | What it holds |
|---|---|
| `crates/core` | All logic: decoding, editing, rendering, library, backup |
| `crates/cli` | The `rawflow` command, including `rawflow serve`, which the macOS app runs on |
| `crates/api` | The command table both desktop apps share |
| `mac/` | The SwiftUI app |
| `app/` | The Tauri app |
| `presets/` | Bundled presets and LUTs, each with its licence and attribution |

[docs/v2/BLUEPRINT.md](docs/v2/BLUEPRINT.md) explains the design, and [docs/agents/](docs/agents/) has notes on each
area of the code.

## Contributing

Read [docs/ENGINEERING.md](docs/ENGINEERING.md) first. These checks must pass:

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo test
cargo run -q -p rawflow-cli -- presets validate presets
```

Tests that need real photos are skipped unless `RAWFLOW_SAMPLES` points to a folder of them. See
[docs/agents/testing.md](docs/agents/testing.md).

## Licence

[GPL-3.0-or-later](LICENSE). Bundled models and presets carry their own notices; for the models, see
[crates/core/models/NOTICE.md](crates/core/models/NOTICE.md).
