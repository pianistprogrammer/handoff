#!/bin/sh
# Build Handoff, install it to ~/Applications, and drop the build copy so
# Spotlight only ever shows one "Handoff".
set -e
cd "$(dirname "$0")/.."
npx tauri build --bundles app
BUILT="src-tauri/target/release/bundle/macos/Handoff.app"
pkill -x handoff 2>/dev/null || true
mkdir -p "$HOME/Applications"
rm -rf "$HOME/Applications/Handoff.app"
codesign --force --deep --sign - "$BUILT"
cp -R "$BUILT" "$HOME/Applications/"
rm -rf "$BUILT"
open "$HOME/Applications/Handoff.app"
echo "Installed ~/Applications/Handoff.app"
