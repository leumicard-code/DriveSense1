#!/usr/bin/env bash
set -euo pipefail

APP_ID="io.github.shaykadosh.DriveSense"
APP_NAME="DriveSense"
VERSION="1.0.0"
RUNTIME="org.gnome.Platform"
SDK="org.gnome.Sdk"
BRANCH="50"

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="$PROJECT_DIR/build-flatpak"
BUILD_DIR="$OUT_DIR/build-dir"
REPO_DIR="$OUT_DIR/repo"
BUNDLE_FILE="$PROJECT_DIR/${APP_NAME}-${VERSION}-x86_64.flatpak"
COLLECTION_DIR="/home/shay/code1/FLATPAK"

echo "[1/6] Running cargo test + release build inside $SDK//$BRANCH..."
flatpak run --command=sh \
  --filesystem="$PROJECT_DIR" \
  --filesystem="$HOME/.cargo" \
  --share=network \
  "$SDK//$BRANCH" -c "
    export PATH=\"/usr/lib/sdk/rust-stable/bin:\$PATH\"
    export CARGO_HOME=\"$HOME/.cargo\"
    cd \"$PROJECT_DIR\"
    cargo test
    cargo build --release
  "

BIN="$PROJECT_DIR/target/release/drivesense"
if [[ ! -x "$BIN" ]]; then
  echo "Error: compiled binary not found at $BIN" >&2
  exit 1
fi

rm -rf "$BUILD_DIR" "$REPO_DIR"
mkdir -p "$OUT_DIR"

echo "[2/6] Initializing Flatpak build dir ($RUNTIME//$BRANCH)..."
flatpak build-init "$BUILD_DIR" "$APP_ID" "$SDK" "$RUNTIME" "$BRANCH"

echo "[3/6] Installing binary, desktop entry, metainfo & icons..."
install -Dm755 "$BIN" "$BUILD_DIR/files/bin/drivesense"
install -Dm644 "$PROJECT_DIR/${APP_ID}.desktop" \
  "$BUILD_DIR/files/share/applications/${APP_ID}.desktop"
install -Dm644 "$PROJECT_DIR/${APP_ID}.metainfo.xml" \
  "$BUILD_DIR/files/share/metainfo/${APP_ID}.metainfo.xml"
install -Dm644 "$PROJECT_DIR/${APP_ID}.svg" \
  "$BUILD_DIR/files/share/icons/hicolor/scalable/apps/${APP_ID}.svg"

for size in 64 128 256 512; do
  icon_dir="$BUILD_DIR/files/share/icons/hicolor/${size}x${size}/apps"
  mkdir -p "$icon_dir"
  rsvg-convert -w "$size" -h "$size" \
    "$PROJECT_DIR/${APP_ID}.svg" -o "$icon_dir/${APP_ID}.png"
done

echo "[4/6] Finalizing Flatpak sandbox permissions..."
flatpak build-finish "$BUILD_DIR" \
  --command=drivesense \
  --share=ipc \
  --socket=wayland \
  --socket=fallback-x11 \
  --device=dri \
  --filesystem=host \
  --system-talk-name=org.freedesktop.UDisks2

echo "[5/6] Exporting OSTree repo & building standalone bundle..."
flatpak build-export "$REPO_DIR" "$BUILD_DIR" stable
flatpak build-bundle "$REPO_DIR" "$BUNDLE_FILE" "$APP_ID" stable

echo "[6/6] Bundle ready:"
ls -lh "$BUNDLE_FILE"

if [[ -d "$COLLECTION_DIR" ]]; then
  cp -f "$BUNDLE_FILE" "$COLLECTION_DIR/"
  echo "Copied to: $COLLECTION_DIR/$(basename "$BUNDLE_FILE")"
fi
