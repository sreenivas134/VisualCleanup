#!/usr/bin/env bash
set -euo pipefail

# Reliable macOS DMG builder for VisualCleanup
# Avoids Tauri's AppleScript/Finder automation step (which can fail or leave Finder windows open
# when macOS Automation permission isn't granted) by building the .app bundle and packaging
# a compressed UDZO .dmg directly with hdiutil.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

cd "$ROOT_DIR"

echo "1/3 Building VisualCleanup.app (release)..."
pnpm tauri build --bundles app

APP_PATH="$ROOT_DIR/src-tauri/target/release/bundle/macos/VisualCleanup.app"
if [[ ! -d "$APP_PATH" ]]; then
  echo "Error: $APP_PATH not found." >&2
  exit 1
fi

# Clean up any leftover rw.*.dmg from previous interrupted Tauri DMG runs
rm -f "$ROOT_DIR/src-tauri/target/release/bundle/macos"/rw.*.dmg

VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
ARCH="$(uname -m)"
if [[ "$ARCH" == "arm64" ]]; then
  ARCH_LABEL="aarch64"
else
  ARCH_LABEL="$ARCH"
fi

DMG_DIR="$ROOT_DIR/src-tauri/target/release/bundle/dmg"
mkdir -p "$DMG_DIR"
DMG_OUT="$DMG_DIR/VisualCleanup_${VERSION}_${ARCH_LABEL}.dmg"
rm -f "$DMG_OUT"

STAGE_DIR="$(mktemp -d /tmp/visualcleanup-dmg.XXXXXX)"
trap 'rm -rf "$STAGE_DIR"' EXIT

echo "2/3 Staging VisualCleanup.app and Applications link..."
cp -R "$APP_PATH" "$STAGE_DIR/VisualCleanup.app"
ln -s /Applications "$STAGE_DIR/Applications"

echo "3/3 Packaging compressed DMG via hdiutil..."
hdiutil create \
  -volname "VisualCleanup" \
  -srcfolder "$STAGE_DIR" \
  -ov \
  -format UDZO \
  "$DMG_OUT"

echo ""
echo "DMG created successfully:"
echo "  $DMG_OUT"
