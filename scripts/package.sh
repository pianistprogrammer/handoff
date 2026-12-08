#!/bin/sh
# Build a shareable zip: no personal paths baked in, valid ad-hoc signature.
# Output: dist/Handoff-arm64.zip  (Apple Silicon Macs)
set -e
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/src-tauri/target-dist"          # keep the dev build cache separate
export RUSTFLAGS="--remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=."
npx tauri build --bundles app
APP="$CARGO_TARGET_DIR/release/bundle/macos/Handoff.app"
codesign --force --deep --sign - "$APP"                         # ad-hoc: consistent bundle signature
codesign --verify --deep --strict "$APP"
mkdir -p dist
rm -f dist/Handoff-arm64.zip
ditto -c -k --keepParent "$APP" dist/Handoff-arm64.zip
rm -rf "$APP"                                                   # no second Handoff.app for Spotlight
echo "Built dist/Handoff-arm64.zip"
