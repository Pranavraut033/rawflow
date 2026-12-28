# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added
- `rawflow` command line: import, cull, back up, edit, export and free the card (v1, phases P0–P4).
- Native macOS app (SwiftUI over `rawflow serve`) with filmstrip editing, presets, crop and perspective, focus peek.
- Mac app: tools with names on the right, press and hold for Before, Auto for everything or one section, History that says what changed,
  quick edit in Library, Draw a line and Guided in Crop, export presets, and new Import, Export, Back up and Settings pages.
- Exported JPEGs leave out where the photo was taken unless you keep it ("Change", then Location; `--metadata all` in the CLI). Export choices saved
  before stay as they are. In the CLI, photos exported earlier with their location count as changed and are written again.
- 72 bundled presets, shareable as a file, a text code or a QR code.
- Release builds find `presets/` beside the binary or in `Rawflow.app/Contents/Resources/`.
