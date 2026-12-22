# Sarasvati #1847: local publication preparation

**Candidate:** `819480a1de75bef708037624e7c99a20fa7a3abe` on `vyasa/1847-book-dry-run`, created from the Sarasvati psync hub's current `main` as reported by `git rev-parse` on 2026-12-22. This is local preparation; it does not authorize publication or change blocked activity #151.

## Baseline and scope

Board activity #151 records its previous successful dry run at `d8707e3` on 2026-12-11: book and API built, 14 API hrefs with zero unresolved, 141903 relative links with zero unallowed, and Wrangler dry-run reporting 0.40 KiB with nothing uploaded. Its current board state remains blocked on owner go-ahead and Cloudflare keys. This pass uses no publication credentials and does not invoke `--deploy`.

The current wrapper `scripts/deploy-book.sh` defaults to building and then running `bunx wrangler@4.168.0 deploy --dry-run`; it requires both Cloudflare variables only when `--deploy` is passed. It requires the generated `book/book/api` and runs `scripts/check-api-links.sh` before Wrangler. `scripts/build-site.sh` builds mdBook, wasm playground, Rustdoc for workspace and psync-check, and Lean doc-gen4 output.

## Checks completed

- `scripts/check-docbuild-pins.sh`: pass; UnicodeBasic pin `782d3c34`.
- `scripts/test-check-api-links.sh`: pass; all 18 cases, including expected rejection controls.
- `bash scripts/test-deploy-book.sh`: pass; all 9 isolated safety cases, no network.
- All three commands ran through `trs` in the isolated worktree. API-link tests used job `j261222184118865-2181046-0`; deploy wrapper tests used `j261222184440280-2203692-0`.
- Initial attempt to execute `scripts/test-deploy-book.sh` directly returned permission denied (126); the corrected explicit Bash invocation passed. No source files were modified by these tests.

## Pending

A fresh full `scripts/build-site.sh`, generated-site API/link preflight, and the default Wrangler dry run remain to be run. Capture job/log, hashes, resource limits and preview screenshot if available. The build must be stopped before any publication action. Existing #151 remains owner-gated.
