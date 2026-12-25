#!/usr/bin/env bash
# The browser's Shields: EasyList and EasyPrivacy at a pinned commit of
# easylist/easylist's gh-pages branch, SHA-checked, converted to WebKit
# content rule lists by Scripts/content-rules/abp2webkit.py (a subset WebKit
# can say exactly — no cosmetic filtering beyond generic element hiding),
# raw-deflated into Resources/content-rules (checked in; make-app.sh copies
# it into the app). Run again only to move the pin: bump the commit and
# both sha256s together.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/Resources/content-rules"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

COMMIT="41df1837a57f99338c731e05f0a093e696352325"
LISTS=(
  "easylist.txt|3ecb53f7d8678d68a702f7f00b68546e31f52aff2357b6b2ace5d8807d7599e6"
  "easyprivacy.txt|8c45a02902cae04cc005a0c5fd6d58b7635b4cd89514b0ed86966c82f4516d81"
)

files=()
for entry in "${LISTS[@]}"; do
  IFS='|' read -r name sha <<<"$entry"
  curl -sfL "https://raw.githubusercontent.com/easylist/easylist/$COMMIT/$name" -o "$WORK/$name"
  actual="$(shasum -a 256 "$WORK/$name" | cut -c1-64)"
  if [[ "$actual" != "$sha" ]]; then
    echo "error: $name: sha256 $actual, expected $sha" >&2
    exit 1
  fi
  files+=("$WORK/$name")
done

python3 -I "$ROOT/Scripts/content-rules/abp2webkit.py" "$WORK/out" "${files[@]}"
rm -rf "$OUT"
mkdir -p "$OUT/licenses"
for json in "$WORK"/out/shields-*.json; do
  python3 -I -c 'import sys, zlib; data = open(sys.argv[1], "rb").read(); c = zlib.compressobj(9, zlib.DEFLATED, -15); open(sys.argv[2], "wb").write(c.compress(data) + c.flush())' \
    "$json" "$OUT/$(basename "$json").deflate"
done
echo "$COMMIT" >"$OUT/COMMIT"
# EasyList's licence notice, as easylist.to/pages/licence.html words it.
cat >"$OUT/licenses/easylist.txt" <<'LICENCE'
EasyList Repository Licences

Unless otherwise noted, the contents of the EasyList repository
(https://github.com/easylist) is dual licensed under the GNU
General Public License version 3 of the License, or (at your option)
any later version, and Creative Commons Attribution-ShareAlike 3.0
Unported, or (at your option) any later version. You may use and/or
modify the files as permitted by either licence; if required,
"The EasyList authors (https://easylist.to/)" should be
attributed as the source of the material. All relevant licence files
are included in the repository.

Please be aware that files hosted externally and referenced in
the repository, including but not limited to subscriptions other
than EasyList, EasyPrivacy, EasyList Germany and EasyList Italy, may be
available under other conditions; permission must be granted
by the respective copyright holders to authorise the use of their
material.

Overterm uses EasyList and EasyPrivacy, converted to WebKit content rule
lists, under Creative Commons Attribution-ShareAlike 3.0 Unported
(https://creativecommons.org/licenses/by-sa/3.0/). Source: The EasyList
authors (https://easylist.to/).
LICENCE
