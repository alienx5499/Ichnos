#!/usr/bin/env sh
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
