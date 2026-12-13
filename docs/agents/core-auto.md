# Core: auto look, scenes, subjects, faces

Picking a look per photo and detecting what is in it. SPEC §3 "Dynamic apply" and §3e (cull detectors)
in `docs/SPEC.md`; research notes in `docs/p3-scenes.md`, `docs/p3-subject.md`; guidance text in S12.

## The `clip` feature

- `clip` (default on in `crates/core/Cargo.toml`) pulls in ONNX Runtime (`ort`) and `ureq` for model
  downloads, about 30 MB in the binary. The app turns it on; see `app/src-tauri/Cargo.toml`.
- **Without `clip`, auto look is rules-only** and the ONNX detectors are dead code. The no-CLIP build must
  stay clean:

```bash
cargo clippy --all-targets --no-default-features -- -D warnings
```

- Code that needs ONNX goes behind `#[cfg(feature = "clip")]`. A test half that `clip` compiles out is
  absent, never a skip ([testing.md](testing.md)).

## Invariants

- **Auto always records a human-readable reason string** for the preset it picks. `auto/reason.rs` splits
  that reason into keys for the app's text file (S12); change both together.
- Rules are data in `presets/rules.json`, not code. Scene prompts are in `presets/scenes.json`; their text
  embeddings are precomputed into `presets/scene-embeddings.json`, so users never need the text model.
  After editing the prompts, refresh the embeddings with `scripts/embed-scenes.py`.
- The scene model (CLIP ViT-B/32) and the subject model (U-2-Net human seg) are **opt-in downloads**,
  pinned to a revision: `rawflow models fetch clip|subject|animals` (asks first). The face models used by
  cull are bundled.
- Models are never committed (`*.onnx` is in `.gitignore`). Bundle only models whose licence was read at
  the primary source; licences and sources are in `crates/core/models/NOTICE.md`.
- **Build trap:** with `clip` on, `faces.rs` embeds `crates/core/models/face_detection_yunet_2023mar.onnx`
  and `face_mesh_v2.onnx` with `include_bytes!`. They are gitignored, so a fresh worktree or clone does
  not compile with default features until both are copied in from the main checkout's
  `crates/core/models/` (the mesh can be rebuilt with `scripts/convert-facemesh.py`).
  `--no-default-features` builds without them.
- `faces.rs` serves **cull** ([core-library.md](core-library.md)), not the look: YuNet faces, MediaPipe
  Face Mesh for blinks, optional YOLOX-S for animals.
- Scene detection runs on the embedded JPEG preview, not the full RAW decode.

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/auto.rs` | `look auto`: EXIF rules + CLIP scene → preset, with a reason |
| `crates/core/src/auto/reason.rs` | `reason_parts`: reason string → text-file keys (S12) |
| `crates/core/src/scene.rs` | CLIP zero-shot scene tags (feature `clip`) |
| `crates/core/src/subject.rs` | Subject lift: segment people, brighten only them |
| `crates/core/src/faces.rs` | Face, eye and animal detectors for cull |
| `crates/core/src/workflow.rs` | Auto on one photo or many, as an edit ([core-edit-model.md](core-edit-model.md)) |
| `crates/core/models/` | Licence texts and `NOTICE.md` for the detection models |
| `presets/rules.json`, `presets/scenes.json`, `presets/scene-embeddings.json` | Auto data |

## Tests

```bash
cargo test -p rawflow-core --test guidance
cargo test -p rawflow-core --test guidance_text
cargo test -p rawflow-core --test samples        # needs RAWFLOW_SAMPLES, else skips
```

Phase-exit runs need `RAWFLOW_DATA_DIR` pointing at a dir whose `models/` holds the subject model
(S02-A20); see [testing.md](testing.md).
