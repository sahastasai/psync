# Rustdoc warning on a link to a facade module (#1510)

## See it how it is
`scripts/build-site.sh` printed one rustdoc warning for `crate::__private` at
`psync-graph/src/gates.rs:8`. The link was written as an intra-doc link, [`crate::__private`].
The module is defined in the `psync` facade, not in `psync-graph`, so from `psync-graph`'s
crate root the name does not resolve. `check-api-links.sh` still exited 0, because it checks
the links in the generated HTML, not the warnings rustdoc prints. The fix (92a2dfb) turns the
link into code text, `psync::__private`, which names where the module lives. After the change,
`cargo doc -p psync-graph --no-deps` reports 0 "unresolved" warnings, and both scripts exit 0
(`build-site.sh` 190/190 modules; `check-api-links.sh` 14 API hrefs, 0 unresolved).

## See it better than it is
The commit that fixed the link shipped without this entry, though the rule is that every solved
problem gets one in the same PR. The gate also passed while rustdoc warned: a warning that
names a dangling reference is a defect even when the output links all resolve. The first run
should have been read for `warning:` lines, not only for the exit code.

## Make it how you see it
- Write this entry in the same PR as any rustdoc fix (done here before the PR is opened).
- Before a link is written to a crate, check where the item is defined. Use plain code text for
  names that live in another crate or in a facade.
- Done in #1515 (ff4abb5): `build-site.sh` exports `RUSTDOCFLAGS="... -D warnings"` before
  `cargo doc`, so rustdoc itself fails the build. A grep for `warning:` would also catch the
  Lean linter warnings in `StreamLane.lean`; the flag reaches rustdoc only. The mutant restores
  `[`crate::__private`]` and must make `build-site.sh` exit non-zero with "unresolved link".
  Tested 2026-12-13 under trs: mutant `build-site.sh` exit 101 (unresolved link, rustdoc
  `-D warnings`); baseline `build-site.sh` 0 and `check-api-links.sh` 0 (GATE1515_PASS).
