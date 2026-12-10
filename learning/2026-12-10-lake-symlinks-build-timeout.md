# A dangling Lake target made the book build look broken

## See it how it is

`scripts/build-site.sh` builds the Lean API docs with Lake. The Lake docbuild target
directories were missing on this host: `/mnt/ssd/targets/vyasa/psync-docbuild-lake` and
`/mnt/ssd/targets/vyasa/psync-lake` were absent, so the paths the build relied on did not
resolve. The Lean docbuild then reached 188 of 191 modules before the 540 s timeout
(exit 124). That looked like a broken build, when the cause was a missing directory.

What was verified on 3e7498d:

- After creating both directories as empty lane-owned targets, `scripts/build-site.sh`
  wrote its log line `Build completed successfully.` (`/tmp/vyasa-397-build4.log`, line 154).
- `scripts/check-api-links.sh` exited 0 with 14 unique `/api/` hrefs and 0 unresolved.
- The Lean log still shows heartbeat-timeout warnings for `Lake.DSL` lemmata. These are
  warnings, not failures, and the build still completed.

The script itself does not name these two directories, so the missing paths come from the
host's target layout, not from a line in the repo. That is a construal, not a proof.

## See it better than it is

I treated the timeout as the first problem. I should have checked the target paths before
the build, because, on this host, a missing directory surfaced only as a long run that timed out (observed; the error text was not captured). A
two-second `test -d` on each target would have turned a 9-minute wait into an immediate
error.

I also left the fix as an ad-hoc `mkdir`. Nothing in the repo records that these directories
must exist, so the next host would hit the same timeout.

## Make it how you see it

- Add a preflight to `scripts/build-site.sh` that fails fast when a Lake target directory
  is missing, and names the path. (Next action; not yet written.)
- Record the required target directories in the psync README next to the build command.
- Keep the warnings separate from failures in the notes, so a heartbeat warning is not read
  as a broken build.
