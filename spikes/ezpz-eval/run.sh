#!/usr/bin/env sh
# M5-31 ezpz spike: rebuild and re-run every case on one platform.
#   ./run.sh          native (macOS / Linux; Windows: see README.md)
#   ./run.sh wasm     wasm32-unknown-unknown under Node
# Output goes to results/<platform>.txt; compare two with
#   target/release/ezpz-eval compare results/a.txt results/b.txt
set -eu
cd "$(dirname "$0")"
mkdir -p results
cargo build --release
if [ "${1:-native}" = "wasm" ]; then
  rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
  cargo build --release --target wasm32-unknown-unknown --lib
  node run-wasm.mjs target/wasm32-unknown-unknown/release/ezpz_eval.wasm 50 20000 > results/wasm32.txt
  out=results/wasm32.txt
else
  name="$(uname -m)-$(uname -s | tr '[:upper:]' '[:lower:]')"
  { target/release/ezpz-eval 50; target/release/ezpz-eval fuzz 20000; } > "results/$name.txt"
  out="results/$name.txt"
fi
grep -v '^V ' "$out" | grep -v 'values-hash'
for f in results/*.txt; do
  [ "$f" = "$out" ] || { echo "== compare $out vs $f"; target/release/ezpz-eval compare "$out" "$f"; }
done
