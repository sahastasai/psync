# Git ignores a remote that only the environment defines

## See it how it is

Sarasvati #875: `scripts/build-site.sh` only mapped an existing non-GitHub origin to GitHub
(`url.<github>.insteadOf`). A worktree with no remote failed in doc-gen4, which builds every
source link from `git remote get-url origin` (its `lakefile.lean`, `getGitRemoteUrl`). The
first draft set `remote.origin.url` through `GIT_CONFIG_COUNT`. Its test failed: git 2.54
answers `error: No such remote 'origin'` to `get-url` for a remote set only by
`GIT_CONFIG_*` or `-c`, even though `git config --get remote.origin.url` reports it.

## See it better than it is

The draft assumed that what `git config` shows, `git remote` uses. One probe of the exact command
doc-gen4 runs would have shown the difference before any code was written. The fix answers that
one query: `scripts/docgen-origin.sh` writes a `git` into a temporary directory first on `PATH`.
That `git` prints `$PSYNC_GITHUB` for `remote get-url origin` and passes every other call
(`rev-parse HEAD`, `rev-parse --show-prefix`) to the real git. The checkout itself does not change.

## Make it how you see it

`bash scripts/test-docgen-origin.sh` (in CI) covers no remote, a local hub and a GitHub
origin, which it leaves alone. A no-op helper fails it with exit 2 (negative control).
Before patching around a tool, run the tool's exact command against the patch.

Evidence (tested, 2026-12-11): test exit 0, no-op mutant exit 2, shellcheck exit 0,
`check-book-files.py` exit 0. Not yet run: a full `build-site.sh` in a checkout with no remote.
