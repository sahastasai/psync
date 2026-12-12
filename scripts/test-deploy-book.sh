#!/usr/bin/env bash
# Exercise deployment ordering without building, credentials or network access.
set -euo pipefail
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/scripts" "$root/bin" "$root/book/book/api"
cp "$(dirname "$0")/deploy-book.sh" "$root/scripts/"
export CALLS="$root/calls"
cat > "$root/scripts/build-site.sh" <<'SH'
#!/usr/bin/env bash
echo build >> "$CALLS"
exit "${BUILD_EXIT:-0}"
SH
cat > "$root/scripts/check-api-links.sh" <<'SH'
#!/usr/bin/env bash
echo check >> "$CALLS"
exit "${CHECK_EXIT:-0}"
SH
cat > "$root/bin/bunx" <<'SH'
#!/usr/bin/env bash
echo "bunx $*" >> "$CALLS"
exit "${BUNX_EXIT:-0}"
SH
chmod +x "$root/scripts/"*.sh "$root/bin/bunx"
export PATH="$root/bin:$PATH"
unset CLOUDFLARE_API_TOKEN CLOUDFLARE_ACCOUNT_ID WRANGLER
run() {
  local expected="$1" status=0
  shift
  : > "$CALLS"
  bash "$root/scripts/deploy-book.sh" "$@" > "$root/output" 2>&1 || status=$?
  [[ "$status" -eq "$expected" ]] || { cat "$root/output"; exit 1; }
}
expect() { diff -u <(printf '%s\n' "$1") "$CALLS"; }
run 0
expect $'build\ncheck\nbunx wrangler@4.168.0 deploy --dry-run'
run 0 --skip-build
expect $'check\nbunx wrangler@4.168.0 deploy --dry-run'
run 2 --unknown
[[ ! -s "$CALLS" ]]
run 1 --deploy
[[ ! -s "$CALLS" ]]
export BUILD_EXIT=7
run 7
expect build
unset BUILD_EXIT
export CHECK_EXIT=8
run 8
expect $'build\ncheck'
unset CHECK_EXIT
export CLOUDFLARE_API_TOKEN=test-only CLOUDFLARE_ACCOUNT_ID=test-only
export BUNX_EXIT=9
run 9 --deploy
expect $'build\ncheck\nbunx wrangler@4.168.0 deploy --dry-run'
unset BUNX_EXIT
run 0 --deploy
expect $'build\ncheck\nbunx wrangler@4.168.0 deploy --dry-run\nbunx wrangler@4.168.0 deploy'
rmdir "$root/book/book/api"
run 1 --skip-build
[[ ! -s "$CALLS" ]]
echo "deploy-book: 9 isolated safety cases passed (no network)"
