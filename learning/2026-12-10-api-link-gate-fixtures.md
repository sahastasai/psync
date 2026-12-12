# A gate needs its own fixtures

## See it how it is

Sarasvati #459 (with #460, its duplicate) asked for regression tests of
`scripts/check-api-links.sh`, the preflight that every book deploy runs. Until now
the only way to exercise it was a full `scripts/build-site.sh`, minutes of mdBook and
rustdoc, and a real site only shows the passing case. A change to the gate could
silently stop failing. `scripts/test-check-api-links.sh` copies the gate next to a
fixture allowlist and runs it on a four-page book tree built per case in a
temporary directory.

## See it better than it is

The first fixture was itself wrong: an API page linked `../index.html`, which does not
exist, so the "valid" case failed. The gate was right. Fixture trees need the same
care as the pages they imitate, and the passing case must be checked first.
The tests check exit codes and one expected output line per case, so a mutant
that fails for the wrong reason does not count as killed.

## Make it how you see it

Run `bash scripts/test-check-api-links.sh` after any change to the gate; CI runs it
in the `build` job. Nine cases cover: valid absolute and relative links with
fragments, queries and directory indexes (exit 0); a missing target behind a
fragment, a missing directory behind a query, a directory without `index.html`, a
missing relative link in an API page, an allowlist entry used on the wrong page, and
an absent `api/` directory (exit 1); no `/api/` hrefs and no built book (exit 2).

Evidence (tested, 2026-12-10): the suite passes (exit 0) without building the site.
Nine sed mutants of the gate are all killed: ignoring fragments and queries, dropping
directory-index resolution, dropping the no-hrefs and no-book exits, accepting every
API-page link, matching allowlist entries globally, ignoring book-page misses,
leaving fragments on relative links, and dropping directory resolution in API
pages. The fixtures do not prove that the real site's links resolve; only the
deploy-time run of the gate on the built site does.
