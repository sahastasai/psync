# Deployment is a gated pipeline

## See it how it is

Sarasvati #456 tests the wrapper introduced by #448. Separate build and deploy
commands made it possible to omit API documentation. The wrapper builds the whole
site, checks links, and defaults to Wrangler's dry run. The regression test copies
it into a temporary fixture with stub commands: no real credentials or network
are used, even when exercising the upload branch.

## See it better than it is

A shell syntax check does not establish fail-closed behavior. Test call order and
failure propagation, including failure of the dry run before an explicit upload.
Stubs test orchestration, not Cloudflare behavior or generated documentation.
Missed: the first documentation patch assumed README was unchanged across a
restart; it failed safely because another continuation had already committed the
wrapper. Rechecking HEAD and the board caught this; completed work was not replayed.

## Make it how you see it

Run `bash scripts/test-deploy-book.sh` after wrapper changes. Nine cases cover the
default, reused builds, invalid arguments, missing credentials, failed build,
failed link check, failed dry run, explicit upload, and missing API directory.
Publication remains gated by existing release authorization; this activity does
not deploy. These cases do not establish real service behavior.

Evidence (tested, 2026-12-10): the suite passes (exit 0), and six hand-made
mutants of `deploy-book.sh` are all killed: dropping the `api/` check, ignoring a
failed dry run, ignoring a failed link check, dropping the credential checks,
accepting unknown flags, and defaulting to `--deploy`. CI runs the suite in the
`build` job, so a weakened wrapper fails the PR.
