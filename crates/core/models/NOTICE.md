# Bundled models

Small detection models compiled into the `rawflow` binary for `cull suggest` (SPEC §3e).
Licences were read from the primary sources on 2026-11-26 (docs/p4-plan.md §2) and re-read on 2026-12-13
when the files were committed (opencv_zoo LICENSE at `48b10fa`; Google's "Model Card MediaPipe Face Mesh V2" PDF).

SHA-256: YuNet `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4` (identical to opencv_zoo at `48b10fa`);
Face Mesh `377281ada4b4a4b3b98e66332d823a40c3dfc6bb9567b7c848ca70faef258a28`.

| File | What | Source | Licence |
|---|---|---|---|
| `face_detection_yunet_2023mar.onnx` | YuNet face detector (boxes + 5 points), by Shiqi Yu et al. | opencv/opencv_zoo @ `48b10fa505aeb51fbd127fc60a5c660040e823b7`, `models/face_detection_yunet/` | MIT (Copyright (c) 2020 Shiqi Yu); see `LICENSE-yunet-MIT.txt` |
| `face_mesh_v2.onnx` | MediaPipe Face Mesh V2 landmarks (478 points), by Google | `face_landmarks_detector.tflite` from Google's `face_landmarker.task` (float16 v1, sha256 `64184e22…0bc9ff`), converted to ONNX with `scripts/convert-facemesh.py` (tf2onnx 1.16.1, opset 13). Model card: "Model Card MediaPipe Face Mesh V2" (2022-09-15). | Apache-2.0; see `LICENSE-mediapipe-Apache-2.0.txt` (MediaPipe's LICENSE file). Modified: format conversion only (TFLite → ONNX), weights unchanged. |
