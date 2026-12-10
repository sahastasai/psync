# Deploy command shipped a book without its /api

## See it how it is

The lane brief's deploy step ran `mdbook build` and then `wrangler deploy` from `book/`.
That publishes `book/book/`, but the rustdoc and Lean API pages live under `book/book/api/`,
which only `scripts/build-site.sh` writes. The result is a live site whose 28 `/api/*` links
(in 1682 hrefs) resolve to nothing. The script's own header says the same thing
(`scripts/build-site.sh:3`), but the brief did not.

I found it while checking the brief before a deploy. `scripts/build-site.sh` lines 37-39 copy
the rustdoc output into `book/book/api/`, and nothing else does.

Evidence: `/tmp/vyasa-329.log` (mdbook build exit 0, 28 unresolved `/api/*` links) and the
brief's deploy step corrected to run `scripts/build-site.sh` from the repo root first.

## See it better than it is

A deploy step should name the one command that produces the whole artifact, not a sub-step
that produces part of it. The check should also have compared the built output with the
links it contains before the deploy command was written down.

## Make it how you see it

- Deploy only through `scripts/build-site.sh`, then `wrangler deploy` from `book/`.
- Before each deploy, count unresolved local hrefs in `book/book/` and expect zero.
  Next action: add that count as a script step so it fails the deploy when nonzero.
