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

# Renders codelab/ichnos-priority-inversion.md with claat into codelab/site
# (committed), so the playground build can publish it at /codelab without claat.
# Needs claat from QNX's fork: github.com/qnx/tools (cd claat && go install).
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

claat="${CLAAT:-claat}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

(cd "$out" && "$claat" export "$root/codelab/ichnos-priority-inversion.md")

site="codelab/site"
rm -rf "$site/img" "$site/index.html" "$site/codelab.json"
cp -R "$out/ichnos-priority-inversion/." "$site/"
# The page loads its elements from ../js; keep them inside the site instead.
sed -i.bak 's#\.\./js/#js/#g' "$site/index.html" && rm "$site/index.html.bak"
echo "exported $site"
