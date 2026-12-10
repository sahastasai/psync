# A gate that cannot see the input blocks everything

## See it how it is

Sarasvati #484. A dry run of `scripts/deploy-book.sh` (#481) exited 2: "no /api/
hrefs found". Main's 46a545b had made the book's links into the API pages relative
(`../api/psync/index.html`), and part 1 of `scripts/check-api-links.sh` grepped only
`href="/api/`. The gate saw no input and refused, so every deploy was blocked. Its
fixture tests passed in CI because every fixture used absolute links.

Part 1 is now a short Python pass. It collects `/api/...` and `(../)*api/...` hrefs on
each book page, resolves a relative one against that page's directory, and
deduplicates by resolved target rather than by href text: the same `../api/x` means
different files on different pages.

## See it better than it is

The exit 2 also hid part 2. Once part 1 passed, part 2 found three unresolved links
it had never reached. Two came from the docs of rustc's `Visitor` trait, which rustdoc
inlines into our impl (`self`, `Self::maybe_tcx`), so they went on the allowlist.
One was ours: doc-gen4 turned the backticked path `handoff/ideas/lean/Family.lean`
in `verify/Lane.lean` into a link, so the path is now plain prose.

After any merge that changes how pages link, run the real gate on a real build. The
fixtures only show that the gate does what they assume.

## Make it how you see it

`scripts/test-check-api-links.sh` has three relative cases (12 in all): a book with
only relative links (exit 0, the 46a545b regression), a link that climbs above the
book root, and one resolved against the wrong directory (both exit 1).

Evidence (tested, 2026-12-10): the fixture suite exits 0. On the 6fca2bc build, part 1
reports "checked 14 unique api hrefs, 0 unresolved". After the rebuild, `check-api-links.sh`
exits 0 (0 unallowed unresolved among 140,354 API-page links), and `deploy-book.sh --skip-build`
reaches the wrangler dry run and exits 0, with nothing uploaded.
