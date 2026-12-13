#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# The Swift protocol types from the core's JSON Schema (S14 §2.10 item 4). Run from anywhere; the drift check is
# `mac/tools/gen.sh && git diff --exit-code mac/`. Deterministic: two runs write the same bytes.
set -eu
mac="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$mac/.." && pwd)"
out="$mac/Sources/RawflowProtocol"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# 1. The schema, from the core.
(cd "$repo" && cargo run -q -p rawflow-cli --features schema -- serve --schema mac/schema/rawflow.schema.json)

# 2. quicktype on the definitions. The tagged enums and the JSON value type go in as stubs, written in step 3.
node "$mac/tools/commands.mjs" prep "$mac/schema/rawflow.schema.json" "$tmp/definitions.json"
npx --prefix "$mac/tools" --no-install quicktype --quiet --src-lang schema --lang swift \
    --access-level public --struct-or-class struct --sendable --protocol hashable --no-initializers \
    --acronym-style camel --no-combine-classes --no-alamofire \
    -o "$tmp/quicktype.swift" "$tmp/definitions.json#/definitions/"

# 3. Generated.swift (quicktype's types) and Commands.swift (the enums, the commands and the events).
mkdir -p "$out"
node "$mac/tools/commands.mjs" emit "$mac/schema/rawflow.schema.json" "$tmp/quicktype.swift" \
    "$out/Generated.swift" "$out/Commands.swift"
