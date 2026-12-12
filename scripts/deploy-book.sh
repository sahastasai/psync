#!/usr/bin/env bash
# One command from source to https://psync.used.rs. Dry run by default: nothing is uploaded.
#   scripts/deploy-book.sh                 build the site, run the link preflight, `wrangler deploy --dry-run`
#   scripts/deploy-book.sh --deploy        the same, then publish (needs CLOUDFLARE_API_TOKEN and
#                                          CLOUDFLARE_ACCOUNT_ID in the environment)
#   scripts/deploy-book.sh --skip-build    reuse an existing book/book (it must contain api/)
# Any failing step stops the run before the upload.
set -euo pipefail
cd "$(dirname "$0")/.."
usage() { sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'; }
WRANGLER=${WRANGLER:-wrangler@4.168.0}   # the version book/wrangler.jsonc's schema names
deploy=0 build=1
for arg in "$@"; do
  case $arg in
    --deploy) deploy=1 ;;
    --skip-build) build=0 ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done
command -v bunx >/dev/null || { echo "deploy-book: bunx not found (install bun)" >&2; exit 2; }
if (( deploy )); then
  : "${CLOUDFLARE_API_TOKEN:?deploy-book: set CLOUDFLARE_API_TOKEN}"
  : "${CLOUDFLARE_ACCOUNT_ID:?deploy-book: set CLOUDFLARE_ACCOUNT_ID}"
fi

if (( build )); then scripts/build-site.sh; fi
# A plain `mdbook build` leaves no api/, and every /api/ link in the book would 404.
[[ -d book/book/api ]] || { echo "deploy-book: book/book/api is missing; run without --skip-build" >&2; exit 1; }
scripts/check-api-links.sh "$PWD/book/book"

cd book
bunx "$WRANGLER" deploy --dry-run
if (( deploy )); then
  bunx "$WRANGLER" deploy
else
  echo "deploy-book: dry run only, nothing uploaded; pass --deploy to publish"
fi
