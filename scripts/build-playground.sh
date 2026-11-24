#!/usr/bin/env bash
# Builds the browser playground into playground/dist: the analysis compiled to
# WebAssembly, its JavaScript bindings, the page and the sample traces.
# Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# The bindings tool must match the wasm-bindgen crate exactly; it is installed
# under target/tools, never globally.
version="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/[^0-9.]/, ""); print }' Cargo.lock)"
bindgen="target/tools/bin/wasm-bindgen"
if [ ! -x "$bindgen" ] || [ "$("$bindgen" --version)" != "wasm-bindgen $version" ]; then
  cargo install wasm-bindgen-cli --version "$version" --locked --root target/tools
fi

cargo build --target wasm32-unknown-unknown --release -p ichnos-wasm

dist="playground/dist"
rm -rf "$dist"
mkdir -p "$dist/samples"
"$bindgen" --target web --no-typescript --out-dir "$dist/pkg" \
  target/wasm32-unknown-unknown/release/ichnos_wasm.wasm
cp playground/index.html playground/app.js playground/style.css playground/logo.webp "$dist/"
for name in inversion-bad inversion-fixed inversion-sem inversion-ipc-bad inversion-ipc-fixed; do
  cp "fixtures/$name.kev" "$dist/samples/"
done
echo "built $dist ($(du -sh "$dist" | cut -f1)); serve it with any static file server"
