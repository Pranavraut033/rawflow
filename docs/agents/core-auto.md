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
  pinned to a revision, as is YOLOX-S for animals. `models.rs` is the one list and the one download: `rawflow models fetch
  clip|subject|animals` (asks first), and in the Mac app Settings › Extras (`models_status`, `model_fetch`, `model_remove`
  in `crates/api/src/models.rs`). The face models used by cull are bundled.
- **A new entry in `models.rs` needs its licence read at the source, noted here.** CLIP: MIT (openai/CLIP `LICENSE`; the
  Xenova card says `license: mit`). U-2-Net human seg: Apache-2.0 (xuebinqin/U-2-Net `LICENSE`, whose README offers these
  weights; no separate licence for the weights). YOLOX-S: Apache-2.0 (its folder's `LICENSE` in opencv_zoo at `48b10fa`).
  All read 2026-12-26.
- **Never cache "model absent" for longer than one use**: a download or removal must count without a restart. The pooled
  `Detectors` follow the animal model's file (`follow_animals`). `preview.rs` still keeps "no mask" per open session, so the
  Mac app opens a new session after the people model changed (`EditModel.subjectModelChanged`).
- **No file without its Subject light or a mask** (S08 items 22 and 23): `export.rs` asks `models::lacks_model` in `plan_one`,
  `plan_version` and `run_one`, and `run_inner` holds the model against removal, so no caller can miss it.
- Tests never fetch a registry entry: they make a `Model` of their own that points at a server on 127.0.0.1.
- `*.onnx` is in `.gitignore`, with one exception: the two face models that `faces.rs` embeds with
  `include_bytes!` (`crates/core/models/face_detection_yunet_2023mar.onnx`, `face_mesh_v2.onnx`) are
  committed so a clean clone builds with `clip`. Their licences, sources and SHA-256 are in
  `crates/core/models/NOTICE.md`. Bundle any other model only after reading its licence at the primary
  source. The mesh can be rebuilt with `scripts/convert-facemesh.py`.
- **Loaded models are shared**: take one from `mem::SUBJECT`, `mem::SCENE`, `mem::DETECTORS` or, for automatic exposure, `mem::EXPOSURE_FACES`
  (`crates/core/src/mem.rs`) instead of loading per thread or per run. Never wait for a decode permit
  while holding a model.
- `faces.rs` serves **cull** ([core-library.md](core-library.md)) and, with YuNet alone (`in_decode`), automatic exposure
  ([core-pipeline.md](core-pipeline.md)), not the look. All its models run on the CPU: CoreML took 4.6 s to load them. YuNet faces, MediaPipe
  Face Mesh for blinks, optional YOLOX-S for animals.
- Scene detection runs on the embedded JPEG preview, not the full RAW decode.

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/auto.rs` | `look auto`: EXIF rules + CLIP scene → preset, with a reason |
| `crates/core/src/auto/fix.rs` | Auto that corrects values (S15 §3.4): light, white balance, noise; take one part back; which hand-set values it would replace |
| `crates/core/src/auto/reason.rs` | `reason_parts`: reason string → text-file keys (S12) |
| `crates/core/src/scene.rs` | CLIP zero-shot scene tags (feature `clip`) |
| `crates/core/src/models.rs` | The optional downloads: list, state, download with progress and cancel, removal |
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
