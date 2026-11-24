#!/usr/bin/env bash
# Build packaging/Ferro.icns from the vector logo (crates/ferro-app/src/logo.rs).
#
# The PNGs (16 … 1024) are rasterised by the app's own code (the ignored
# test `logo::tests::write_icon_pngs`), recompressed with `sips` and packed
# with `iconutil`. macOS only. Run it again whenever the logo changes:
#
#   packaging/make-icns.sh
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
set_dir="$work/Ferro.iconset"
FERRO_ICON_DIR="$set_dir" cargo test -p ferro-app --release --bin ferro \
  write_icon_pngs -- --ignored --exact logo::tests::write_icon_pngs
for f in "$set_dir"/*.png; do
  sips -s format png "$f" --out "$f" >/dev/null
done
iconutil -c icns "$set_dir" -o packaging/Ferro.icns
echo "wrote packaging/Ferro.icns"
