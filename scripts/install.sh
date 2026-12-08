#!/bin/sh
# Build Relay, install it to ~/Applications, and drop the build copy so
# Spotlight only ever shows one "Relay".
set -e
cd "$(dirname "$0")/.."
npx tauri build --bundles app
BUILT="src-tauri/target/release/bundle/macos/Relay.app"
pkill -x relay 2>/dev/null || true
mkdir -p "$HOME/Applications"
rm -rf "$HOME/Applications/Relay.app"
cp -R "$BUILT" "$HOME/Applications/"
rm -rf "$BUILT"
open "$HOME/Applications/Relay.app"
echo "Installed ~/Applications/Relay.app"
