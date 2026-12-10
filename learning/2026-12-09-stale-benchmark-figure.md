# Stale benchmark figure in a handoff brief

## See it how it is

The lane brief quoted the `graph_suite --brief` geometric mean as "~3.8x". Running the
suite on `f957f2c` (2026-12-09, dev and `--release`) gave **2.66x over 16 examples**.
The book (`safety/effects.md`, `case-studies/graph-suite.md`, `introduction.md`) already
said 2.66x. The number had changed on 2026-11-28 in commit `3d907bb`, which made verb-less
calls ordered writes. The brief was simply not updated.

I first took the lower number for a regression. Before calling it one, I checked the
commit history and the book's own figures: 3.79x before `3d907bb`, 3.82x before effects.
The drop is a deliberate semantic change, not a slowdown.

Evidence: `/tmp/vyasa-355-suite-dev.log`; brief line 67 corrected to "~2.66x since 3d907bb".

## See it better than it is

Quote the figure with its commit and date, and check it against the book before comparing
runs. A number copied into a brief goes stale when the semantics change. Each benchmark
figure should name the commit that produced it.

## Make it how you see it

- Cite `commit + date` wherever a benchmark number appears in the brief or the book.
- Before calling a drop a regression, check the commit history for semantic changes.
- Next action: have `graph_suite` print the git hash it ran on, so future figures cannot
  drift from the code.
