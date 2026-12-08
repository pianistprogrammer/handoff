#!/bin/sh
# Build a shareable zip: personal paths stripped, Developer ID signed (hardened runtime),
# and notarized + stapled when a notary login is stored in the keychain.
# Output: dist/Handoff-arm64.zip  (Apple Silicon Macs)
#
# One-time notary setup (stores credentials in your keychain; nothing is written to this repo):
#   xcrun notarytool store-credentials handoff-notary --apple-id YOU@EXAMPLE.COM --team-id TEAMID --password APP-SPECIFIC-PASSWORD
set -e
cd "$(dirname "$0")/.."
PROFILE="${HANDOFF_NOTARY_PROFILE:-handoff-notary}"
IDENTITY="${HANDOFF_SIGN_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -1)}"

export CARGO_TARGET_DIR="$PWD/src-tauri/target-dist"          # keep the dev build cache separate
export RUSTFLAGS="--remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=."
npx tauri build --bundles app
APP="$CARGO_TARGET_DIR/release/bundle/macos/Handoff.app"

if [ -n "$IDENTITY" ]; then
  echo "Signing with: $IDENTITY"
  codesign --force --deep --options runtime --timestamp --sign "$IDENTITY" "$APP"
else
  echo "No Developer ID certificate found; using an ad-hoc signature"
  codesign --force --deep --sign - "$APP"
fi
codesign --verify --deep --strict "$APP"

mkdir -p dist
OUT=dist/Handoff-arm64.zip
rm -f "$OUT"
ditto -c -k --keepParent "$APP" "$OUT"

if [ -n "$IDENTITY" ] && xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null 2>&1; then
  echo "Submitting to Apple's notary service (usually 1-5 minutes)…"
  RESULT=$(xcrun notarytool submit "$OUT" --keychain-profile "$PROFILE" --wait 2>&1) || true
  echo "$RESULT"
  echo "$RESULT" | grep -q "status: Accepted" || { echo "Notarization was not accepted"; rm -rf "$APP"; exit 1; }
  xcrun stapler staple "$APP"
  rm -f "$OUT"
  ditto -c -k --keepParent "$APP" "$OUT"           # re-zip so the ticket travels with the app
  spctl --assess --type execute -vv "$APP"
  echo "Built NOTARIZED $OUT"
else
  echo "Built $OUT — signed with: ${IDENTITY:-ad-hoc}, NOT notarized (no '$PROFILE' notary login in the keychain)"
fi
rm -rf "$APP"                                           # no second Handoff.app for Spotlight
