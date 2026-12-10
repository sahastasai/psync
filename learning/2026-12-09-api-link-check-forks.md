# API link check forked a process per link and timed out

## See it how it is

`scripts/check-api-links.sh` scanned every href in the built book, including the generated
`book/book/api/` pages. It ran a bash loop that called `realpath` for each href. That is about
730k forks for one full run. The run hit the time limit and was killed, so the preflight
never finished and gave no exit code.

I was thinking about coverage: the script had to see the generated api pages, or the deploy
would again ship broken `/api/` links (see `2026-12-09-deploy-omits-api.md`). Adding coverage
without changing how it walked the links made the slowness worse.

The fix, in commit 888e8b3: the api-page pass runs in one `python3` process, and the bash
loop no longer forks per href. A planted broken link made the script exit 1, so the check
can fail.

Evidence: `/tmp/vyasa-424-final.log` exit 0 (14 `/api/` hrefs, 0 unresolved; 137636 api-page
links, 0 unallowed; 477 rustdoc `${f}` JS template placeholders skipped). Negative test
`/tmp/vyasa-424-neg.log` exit 1.

## See it better than it is

Count the work before writing the loop. About 730k hrefs times one fork each is the cost, not
the link check itself. A single process that reads all files once would have been the first
design, and a timing run on a 1000-href sample would have shown the fork cost before the full
run.

The first partial outcome also recorded exit 0 before the run had finished. That was a
verification mistake: no exit code exists until the process ends.

## Make it how you see it

- Keep one process per scan in `scripts/check-api-links.sh`; do not fork per href.
- Before a long preflight, time a sample and extrapolate. If the estimate is above the
  time limit, change the design first.
- Record an exit code as evidence only after the process has exited.
- Next action: add a sample-timing step to the preflight header, so a regression in per-link
  cost is visible before the full run.
