#!/usr/bin/env python3
"""K6 prep: unzip the downloaded model zips under /Volumes/ExtSSD/rawflow/models/, print file name, size and SHA-256 of every
file found, and report whether `torch` is importable (for a local conversion). Run: python3 spikes/k6/prep.py"""
import hashlib, os, zipfile

M = "/Volumes/ExtSSD/rawflow/models"
for z in ("real_esrgan_general_x4v3-onnx-float", "real_esrgan_x4plus-onnx-float"):
    with zipfile.ZipFile(f"{M}/{z}.zip") as f:
        print(z, "zip entries:", [(i.filename, i.file_size) for i in f.infolist()])
        f.extractall(f"{M}/{z}")
for root, _, files in os.walk(M):
    for n in sorted(files):
        p = os.path.join(root, n)
        print(os.path.getsize(p), hashlib.sha256(open(p, "rb").read()).hexdigest(), p)
try:
    import torch
    print("torch", torch.__version__)
except Exception as e:
    print("torch not importable:", e)
