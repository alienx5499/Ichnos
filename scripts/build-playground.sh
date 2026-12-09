#!/usr/bin/env bash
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

# Compiles the analysis to WebAssembly, writes its JavaScript bindings to
# playground/pkg (committed), then assembles playground/dist.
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

# The bindings are committed, so the page can be published without Rust.
"$bindgen" --target web --no-typescript --out-dir playground/pkg \
  target/wasm32-unknown-unknown/release/ichnos_wasm.wasm
sh scripts/assemble-playground.sh
