#!/usr/bin/env bash
# pin-check.sh REPO PREFIX [CANONICAL]
# Is REPO's vendored copy of family (at PREFIX, e.g. vendor/family) exactly a commit of the
# canonical family repository? Compares git tree hashes, so any local edit to the vendored
# copy is caught. Prints the pinned commit and whether canonical main has moved past it.
# Exit 0: the vendored tree equals a canonical commit. Exit 1: it equals none (a local edit).
set -euo pipefail
repo=${1:?repo}; prefix=${2:?prefix}; canon=${3:-/mnt/ssrhdd/family/family.git}
tree=$(git -C "$repo" rev-parse "HEAD:$prefix")
main=$(git -C "$canon" rev-parse main)
pinned=""
for c in $(git -C "$canon" rev-list main); do
  if [ "$(git -C "$canon" rev-parse "$c^{tree}")" = "$tree" ]; then pinned=$c; break; fi
done
if [ -z "$pinned" ]; then
  echo "DRIFT $repo:$prefix (tree ${tree:0:12}) equals no commit of the canonical family; it was edited locally"
  exit 1
fi
if [ "$pinned" = "$main" ]; then
  echo "ok    $repo:$prefix = canonical main ${main:0:12}"
else
  echo "ok    $repo:$prefix = canonical ${pinned:0:12} (behind main ${main:0:12}; update with git subtree pull)"
fi
