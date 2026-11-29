#!/usr/bin/env bash
# Builds the installers on this computer, as the release workflow does but
# without the updater files and their signing key
# (docs/08-desktop-and-release.md, "Packaging").
#
# 1. Fetches ONNX Runtime for this platform, checked by its hash
#    (scripts/fetch-ort.mjs).
# 2. Builds the third-party notices, failing on any missing licence text
#    (scripts/notices.mjs --strict; needs `cargo install cargo-about
#    --locked --features cli`).
# 3. Builds the page, the program and the packages with the bundle
#    resources: on Windows the NSIS installer
#    (src-tauri/tauri.bundle.conf.json), on Linux the .deb and the AppImage
#    (src-tauri/tauri.bundle.linux.conf.json; needs Tauri's Linux build
#    packages and patchelf).
#
# Usage: ./scripts/build-installer.sh
# The packages are under $CARGO_TARGET_DIR/release/bundle/.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/env.sh"

case "$(uname -s)" in
  Linux)
    bundles=deb,appimage
    config=src-tauri/tauri.bundle.linux.conf.json
    ;;
  *)
    bundles=nsis
    config=src-tauri/tauri.bundle.conf.json
    ;;
esac

node scripts/fetch-ort.mjs
node scripts/notices.mjs --strict
npm --prefix ui run tauri -- build --bundles "$bundles" --config "$config"
if [ "$bundles" = nsis ]; then
  ls "$CARGO_TARGET_DIR"/release/bundle/nsis/*.exe
else
  ls "$CARGO_TARGET_DIR"/release/bundle/deb/*.deb "$CARGO_TARGET_DIR"/release/bundle/appimage/*.AppImage
fi
