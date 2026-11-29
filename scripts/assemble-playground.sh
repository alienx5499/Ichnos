#!/usr/bin/env sh
# Gathers the page, the committed WebAssembly bindings in playground/pkg, the
# rendered codelab in codelab/site and the sample traces into playground/dist. Needs no Rust, so a static host can run it.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

dist="playground/dist"
rm -rf "$dist"
mkdir -p "$dist/samples"
cp -R playground/pkg "$dist/pkg"
cp playground/index.html playground/404.html playground/app.js playground/loader.js playground/protocol.js playground/worker.js playground/style.css playground/logo.webp "$dist/"
[ -f playground/not-found.webp ] && cp playground/not-found.webp "$dist/"
cp -R codelab/site "$dist/codelab"
for name in inversion-bad inversion-fixed inversion-sem inversion-ipc-bad inversion-ipc-fixed; do
  cp "fixtures/$name.kev" "$dist/samples/"
done
echo "assembled $dist ($(du -sh "$dist" | cut -f1)); serve it with any static file server"
