#!/usr/bin/env bash
# Regenerate brand/logo/*.svg, brand/logo/ferro-app-1024.png and
# packaging/Ferro.icns from the drawing in crates/ferro-app/src/logo.rs.
# Run after changing the logo or brand/tokens.json (macOS: needs iconutil).
set -euo pipefail
cd "$(dirname "$0")/.."
FERRO_BLESS=1 cargo test --release -q -p ferro-app logo::tests::brand_files_are_current
if command -v iconutil >/dev/null; then
  # The test writes stored (uncompressed) PNGs; sips recompresses them.
  sips -s format png brand/logo/ferro-app-1024.png --out brand/logo/ferro-app-1024.png >/dev/null
  iconutil -c icns target/Ferro.iconset -o packaging/Ferro.icns
  echo "packaging/Ferro.icns written"
else
  echo "iconutil not found (macOS only): skipped packaging/Ferro.icns"
fi
