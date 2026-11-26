# Bundled models

Small detection models compiled into the `rawflow` binary for `cull suggest` (SPEC §3e).
Licences were read from the primary sources on 2026-11-26 (docs/p4-plan.md §2).

| File | What | Source | Licence |
|---|---|---|---|
| `face_detection_yunet_2023mar.onnx` | YuNet face detector (boxes + 5 points), by Shiqi Yu et al. | opencv/opencv_zoo @ `48b10fa505aeb51fbd127fc60a5c660040e823b7`, `models/face_detection_yunet/` | MIT (Copyright (c) 2020 Shiqi Yu); see `LICENSE-yunet-MIT.txt` |
| `face_mesh_v2.onnx` | MediaPipe Face Mesh V2 landmarks (478 points), by Google | `face_landmarks_detector.tflite` from Google's `face_landmarker.task` (float16 v1, sha256 `64184e22…0bc9ff`), converted to ONNX with `scripts/convert-facemesh.py` (tf2onnx 1.16.1, opset 13). Model card: "Model Card MediaPipe Face Mesh V2" (2022-09-15). | Apache-2.0; see `LICENSE-mediapipe-Apache-2.0.txt` (MediaPipe's LICENSE file). Modified: format conversion only (TFLite → ONNX), weights unchanged. |
