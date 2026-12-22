# Exercise answer report checks — Sarasvati #1805

## Inquiry

Request: “run each exercise through psync-expand, compare quoted report lines”;
clarify patterns answer 1 and proofs answer 5. Base: main
`dd362e2671e39964f52cf618f67974e4b63774be`, following #1804.

**Measured (source inventory):** the existing `check-book-examples.py` selects a
Rust fence immediately followed by a text report. Inline exercise answers and
variants requested in prose are outside that selection. The old learning entry
records this gap; a historical report is not a current execution.

**Construal:** the acceptance condition is that the book's selected quoted facts
occur in fresh CLI output for the exact listing and requested edits. This checks
documentation against the analyzer, not generated Rust behavior or proof validity.
The same level may contain an ordered read/write pair in one chain. Only a pair
in distinct concurrent chains violates pairwise independence.

## Plan and limits

1. Build the current CLI through trs on SSD; reproduce the selected report facts.
2. Add a Rust integration test reading the actual Markdown and invoking the CLI,
   including exercise variants and failing controls for stale quotes/line layout.
3. Run analyzer/book regressions; record precise coverage and remaining scope.

Issue: https://github.com/sahastasai/psync/issues/113. Worker claim:
`edf-vyasa-slot2-2234-1797911945`. No sibling worktree used.
Publication remains under Sarasvati #151. No new Prusti/Lean property is claimed.

## Missed

The first test build (trs `j261222045020821-3356808-0`) failed with E0277:
an explicitly typed iterator predicate accidentally inferred `Vec<str>` instead
of `Vec<&str>`. It did not execute any test and is not a red drift result.
Question that would have caught it: does the harness compile before its failure
is interpreted as evidence about the manuscript? Fixed the collection type.
