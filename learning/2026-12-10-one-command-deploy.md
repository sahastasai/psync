# The book deploy was three commands, and the safety checks were optional

## See it how it is

Publishing the book took three manual steps: `scripts/build-site.sh`, `scripts/check-api-links.sh`,
then `wrangler deploy` from `book/`. The README, `scripts/build-site.sh` and `book/wrangler.jsonc`
each named a different subset, and the README still used `npx`. A deploy that skipped the build
shipped a book without `/api/` (2026-12-09-deploy-omits-api.md). Skipping the preflight let broken
links go out unnoticed.

`scripts/deploy-book.sh` runs the steps in order and stops at the first failure. Its default is a
dry run: `wrangler deploy --dry-run` reads the assets and exits without uploading. Publishing
takes `--deploy`, and the script checks the Cloudflare credentials before it builds anything.
It uses `bunx` (Brahman core section 5) and pins wrangler 4.168.0, the version that the schema in
`book/wrangler.jsonc` names.

Evidence (2026-12-10, on the existing build): `scripts/deploy-book.sh --skip-build` exit 0, with
14 `/api/` hrefs and 0 unresolved, 137,636 api-page links and 0 unallowed unresolved, wrangler
"Read 3010 files" then "--dry-run: exiting now". A bad flag exits 2. `--deploy` without
credentials exits 1 before the build. A plain `mdbook build` afterwards wiped `book/book/api`
(mdBook clears its output directory), and `--skip-build` then stopped with exit 1: "book/book/api
is missing; run without --skip-build". That is the failure from 2026-12-09, now caught before upload.

## See it better than it is

The procedure should have been a script from the first deploy. Then the README, the config
comment and the brief would only have to name it, and they could not drift apart. A dry-run
default makes the script safe to run in CI and in review.

## Make it how you see it

- Deploy only with `scripts/deploy-book.sh --deploy`. Every other place names this script.
- Not tested yet: a full run without `--skip-build`. It needs the heavy site build (cargo doc,
  pinned nightly, doc-gen4). Run it at the next real deploy (board #151).
