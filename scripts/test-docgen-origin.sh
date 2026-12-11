#!/usr/bin/env bash
# Offline check of doc-gen4's source-URL setup (docgen-origin.sh), without building the site:
# no remote and a local hub both report GitHub; a GitHub origin is left alone.
set -euo pipefail
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
# shellcheck source=scripts/docgen-origin.sh
source "$(dirname "$0")/docgen-origin.sh"
export PSYNC_GITHUB=https://github.com/example/psync
check() { # name, origin ('' = none), expected URL
  local repo=$root/$1 shim=$root/$1-bin
  mkdir -p "$repo" "$shim" && git -C "$repo" init -q
  [[ -z "$2" ]] || git -C "$repo" remote add origin "$2"
  local got
  got=$(cd "$repo" && configure_docgen_origin "$shim" && git remote get-url origin \
    && git rev-parse --git-dir >/dev/null)
  [[ "$got" == "$3" ]] || { echo "FAIL $1: got '$got', want '$3'" >&2; exit 1; }
}
check none '' "$PSYNC_GITHUB"
check local /srv/psync.git "$PSYNC_GITHUB"
check github git@github.com:sahastasai/psync.git git@github.com:sahastasai/psync.git
echo 'doc-gen4 origin: no-remote, local-hub and GitHub cases passed'
