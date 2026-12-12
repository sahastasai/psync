#!/usr/bin/env bash
# The docbuild's UnicodeBasic must stay pinned by the root package, at the revision its lakefile
# names: a newer one ships C tables that Lake 4.22 leaves out of per-module dynlibs (#1073).
# Usage: scripts/check-docbuild-pins.sh [DOCBUILD_DIR]
set -euo pipefail
dir=${1:-"$(dirname "$0")/../verify/docbuild"}
want=$(sed -n '/^require UnicodeBasic /,/"$/p' "$dir/lakefile.lean" | command grep -oE '[0-9a-f]{40}' || true)
[[ -n "$want" ]] || { echo "check-docbuild-pins: lakefile.lean does not pin UnicodeBasic to a commit" >&2; exit 1; }
python3 -I - "$dir/lake-manifest.json" "$want" <<'PY'
import json, sys
path, want = sys.argv[1:]
[u] = [p for p in json.load(open(path))["packages"] if p["name"] == "UnicodeBasic"]
bad = [k for k, v in (("rev", want), ("inputRev", want), ("inherited", False)) if u.get(k) != v]
if bad:
    sys.exit(f"check-docbuild-pins: manifest UnicodeBasic {bad} disagree with lakefile pin {want}")
print(f"check-docbuild-pins: UnicodeBasic pinned at {want[:8]}")
PY
