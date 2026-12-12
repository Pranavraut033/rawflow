#!/usr/bin/env python3
"""v1 cull / auto-look baseline gate (S11 section 7 item 3).

Usage: python3 spikes/baseline_compare.py [rawflow-binary]
Reads `<binary> --json --shoot baseline status` (run `import`, `cull suggest`, `look auto` first; see docs/spikes.md) and the
owner's review files, prints the counts and exits 1 when cull or look agreement is below baseline - 1, 2 when an owner
file's SHA-256 differs from the recorded one. v1 looks are read from spikes/baseline/v1-looks.json (created only when absent
and the binary is the frozen v1 one).
"""
import hashlib, json, os, subprocess, sys

FROZEN = "/Volumes/ExtSSD/rawflow/v1-bin/rawflow"
BIN = sys.argv[1] if len(sys.argv) > 1 else FROZEN
SEP = "/Volumes/ExtSSD/rawflow/samples-sep"
BASE = "/Volumes/ExtSSD/rawflow/spikes/baseline"
V1_LOOKS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "baseline", "v1-looks.json")
REJECT_TAGS = ("blurry", "eyes_closed", "softer")  # `cull suggest` tags that suggest a reject
BASELINE_CULL, BASELINE_LOOK = 48, 107  # measured with the frozen v1 binary, 124 photos
OWNER_SHA256 = {
    "cull-review-result.json": "9763d8e03d5e5342a3929271493f08492554dc9d511d34ca83a9a95f0579175b",
    "tweak-review-result.json": "a2268cf4a89b337401b67c5684e792965f5317aeb6ac5f83ff0dceae8e9e7fca",
    "tweak2-review-result.json": "ff6bf96ca5708435f5a00977160dda8c3df94c7414282f0ac1c841bcee7bf28a",
}

for name, want in OWNER_SHA256.items():
    got = hashlib.sha256(open(os.path.join(SEP, name), "rb").read()).hexdigest()
    if got != want:
        print(f"owner file {name} changed: sha256 {got} != {want}")
        sys.exit(2)

env = dict(os.environ, RAWFLOW_DATA_DIR=BASE + "/data", RAWFLOW_CACHE_DIR=BASE + "/cache")
out = subprocess.run([BIN, "--json", "--shoot", "baseline", "status"], env=env, check=True, capture_output=True, text=True).stdout
photos = {p["id"]: p for p in json.loads(out)["photos"]}
ids = sorted(photos)

cull = json.load(open(SEP + "/cull-review-result.json"))
tweak = json.load(open(SEP + "/tweak-review-result.json"))
tweak2 = json.load(open(SEP + "/tweak2-review-result.json"))

# Cull: owner reject = id in cull-review-result.json "rejected"; every other photo counts as owner pick.
# v1 suggests a reject = suggestion.tag in REJECT_TAGS. A photo agrees when both say reject or both say not.
owner_rej = set(cull["rejected"]) & set(ids)
v1_rej = {i for i in ids if (photos[i].get("suggestion") or {}).get("tag") in REJECT_TAGS}
cull_agree = [i for i in ids if (i in owner_rej) == (i in v1_rej)]

# Look-stability proxy (the owner's actual look choice is not in the files): flagged = id has an entry in tweak2 "reasons".
looks = {i: photos[i]["preset"] for i in ids}
if os.path.exists(V1_LOOKS):
    v1_looks = json.load(open(V1_LOOKS))
elif os.path.abspath(BIN) == FROZEN:
    os.makedirs(os.path.dirname(V1_LOOKS), exist_ok=True)
    json.dump(looks, open(V1_LOOKS, "w"), indent=0, sort_keys=True)
    v1_looks = looks
else:
    print(f"{V1_LOOKS} is missing and {BIN} is not the frozen v1 binary")
    sys.exit(2)
flagged = set(tweak2["reasons"]) & set(ids)
# unflagged photo agrees when its look is unchanged from v1's; flagged photo agrees when its look changed.
look_agree = [i for i in ids if (looks[i] != v1_looks.get(i)) == (i in flagged)]

print(json.dumps({
    "photos_compared": len(ids),
    "cull": {
        "owner_reject": len(owner_rej), "v1_suggested_reject": len(v1_rej), "both_reject": len(owner_rej & v1_rej),
        "v1_only": len(v1_rej - owner_rej), "owner_only": len(owner_rej - v1_rej), "agree": len(cull_agree),
        "baseline": BASELINE_CULL,
    },
    "look_stability_proxy": {
        "flagged_tweak2": len(flagged), "flagged_tweak_round1": len(set(tweak["reasons"]) & set(ids)),
        "agree": len(look_agree), "baseline": BASELINE_LOOK,
    },
}, indent=1))
fail = len(cull_agree) < BASELINE_CULL - 1 or len(look_agree) < BASELINE_LOOK - 1
print("FAIL: agreement dropped by more than 1 photo" if fail else "PASS")
sys.exit(1 if fail else 0)
