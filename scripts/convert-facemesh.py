#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Convert Google's MediaPipe Face Mesh V2 landmark model (TFLite, Apache-2.0) to ONNX.

Google ships it only as TFLite inside face_landmarker.task; ONNX Runtime needs ONNX.
Dev-only tool (users never need TensorFlow). Reproduce the bundled
crates/core/models/face_mesh_v2.onnx with:

  uv run --python 3.11 --with "tensorflow==2.15.*" --with "tf2onnx==1.16.1" --with "numpy<2" \
      python -I scripts/convert-facemesh.py /tmp/facemesh
"""
import hashlib, subprocess, sys, urllib.request, zipfile, pathlib

URL = "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task"
SHA256 = "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff"

out = pathlib.Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
task = out / "face_landmarker.task"
if not task.exists():
    urllib.request.urlretrieve(URL, task)
assert hashlib.sha256(task.read_bytes()).hexdigest() == SHA256, "task file changed upstream"
zipfile.ZipFile(task).extract("face_landmarks_detector.tflite", out)
subprocess.check_call([sys.executable, "-m", "tf2onnx.convert", "--tflite",
                       str(out / "face_landmarks_detector.tflite"),
                       "--output", str(out / "face_mesh_v2.onnx"), "--opset", "13"])
print(out / "face_mesh_v2.onnx")
