#!/usr/bin/env sh
#
# Copyright (c) 2026, Prabal Patra. All rights reserved.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#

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
