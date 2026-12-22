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

## Full local site build (2026-12-22)

- `scripts/build-site.sh` passed in trs job `j261222185406643-2285680-0` (exit 0; 6 GiB cap, 2 booked CPUs, 90 minute timeout). It built mdBook, the release wasm playground, workspace Rustdoc, psync-check Rustdoc, and Lean doc-gen4 pages; terminal log: `/home/sahasta/.local/state/trs/logs/vyasa1847-site-build-j261222185406643-2285680-0.log`.
- **Measured:** peak memory 3.91 GiB, 1529 CPU-seconds, 3298.1 MB I/O. CPU quota dynamically changed during the run; job ended with its 2 booked CPUs. This records actual scheduler behavior, not a throughput comparison.
- Output `book/book` contains 2980 files and occupies 203 MiB. SHA-256: `book/book/index.html` = `e5dbc5bc5594fb5a34878bd6632abf5823c52cd6afc59a7a2b7fa8ab3b34c2a6`; `book/book/api/index.html` = `2fb5f657cf4f09b83a6937e1cdb980a961a6654f414773b3be41f969590570e0`; `book/book/playground/psync_play.wasm` = `63f0dc68b22845665a6c5d89a6948d0b6d92132ba295760eaf53bed5b25b238d`.
- **Limits:** Lean doc-gen4 logged equational-lemma/heartbeat warnings in dependencies, but all 239 targets completed and the site build exited 0. This is a documentation build result, not a new Lean theorem verification or review of those warnings.

## Remaining local gates

The built-site `scripts/check-api-links.sh` and `scripts/deploy-book.sh --skip-build` Wrangler dry run have not yet been run. No upload or publication has occurred; #151 remains blocked on owner go-ahead.

## Generated-site link gate and Wrangler dry run (2026-12-22)

- `scripts/check-api-links.sh "$PWD/book/book"` passed: 14 unique API hrefs, 0 unresolved; 141969 relative links in API pages (709 JS template placeholders skipped), 0 unallowed unresolved.
- `env -u CLOUDFLARE_API_TOKEN -u CLOUDFLARE_ACCOUNT_ID scripts/deploy-book.sh --skip-build` passed through trs job `j261222192613794-2582826-0` (exit 0; 2 GiB cap, peak 0.34 GiB, 32 CPU-seconds, 688.0 MB I/O). The wrapper repeated the link gate, Wrangler 4.168.0 read 3359 asset files, reported Total Upload 0.40 KiB / gzip 0.27 KiB, then stated `--dry-run: exiting now` and `nothing uploaded`.
- The command removed both Cloudflare credential variables from its environment. No `--deploy` flag was passed; there was no publication. Wrangler printed its anonymous telemetry notice; no telemetry setting was changed.
- Reproducible terminal output: `/home/sahasta/.local/state/trs/logs/bash-j261222192613794-2582826-0.log`.

## Status and limits

Fresh local preparation evidence is complete for candidate `819480a1de75bef708037624e7c99a20fa7a3abe`. This does not publish or validate the live site. Sarasvati #151 remains blocked on owner go-ahead and production credentials; no credentials were supplied or changed. No screenshot is included in this evidence pass.
