#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds mac/build/Rawflow.app (S14 §2.12 item 2): arm64 only, unsigned (the linkers' ad-hoc signatures stay).
# Developer ID signing, notarisation and a universal build are Phase 7 and the owner's.
set -eu
mac="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$mac/.." && pwd)"
# cargo reads .cargo/config.toml from the working directory, so run from the repo and ask it where output goes.
cd "$repo"
version="${RAWFLOW_VERSION:-$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)}"
target="$(cargo metadata --format-version 1 --no-deps | plutil -extract target_directory raw -o - -)"

cargo build --release -p rawflow-cli --manifest-path "$repo/Cargo.toml"
swift build -c release --arch arm64 --package-path "$mac"

app="$mac/build/Rawflow.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# The app binary is RawflowApp: APFS is case-insensitive, so "Rawflow" would collide with serve's "rawflow".
cp "$(swift build -c release --arch arm64 --package-path "$mac" --show-bin-path)/Rawflow" "$app/Contents/MacOS/RawflowApp"
cp "$target/release/rawflow" "$app/Contents/MacOS/rawflow"
cp "$repo/design/themes.json" "$repo/app/src/keys.json" "$app/Contents/Resources/"
# The bundled rawflow finds these through presets_dir() (Contents/MacOS/../Resources/presets).
cp -R "$repo/presets" "$app/Contents/Resources/presets"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>RawflowApp</string>
  <key>CFBundleIdentifier</key><string>org.rawflow.Rawflow</string>
  <key>CFBundleName</key><string>rawflow</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>15.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
echo "$app"
