# Porting four book-exercise branches onto main (#539 step 3)

## See it how it is
Four side branches (`claude/psync-{audit,contrib,loops,proved}-exercises`) added exercises to book
chapters, but none of them had landed. I cherry-picked them onto main. Only the contributing tour
conflicted: main had renamed `effects.rs` to `effects/`, so I kept main's line. Two answers in the
new exercises still pointed at paths that no longer exist: `psync-graph/src/effects.rs` (the verb
tables are now in `effects/names.rs`) and `psync-check/src/driver/analysis.rs` (`Checker::run` is
now in `driver/checker.rs`). The book link check could not catch either one, because both are code
spans, not links.

In the same pass, `claude/psync-rustdoc` turned out to be superseded. Main documents the same
items in its own words, and its `-W missing_docs` gate is green. The triage (#536) had marked it
"needs PR" because its doc lines were not present verbatim.

## See it better than it is
Prose that names a file or function is a claim about the tree. The check: for every
`path.rs`, `Type::fn` and `CONST` span in the added text, see that the target exists.
For doc comments, ask the gate (missing_docs), not line presence.

## Make it how you see it
Run that check (a short `git grep` loop, see the #539 checkpoint) on every book port. A future
`check-book-files.py` mode could do the same for code spans throughout the book.
