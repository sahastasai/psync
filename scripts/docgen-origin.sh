# shellcheck shell=bash
# doc-gen4 links each declaration to GitHub via `git remote get-url origin`. When origin is missing
# or not on GitHub (a local hub, an isolated worktree), put a `git` on PATH, in directory $1, that
# answers that one query with $PSYNC_GITHUB and passes every other call to the real git.
# Git ignores remotes set only through GIT_CONFIG_* or -c, so a config override cannot do this.
configure_docgen_origin() {
  local origin real
  origin=$(git remote get-url origin 2>/dev/null || true)
  [[ "$origin" == https://github.com/* || "$origin" == git@github.com:* ]] && return
  real=$(command -v git)
  cat > "$1/git" <<SHIM
#!/usr/bin/env bash
[[ "\$*" == "remote get-url origin" ]] && exec echo "${PSYNC_GITHUB:-https://github.com/sahastasai/psync}"
exec "$real" "\$@"
SHIM
  chmod +x "$1/git"
  export PATH="$1:$PATH"
}
