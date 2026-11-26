# SPDX-License-Identifier: GPL-3.0-or-later
# Dev-only: precompute CLIP text embeddings for presets/scenes.json → presets/scene-embeddings.json,
# so users only download the vision model. Needs text_model.onnx + tokenizer.json from the pinned
# Xenova/clip-vit-base-patch32 revision in MODEL_DIR.
# Run: uv run --with onnxruntime --with tokenizers --with numpy scripts/embed-scenes.py MODEL_DIR
import json, sys, hashlib
import numpy as np, onnxruntime as ort
from tokenizers import Tokenizer

model_dir = sys.argv[1]
scenes = json.load(open("presets/scenes.json"))
tok = Tokenizer.from_file(f"{model_dir}/tokenizer.json")
tok.enable_padding(length=77, pad_id=49407)
tok.enable_truncation(77)
sess = ort.InferenceSession(f"{model_dir}/text_model.onnx")
names = [i.name for i in sess.get_inputs()]
out = {}
for label, prompts in scenes["scenes"].items():
    enc = tok.encode_batch(prompts)
    feed = {"input_ids": np.array([e.ids for e in enc], dtype=np.int64)}
    if "attention_mask" in names:
        feed["attention_mask"] = np.array([e.attention_mask for e in enc], dtype=np.int64)
    emb = sess.run(["text_embeds"], feed)[0]
    emb /= np.linalg.norm(emb, axis=1, keepdims=True)
    mean = emb.mean(axis=0)
    out[label] = [round(float(x), 6) for x in mean / np.linalg.norm(mean)]
src = hashlib.sha256(json.dumps(scenes["scenes"], sort_keys=True).encode()).hexdigest()[:16]
json.dump({"schema": 1, "model": scenes["model"], "prompts_sha256_16": src, "dim": len(next(iter(out.values()))), "embeddings": out},
          open("presets/scene-embeddings.json", "w"), separators=(",", ":"))
print("labels", len(out), "inputs", names)
